//! The instructions every hub chat gets, whatever model answers it (T-121), so charts, file
//! cards and question cards look the same in every chat. One text per kind of agent, built from
//! the same parts: Claude Code gets it with `--append-system-prompt`, Codex as the thread's
//! `developerInstructions`, Antigravity through the ACP system prompt append, and plain chats
//! (Ollama, Strata, FreeLLMAPI, Anthropic and OpenAI APIs) as their system message.
//!
//! A question an agent asks with its own tool (Codex's `request_user_input_async`, Antigravity's
//! `ask_question`) reaches the chat as a ` ```question ` block made by `question_block`, the
//! same block a plain model is told to write, so one renderer draws every question card.

use serde_json::{Value, json};

/// File paths, so the chat's file cards find them. Every agent.
const FILES: &str = "When you mention a file you made, changed or want the user to open, \
write its path relative to the working folder in backticks on its own, for example \
`src/billing/webhooks.ts`, or `src/billing/webhooks.ts:12` for a line. Do not wrap paths in \
links, and do not use paths outside the working folder.";

/// The one chart format the chat draws. Every agent.
const CHARTS: &str = "To show numbers as a chart, write a fenced code block whose language is \
`chart` holding one line of JSON, for example \
{\"type\":\"bar\",\"title\":\"Failures\",\"labels\":[\"Mon\",\"Tue\"],\"series\":[{\"name\":\"Failed\",\"values\":[3,5]}]} \
(type is bar, line or pie). Do not draw charts as Mermaid, HTML files or images.";

/// Pictures: the chat shows a local image from a Markdown image link.
const IMAGES: &str = "To show a picture from the working folder, use a Markdown image with its \
relative path, for example ![Chart](out/chart.png).";

/// How a model with no question tool asks the user (plain chats).
const ASK_WITH_BLOCK: &str = "To ask the user to choose between options, write a fenced code \
block whose language is `question` holding one line of JSON, for example \
{\"question\":\"Which chart type?\",\"options\":[\"Bar\",\"Line\",\"Pie\"]} (add \
\"multiSelect\":true when several may be picked), then end your reply and wait: the answer \
comes as the user's next message. Ask at most one such block per reply.";

/// Codex asks with its own tool; without this it waits inside the turn in `sleep` calls.
const ASK_CODEX: &str = "To ask the user to choose between options, use request_user_input_async \
with the options, then end your turn without waiting or sleeping: the answer comes as the \
user's next message.";

/// Antigravity asks with its own tool and already ends the turn.
const ASK_ANTIGRAVITY: &str = "To ask the user to choose between options, use ask_question with \
the options, then end your turn: the answer comes as the user's next message.";

/// Grok asks with its own tool; the hub answers that the question is on screen.
const ASK_GROK: &str = "To ask the user to choose between options, use AskQuestion with the \
options, then end your turn: the answer comes as the user's next message.";

/// The chart and picture rules plus file paths: what every agent shares.
fn common() -> String {
    format!(
        "{FILES} {CHARTS} {IMAGES} {}",
        crate::chats::names::INSTRUCTION
    )
}

/// Claude Code (Claude plans and Local · API models on the Claude Code engine): it asks with
/// `AskUserQuestion` through the hub's approval server, so it needs no question rule.
pub fn claude_code() -> String {
    common()
}

/// Codex chats: `developerInstructions` on `thread/start` and `thread/resume`.
pub fn codex() -> String {
    format!("{} {ASK_CODEX}", common())
}

/// Antigravity chats: the ACP system prompt append on `session/new` and `session/resume`.
pub fn antigravity() -> String {
    format!("{} {ASK_ANTIGRAVITY}", common())
}

/// Grok chats: `_meta.rules` on `session/new` and `session/resume`.
pub fn grok() -> String {
    format!("{} {ASK_GROK}", common())
}

/// Plain chats: the system message. They have no tools, so they ask with a block.
pub fn plain() -> String {
    format!("{} {ASK_WITH_BLOCK}", common())
}

/// One question for `question_block`, in the chat's shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub question: String,
    pub options: Vec<String>,
    pub multi_select: bool,
}

