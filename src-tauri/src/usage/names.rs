//! Resolves ledger chat, subagent, thread and job ids into conversation keys and display titles
//! for `UsageGroupBy::Chat` (T-157). Kept pure so it can be unit-tested without Tauri state.

use std::collections::{BTreeMap, HashMap};

use super::model::{BillingKind, UsageGroup, UsagePoint, UsageSeries};

/// Maximum parent hops when walking subagent links, so a cycle cannot hang.
const MAX_PARENT_STEPS: usize = 8;

/// Lookup tables collected from hub state to name and merge chat-grouped usage series.
#[derive(Debug, Default)]
pub struct ChatNames {
    /// Subagent chat id -> chat id that started it.
    pub parents: HashMap<String, String>,
    /// Chat id of a switched thread's segment -> `(thread id, thread title)`.
    pub conversations: HashMap<String, (String, String)>,
    /// Single chat id -> live title.
    pub titles: HashMap<String, String>,
    /// Build job id -> job title.
    pub jobs: HashMap<String, String>,
}

impl ChatNames {
    /// Applies chat, thread, subagent and job names to a chat-grouped `UsageSeries`, merging
    /// groups that now share `(provider, billing, key)` and summing their costs and points.
    /// Called by `usage::get_usage_series` after releasing the ledger lock; points stay oldest first.
    pub fn apply(&self, series: UsageSeries) -> UsageSeries {
        let mut groups: Vec<UsageGroup> = Vec::with_capacity(series.groups.len());
        let mut group_index: HashMap<(String, BillingKind, String), usize> = HashMap::new();
        let mut remap: Vec<usize> = Vec::with_capacity(series.groups.len());

        for g in series.groups {
            let (key, title) = self.resolve(&g.key);
            let merge_key = (g.provider.clone(), g.billing, key.clone());
            if let Some(&idx) = group_index.get(&merge_key) {
                if g.billing == BillingKind::ApiBilled
                    && let Some(cost) = g.cost_usd
                {
                    *groups[idx].cost_usd.get_or_insert(0.0) += cost;
                }
                if groups[idx].title.is_none() && title.is_some() {
                    groups[idx].title = title;
                }
                remap.push(idx);
            } else {
                let idx = groups.len();
                group_index.insert(merge_key, idx);
                groups.push(UsageGroup {
                    provider: g.provider,
                    billing: g.billing,
                    key,
                    title,
                    cost_usd: g.cost_usd,
                });
                remap.push(idx);
            }
        }

        let mut merged_points: BTreeMap<(u64, usize), (u64, u64)> = BTreeMap::new();
        for p in series.points {
            let Some(&group) = remap.get(p.group) else {
                continue;
            };
            let entry = merged_points.entry((p.start_ms, group)).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(p.input_tokens);
            entry.1 = entry.1.saturating_add(p.output_tokens);
        }

        let points = merged_points
            .into_iter()
            .map(
                |((start_ms, group), (input_tokens, output_tokens))| UsagePoint {
                    start_ms,
                    group,
                    input_tokens,
                    output_tokens,
                },
            )
            .collect();

        UsageSeries { groups, points }
    }

    /// Maps one raw ledger group key to its canonical conversation key and display title.
    /// Called by `ChatNames::apply`; walks `parents` at most `MAX_PARENT_STEPS` times before
    /// mapping switched thread segments to their thread id.
    fn resolve(&self, key: &str) -> (String, Option<String>) {
        if key.is_empty() {
            return (String::new(), None);
        }
        if let Some(job_id) = key.strip_prefix("job:") {
            let title = self.jobs.get(job_id).filter(|t| !t.is_empty()).cloned();
            return (key.to_string(), title);
        }
        let mut cur = key;
        for _ in 0..MAX_PARENT_STEPS {
            match self.parents.get(cur) {
                Some(parent) if !parent.is_empty() && parent != cur => cur = parent.as_str(),
                _ => break,
            }
        }
        if let Some((thread_id, thread_title)) = self.conversations.get(cur) {
            let title = (!thread_title.is_empty())
                .then(|| thread_title.clone())
                .or_else(|| self.titles.get(cur).filter(|t| !t.is_empty()).cloned());
            return (thread_id.clone(), title);
        }
        let title = self.titles.get(cur).filter(|t| !t.is_empty()).cloned();
        (cur.to_string(), title)
    }
}
