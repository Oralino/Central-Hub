//! Names a new chat whose first reply came without the title line `names::INSTRUCTION` asks for
//! (T-186). Models skip that line now and then, so Central then asks once more in a call of its
//! own. It goes to the chat's own provider: whoever uses the app may have only that one.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use super::handoff::{self, WriterContext};
use super::model::{Role, Tool};
use super::{ChatsState, names};
use crate::providers::credentials::{WindowsCredentialStore, load_provider_key};
use crate::providers::process::{self, Limits, LineParser};
use crate::providers::{Effort, PermissionMode, openai};
use crate::store::StoreState;

/// Plain text, not the title line: small local models garble the tag.
const SYSTEM: &str = "You name chats. You get the start of a chat between a user and an \
assistant. Don't answer it, don't do what it asks and use no tools. Reply with the name only, on \
one line, as plain text: 3 to 6 words that say what the user wants, in the language the user's \
message is written in (an English message gets an English name).";

/// How much of the user's message and of the reply the call gets.
const ASKED_CHARS: usize = 1_500;
const REPLY_CHARS: usize = 500;
/// Waits before each try: a busy provider may answer a little later.
const WAITS: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_secs(10),
    Duration::from_secs(45),
];

/// Chats being named now, so a quick next reply doesn't ask twice.
static BUSY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Names the chat in the background if it still waits for a name. Called by
/// `RunForwarder::name_chat` when a new chat's first reply ended without one, and after each later
/// reply. Until it works the chat keeps the title it has.
pub fn name_later(app: &AppHandle, tool: Tool, id: &str) {
    // Grok names its own chats from the conversation; asking again would use up the plan (T-230).
    if tool == Tool::Grok {
        return;
    }
    if !app.state::<ChatsState>().is_unnamed(tool, id) {
        return;
    }
    let busy = || BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let key = super::archives::archive_key(tool, id);
    if !busy().insert(key.clone()) {
        return;
    }
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        crate::guard::caught("naming a chat", || {
            if let Err(e) = name_now(&app, tool, &id) {
                eprintln!("central-hub: couldn't name a chat ({e})");
            }
        });
        busy().remove(&key);
    });
}

fn name_now(app: &AppHandle, tool: Tool, id: &str) -> Result<(), String> {
    let chats = app.state::<ChatsState>();
    // A CLI may write a new chat's file a moment after its reply.
    let mut ctx = handoff::collect_writer_context(&chats, tool, id);
    for _ in 0..10 {
        if ctx.as_ref().is_ok_and(|c| !c.messages.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        ctx = handoff::collect_writer_context(&chats, tool, id);
    }
    let ctx = ctx?;
    let prompt = prompt_for(&ctx).ok_or("it has no message to go by")?;
    let mut failed = None;
    for wait in WAITS {
        std::thread::sleep(wait);
        // The owner may have named or deleted it meanwhile.
        if !chats.is_unnamed(tool, id) {
            return Ok(());
        }
        match ask(app, &chats, &ctx, &prompt) {
            Ok(answer) => {
                if let Some(name) = names::name_in_answer(&answer) {
                    chats.names.set_auto(&chats.name_keys(tool, id), &name)?;
                    let _ = app.emit("chats-changed", ());
                    return Ok(());
                }
            }
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) => Err(e), // asked again after the next reply
        None => {
            // It answers, but never with a name: don't spend more calls on it.
            chats.names.give_up(&chats.name_keys(tool, id))?;
            Err("its model gives no name".into())
        }
    }
}

/// The user's first message and the start of the reply, or `None` without a message.
fn prompt_for(ctx: &WriterContext) -> Option<String> {
    let first = |role: Role, max: usize| {
        ctx.messages
            .iter()
            .filter(|m| m.role == role)
            .map(|m| handoff::spoken_text(m).trim().to_string())
            .find(|t| !t.is_empty())
            .map(|t| t.chars().take(max).collect::<String>())
    };
    let asked = first(Role::User, ASKED_CHARS)?;
    let reply = first(Role::Assistant, REPLY_CHARS).unwrap_or_default();
    Some(format!(
        "<chat>\nUser: {asked}\n\nAssistant: {reply}\n</chat>\n\nName this chat."
    ))
}

/// One call to the chat's own provider, with its cheapest setting there.
fn ask(
    app: &AppHandle,
    chats: &ChatsState,
    ctx: &WriterContext,
    prompt: &str,
) -> Result<String, String> {
    if ctx.active_tool == Tool::Codex {
        return ask_codex(app, chats, ctx, prompt);
    }
    let mut ctx = ctx.clone();
    match ctx.active_tool {
        // Every Claude plan has Haiku; a Local or API model answers for itself.
        Tool::ClaudeCode if ctx.active_source.is_none() => ctx.active_model = "haiku".into(),
        Tool::Antigravity => {
            // The model with its level, as the conversation file names it.
            ctx.active_model = super::agy_conversation_file(&chats.roots, &ctx.summary.id)
                .and_then(|p| crate::providers::antigravity_acp::last_model(&p))
                .ok_or("its model isn't known")?;
            ctx.active_effort = None;
        }
        _ => {}
    }
    let settings = app.state::<StoreState>().get_settings();
    handoff::run_chat_model_writer(app, chats, &settings, &ctx, SYSTEM, prompt).map(|(t, _)| t)
}

/// `codex exec --ephemeral`, so the call isn't saved as a chat, with the chat's own model.
fn ask_codex(
    app: &AppHandle,
    chats: &ChatsState,
    ctx: &WriterContext,
    prompt: &str,
) -> Result<String, String> {
    let codex = openai::find_codex_program().ok_or("the Codex CLI wasn't found")?;
    let model = ctx.active_model.trim();
    let mut cmd = openai::codex_command(
        codex.program,
        handoff::handoff_temp_dir()?,
        &format!("{SYSTEM}\n\n{prompt}"),
        (!model.is_empty()).then_some(model),
        Some(Effort::Low),
        PermissionMode::Plan,
    );
    // `node codex.js` when the npm shim was bypassed.
    cmd.args.splice(0..0, codex.prefix);
    if !openai::codex_logged_in(&chats.roots.codex_dir()) {
        let key =
            load_provider_key(&WindowsCredentialStore, "openai")?.ok_or("Codex isn't signed in")?;
        cmd.env
            .push(("CODEX_API_KEY".into(), key.expose().to_string()));
    }
    let mut parser = openai::CodexParser::with_model(model);
    let parse: LineParser = Box::new(move |line: &str| parser.line(line));
    let limits = Limits {
        idle: Duration::from_secs(60),
        grace: Duration::from_secs(5),
        raw_lines: false,
        stderr_lines: false,
    };
    let task = process::start(cmd, parse, limits).map_err(|e| e.to_string())?;
    let meter = super::runs::chat_meter(Tool::Codex, None, model.to_string());
    handoff::drain_metered(app, task, meter)
}