/// The question rule for a Claude Code run without `AskUserQuestion`: Claude Code's simple mode
/// (`CLAUDE_CODE_SIMPLE=1`, which Strata asks for at small context sizes) keeps only its basic
/// tools, so it asks with the block, like a plain chat. Added by `claude_backend::apply`.
pub fn claude_code_simple_ask() -> &'static str {
    ASK_WITH_BLOCK
}

/// The questions in an Antigravity `ask_question` tool call's arguments
/// (`{"questions":[{"question","options","is_multi_select"}]}`); empty when there are none.
pub fn antigravity_questions(args: &Value) -> Vec<Question> {
    questions_from(args, "question", "is_multi_select")
}

/// The questions of a Codex async `agentMessage` item (`questions: [{title, options}]`).
pub fn codex_questions(item: &Value) -> Vec<Question> {
    questions_from(item, "title", "multiSelect")
}

/// The questions of Grok's `ask_user_question` request, in either of its two forms (T-230).
pub fn grok_questions(params: &Value) -> Vec<Question> {
    let asked = questions_from(params, "question", "multiSelect");
    if asked.is_empty() {
        questions_from(params, "prompt", "allowMultiple")
    } else {
        asked
    }
}

fn questions_from(v: &Value, text_key: &str, multi_key: &str) -> Vec<Question> {
    v["questions"]
        .as_array()
        .map(|qs| {
            qs.iter()
                .filter_map(|q| {
                    let question = q[text_key].as_str()?.trim().to_string();
                    if question.is_empty() {
                        return None;
                    }
                    let options = q["options"]
                        .as_array()
                        .map(|o| {
                            o.iter()
                                .filter_map(|x| {
                                    x.as_str()
                                        .or_else(|| x["label"].as_str())
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(Question {
                        question,
                        options,
                        multi_select: q[multi_key].as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The ` ```question ` block the chat draws as a question card, on lines of its own; empty for
/// no questions. A backtick in the JSON is escaped, so the text can never close the fence.
pub fn question_block(questions: &[Question]) -> String {
    if questions.is_empty() {
        return String::new();
    }
    let qs: Vec<Value> = questions
        .iter()
        .map(|q| {
            let mut v = json!({ "question": q.question, "options": q.options });
            if q.multi_select {
                v["multiSelect"] = json!(true);
            }
            v
        })
        .collect();
    let body = json!({ "questions": qs })
        .to_string()
        .replace('`', "\\u0060");
    format!("\n\n```question\n{body}\n```\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_gets_the_same_chart_and_file_rules() {
        for text in [claude_code(), codex(), antigravity(), plain()] {
            assert!(text.contains("language is `chart`"));
            assert!(text.contains("in backticks on its own"));
            assert!(text.contains("Markdown image"));
        }
        assert!(!claude_code().contains("question"));
        assert!(codex().contains("request_user_input_async"));
        assert!(antigravity().contains("ask_question"));
        assert!(plain().contains("language is `question`"));
    }

    #[test]
    fn native_questions_become_one_block() {
        let agy = json!({"questions":[{"question":"Which?","options":["Bar","Line"],"is_multi_select":true}]});
        let codex = json!({"questions":[{"title":"Which?","options":["Bar","Line"]}]});
        let a = antigravity_questions(&agy);
        let c = codex_questions(&codex);
        assert_eq!(a[0].options, vec!["Bar", "Line"]);
        assert!(a[0].multi_select && !c[0].multi_select);
        assert_eq!(
            question_block(&c),
            "\n\n```question\n{\"questions\":[{\"question\":\"Which?\",\"options\":[\"Bar\",\"Line\"]}]}\n```\n"
        );
        assert!(question_block(&a).contains("\"multiSelect\":true"));
    }

    #[test]
    fn empty_or_odd_input_gives_no_block_and_backticks_cannot_close_the_fence() {
        assert!(question_block(&antigravity_questions(&json!({}))).is_empty());
        assert!(codex_questions(&json!({"questions":[{"title":"  "}]})).is_empty());
        let q = codex_questions(&json!({"questions":[{"title":"Use ``` here?"}]}));
        let block = question_block(&q);
        assert_eq!(block.matches("```").count(), 2);
    }
}
