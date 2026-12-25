//! Antigravity's permission requests as approval cards (T-140). `agy acp` asks over JSON-RPC on
//! its own output, so unlike Claude Code no MCP server is needed: `ask_owner` wraps the run's
//! parser, takes each request before the parser refuses it, asks the broker on a thread of its
//! own and writes the answer to the run's input. Used by `ApprovalSession::start_acp`.

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

use super::{Broker, Decision};
use crate::providers::antigravity_acp;
use crate::providers::process::{Control, LineParser};
use crate::providers::{ProviderEvent, shorten, tool_detail};

/// One `session/request_permission`, in the words the broker and the cards use.
#[derive(Debug, PartialEq)]
struct Ask {
    session: String,
    tool: String,
    input: Value,
    /// What the chat lists when it is refused.
    detail: String,
    allow: String,
    deny: String,
}

/// Reads a permission request. `None` for any other line, for Central's own agents tools (the run's
/// parser allows those) and for a request without a plain "allow once": the parser refuses it.
fn read(line: &str) -> Option<Ask> {
    if !line.contains("session/request_permission") {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    if v["method"] != "session/request_permission"
        || crate::subagents::parent::allow_own_tool(line).is_some()
    {
        return None;
    }
    let p = &v["params"];
    // Only the once options: "always" would be saved in the owner's Antigravity settings.
    let option = |kind: &str| {
        let o = p["options"]
            .as_array()?
            .iter()
            .find(|o| o["kind"] == kind)?;
        Some(o["optionId"].clone())
    };
    let answer = |outcome: Value| {
        json!({ "jsonrpc": "2.0", "id": v["id"], "result": { "outcome": outcome } }).to_string()
    };
    let allow = answer(json!({ "outcome": "selected", "optionId": option("allow_once")? }));
    let deny = answer(match option("reject_once") {
        Some(id) => json!({ "outcome": "selected", "optionId": id }),
        None => json!({ "outcome": "cancelled" }),
    });
    let call = &p["toolCall"];
    let args = if call["args"].is_object() {
        &call["args"]
    } else {
        &call["rawInput"]
    };
    let title = call["title"].as_str().unwrap_or_default();
    Some(Ask {
        session: p["sessionId"].as_str()?.to_string(),
        tool: call["name"].as_str().unwrap_or("action").to_string(),
        input: input(args, title),
        // As the step's own line has it, so the chat can tell which step was denied.
        detail: match tool_detail(args) {
            d if d.is_empty() => shorten(title, 80),
            d => d,
        },
        allow,
        deny,
    })
}

/// The request's arguments with the names the broker and the cards look for (`command`,
/// `file_path`, `content`) beside Antigravity's own, so nothing it sent is left out.
fn input(args: &Value, title: &str) -> Value {
    let mut out = args.as_object().cloned().unwrap_or_default();
    for (ours, theirs) in [
        ("command", &["CommandLine"][..]),
        ("cwd", &["Cwd", "WorkingDirectory"]),
        ("file_path", &["Path", "TargetFile", "AbsolutePath"]),
        ("content", &["Content"]),
        ("description", &["toolSummary"]),
    ] {
        if let Some(value) = theirs.iter().find_map(|k| args[*k].as_str()) {
            out.insert(ours.into(), json!(value));
        }
    }
    if out.is_empty() && !title.is_empty() {
        out.insert("description".into(), json!(title));
    }
    Value::Object(out)
}

/// Wraps `parser` so the run's permission requests go to the owner through `broker`'s `session`.
/// `control` is the run's input, set once the process is up. A denied step is listed before the
/// next line's events, and the agent is told why (`antigravity_acp::deny`).
pub(super) fn ask_owner(
    broker: Broker,
    session: String,
    control: Arc<OnceLock<Arc<Control>>>,
    mut parser: LineParser,
) -> LineParser {
    let refused: Arc<Mutex<Vec<ProviderEvent>>> = Arc::default();
    Box::new(move |line: &str| {
        let mut out: Vec<ProviderEvent> =
            std::mem::take(&mut *refused.lock().unwrap_or_else(|e| e.into_inner()));
        let Some(ask) = read(line) else {
            out.extend(parser(line));
            return out;
        };
        antigravity_acp::set_asking(&ask.session, true);
        let waiter = broker.request(&session, &ask.tool, ask.input);
        let (refused, control) = (Arc::clone(&refused), Arc::clone(&control));
        std::thread::spawn(move || {
            let decision = waiter.wait();
            let control = control.wait();
            antigravity_acp::set_asking(&ask.session, false);
            // A failed write means the run has ended: nothing is left to answer.
            let _ = match decision {
                Decision::Allow { .. } => control.send_line(&ask.allow),
                Decision::Deny { message } => {
                    refused.lock().unwrap_or_else(|e| e.into_inner()).push(
                        ProviderEvent::Refused {
                            tool: ask.tool,
                            detail: ask.detail,
                        },
                    );
                    antigravity_acp::deny(&ask.session, &message, || control.send_line(&ask.deny))
                }
            };
        });
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `agy acp` 1.6.2 sent it (probe, 2026-12-23), shortened.
    const RUN: &str = r#"{"jsonrpc":"2.0","method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"c1","name":"run_command","args":{"CommandLine":"Get-ChildItem .","WaitMsBeforeAsync":5000},"title":"Get-ChildItem ."},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"deny","name":"Deny","kind":"reject_once"}]},"id":"1"}"#;

    fn picked(line: &str) -> String {
        let v: Value = serde_json::from_str(line).unwrap();
        assert_eq!(v["id"], "1");
        v["result"]["outcome"]["optionId"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_command_request_is_read_with_both_answers() {
        let ask = read(RUN).unwrap();
        assert_eq!(
            (ask.session.as_str(), ask.tool.as_str()),
            ("s1", "run_command")
        );
        assert_eq!(ask.input["command"], "Get-ChildItem .");
        assert_eq!(ask.input["WaitMsBeforeAsync"], 5000);
        assert_eq!(picked(&ask.allow), "allow");
        assert_eq!(picked(&ask.deny), "deny");
    }

    #[test]
    fn other_lines_own_tools_and_requests_without_allow_once_are_left_to_the_parser() {
        assert!(read(r#"{"method":"session/update","params":{}}"#).is_none());
        let own = RUN.replace(
            r#""title":"Get-ChildItem .""#,
            r#""title":"MCP Tool hub_list_models""#,
        );
        assert!(read(&own).is_none());
        assert!(read(&RUN.replace("allow_once", "allow_always")).is_none());
    }

    #[test]
    fn a_file_request_names_the_file_and_an_unknown_one_keeps_its_title() {
        let file = input(
            &json!({ "Path": "C:/w/a.txt", "Content": "hi" }),
            "File a.txt",
        );
        assert_eq!(file["file_path"], "C:/w/a.txt");
        assert_eq!(file["content"], "hi");
        assert_eq!(
            input(&Value::Null, "Do it"),
            json!({ "description": "Do it" })
        );
    }
}
