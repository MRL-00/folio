use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rune::TextEdit;

use super::edit::{self, AppliedKind, Edit};
use super::process::{self, ClaudeParser, CodexParser, Installed, ParserOutcome};
use super::*;

static NEXT_TMP: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "folio-agent-{tag}-{}-{}",
        std::process::id(),
        NEXT_TMP.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn test_state(installed: Installed) -> AppState {
    let mut state = AppState {
        agent: AgentState {
            provider: Provider::Claude,
            installed,
            chats: HashMap::new(),
            active: None,
            waker: None,
            next_id: 1,
            empty_draft: TextEdit::new(""),
        },
        ..AppState::default()
    };
    assert!(crate::shell::open_path(
        &mut state,
        &crate::shared::fixture("Folio intake form.pdf")
    ));
    state
}

fn field_map(state: &AppState) -> HashMap<String, String> {
    crate::forms::fields(state)
        .into_iter()
        .map(|field| (field.name, field.value))
        .collect()
}

#[test]
fn parses_path_from_noisy_login_shell_output() {
    let output = "Last login: today\n__FOLIO_PATH_START__/opt/homebrew/bin:/usr/local/bin__FOLIO_PATH_END__\n";
    assert_eq!(
        process::parse_path_output(output).as_deref(),
        Some("/opt/homebrew/bin:/usr/local/bin")
    );
    assert_eq!(process::parse_path_output("no markers here"), None);
    assert_eq!(
        process::parse_path_output("__FOLIO_PATH_START____FOLIO_PATH_END__"),
        None
    );
}

#[test]
fn finds_only_executable_tools_in_path_order() {
    use std::os::unix::fs::PermissionsExt;
    let first = temp_dir("path-first");
    let second = temp_dir("path-second");
    let not_exec = first.join("claude");
    fs::write(&not_exec, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&not_exec, fs::Permissions::from_mode(0o644)).unwrap();
    let executable = write_script(&second, "claude", "#!/bin/sh\n");
    let codex = write_script(&first, "codex", "#!/bin/sh\n");

    let found = process::discover_in_dirs(&[first.clone(), second.clone()]);
    assert_eq!(found.claude.as_deref(), Some(executable.as_path()));
    assert_eq!(found.codex.as_deref(), Some(codex.as_path()));
    assert!(found.both());
    assert_eq!(found.first_available(), Some(Provider::Claude));
    assert_eq!(found.resolve(Provider::Claude), Some(Provider::Claude));

    let empty = temp_dir("path-empty");
    assert_eq!(
        process::discover_in_dirs(std::slice::from_ref(&empty)),
        Installed::default()
    );
    assert_eq!(Installed::default().resolve(Provider::Claude), None);
    let _ = fs::remove_dir_all(&first);
    let _ = fs::remove_dir_all(&second);
    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn merged_path_keeps_injected_path_first_and_deduplicates() {
    let dirs =
        process::merged_search_path(Some("/app/bin:/shared/bin"), Some("/login/bin:/shared/bin"));
    assert_eq!(dirs[0], PathBuf::from("/app/bin"));
    assert_eq!(dirs[1], PathBuf::from("/shared/bin"));
    assert_eq!(dirs[2], PathBuf::from("/login/bin"));
    let count = dirs
        .iter()
        .filter(|dir| **dir == Path::new("/shared/bin"))
        .count();
    assert_eq!(count, 1);
    assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
}

#[test]
fn probes_login_shell_path_with_a_shell_script() {
    let dir = temp_dir("probe");
    let shell = write_script(
        &dir,
        "fake-shell",
        "#!/bin/sh\nprintf 'warning: something\\n__FOLIO_PATH_START__/fake/claude/bin:/usr/bin__FOLIO_PATH_END__\\n'\n",
    );
    let probed = process::probe_login_path_with(shell.to_str().unwrap(), true);
    assert_eq!(probed.as_deref(), Some("/fake/claude/bin:/usr/bin"));
    let silent = write_script(&dir, "silent-shell", "#!/bin/sh\nexit 1\n");
    assert_eq!(
        process::probe_login_path_with(silent.to_str().unwrap(), false),
        None
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn claude_commands_disable_tools_and_request_stream_json() {
    let claude = process::args_for(Provider::Claude);
    assert_eq!(claude[0], "-p");
    assert_eq!(claude[1], "--output-format");
    assert_eq!(claude[2], "stream-json");
    let tools = claude.iter().position(|arg| *arg == "--tools").unwrap();
    assert_eq!(claude.get(tools + 1), Some(&""));
    let denied = claude
        .iter()
        .position(|arg| *arg == "--disallowedTools")
        .unwrap();
    assert_eq!(claude.get(denied + 1), Some(&"mcp__*"));
    assert!(claude.contains(&"--no-session-persistence"));

    let codex = process::args_for(Provider::Codex);
    assert_eq!(&codex[..2], &["exec", "--json"]);
    let sandbox = codex.iter().position(|arg| *arg == "--sandbox").unwrap();
    assert_eq!(codex.get(sandbox + 1), Some(&"read-only"));
    assert!(codex.contains(&"--ephemeral"));
    assert_eq!(codex.last(), Some(&"-"));
}

#[test]
fn claude_stream_json_uses_deltas_once_and_ignores_duplicate_full_messages() {
    let sample = [
        r#"{"type":"system","subtype":"init","cwd":"/repo","session_id":"s1","tools":[]}"#,
        r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Filled "}}}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"5 fields."}}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Filled 5 fields."}]}}"#,
        r#"{"type":"result","subtype":"success","is_error":false,"result":"Filled 5 fields."}"#,
    ];
    let mut parser = ClaudeParser::default();
    for line in sample {
        parser.feed_line(line).unwrap();
    }
    assert_eq!(parser.text(), "Filled 5 fields.");
    match parser.finish() {
        ParserOutcome::Done(text) => assert_eq!(text, "Filled 5 fields."),
        _ => panic!("expected done"),
    }
}

#[test]
fn claude_stream_json_supports_full_messages_without_partials() {
    let sample = [
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello "},{"type":"text","text":"there."}]}}"#,
        r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello there."}"#,
    ];
    let mut parser = ClaudeParser::default();
    for line in sample {
        parser.feed_line(line).unwrap();
    }
    match parser.finish() {
        ParserOutcome::Done(text) => assert_eq!(text, "Hello there."),
        _ => panic!("expected done"),
    }
}

#[test]
fn claude_stream_json_falls_back_to_result_and_reports_errors() {
    let mut result_only = ClaudeParser::default();
    result_only
        .feed_line(r#"{"type":"result","subtype":"success","is_error":false,"result":"Done."}"#)
        .unwrap();
    assert!(matches!(result_only.finish(), ParserOutcome::Done(text) if text == "Done."));

    let mut failed = ClaudeParser::default();
    failed
        .feed_line(
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Credit balance too low"}"#,
        )
        .unwrap();
    assert!(
        matches!(failed.finish(), ParserOutcome::Error(message) if message == "Credit balance too low")
    );

    let mut malformed = ClaudeParser::default();
    assert!(
        malformed
            .feed_line("{not json")
            .unwrap_err()
            .contains("Unexpected output from Claude")
    );
    let empty = ClaudeParser::default();
    assert!(matches!(empty.finish(), ParserOutcome::Empty));
}

#[test]
fn codex_json_parses_agent_messages_and_updates_without_duplicates() {
    let sample = [
        r#"{"type":"thread.started","thread_id":"t1"}"#,
        r#"{"type":"turn.started"}"#,
        r#"{"type":"item.completed","item":{"id":"item_0","type":"reasoning","text":"Thinking"}}"#,
        r#"{"type":"item.updated","item":{"id":"item_1","type":"agent_message","text":"Filled"}}"#,
        r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Filled 5 fields."}}"#,
        r#"{"type":"turn.completed","usage":{"input_tokens":1,"output_tokens":2}}"#,
    ];
    let mut parser = CodexParser::default();
    for line in sample {
        parser.feed_line(line).unwrap();
    }
    assert_eq!(parser.text(), "Filled 5 fields.");
    match parser.finish() {
        ParserOutcome::Done(text) => assert_eq!(text, "Filled 5 fields."),
        _ => panic!("expected done"),
    }
}

#[test]
fn codex_json_reports_turn_failure_and_supports_legacy_events() {
    let mut failed = CodexParser::default();
    failed
        .feed_line(r#"{"type":"turn.failed","error":{"message":"Not logged in"}}"#)
        .unwrap();
    assert!(matches!(failed.finish(), ParserOutcome::Error(message) if message == "Not logged in"));

    let mut legacy = CodexParser::default();
    legacy
        .feed_line(r#"{"type":"agent_message","message":"First."}"#)
        .unwrap();
    legacy
        .feed_line(r#"{"type":"agent_message","message":"Second."}"#)
        .unwrap();
    assert!(matches!(legacy.finish(), ParserOutcome::Done(text) if text == "First.\n\nSecond."));

    let mut malformed = CodexParser::default();
    assert!(
        malformed
            .feed_line("{oops")
            .unwrap_err()
            .contains("Unexpected output from Codex")
    );
}

#[test]
fn edit_validation_accepts_form_and_markdown_blocks() {
    let fields = vec!["name".to_owned(), "email".to_owned()];
    let raw = "Filled the form.\n\n```folio\n{\"kind\":\"form_values\",\"values\":{\"name\":\"Aroha\",\"email\":\"a@b.c\"}}\n```\n";
    let (display, edit) = edit::parse_edit_response(raw, &fields).unwrap();
    assert_eq!(display, "Filled the form.");
    let Some(Edit::FormValues(pairs)) = edit else {
        panic!("expected form edit")
    };
    let mut sorted = pairs;
    sorted.sort();
    assert_eq!(
        sorted,
        vec![
            ("email".to_owned(), "a@b.c".to_owned()),
            ("name".to_owned(), "Aroha".to_owned()),
        ]
    );

    let raw = "Tidied the wording.\n\n```folio\n{\"kind\":\"markdown_replace\",\"text\":\"# Folio\\n\\nA tiny viewer.\\n\"}\n```";
    let (display, edit) = edit::parse_edit_response(raw, &[]).unwrap();
    assert_eq!(display, "Tidied the wording.");
    assert_eq!(
        edit,
        Some(Edit::MarkdownReplace(
            "# Folio\n\nA tiny viewer.\n".to_owned()
        ))
    );

    let plain = "This is just an answer.";
    assert_eq!(
        edit::parse_edit_response(plain, &fields).unwrap(),
        ("This is just an answer.".to_owned(), None)
    );
}

#[test]
fn edit_validation_rejects_bad_shapes_unknown_fields_and_bad_fences() {
    let fields = vec!["name".to_owned(), "email".to_owned()];
    let cases = [
        (
            "```folio\n{\"kind\":\"form_values\",\"values\":{\"nope\":\"x\"}}\n```",
            "Unknown form field `nope`",
        ),
        (
            "```folio\n{\"kind\":\"form_values\",\"values\":{\"name\":42}}\n```",
            "must be a string",
        ),
        (
            "```folio\n{\"kind\":\"form_values\",\"values\":{}}\n```",
            "no field values",
        ),
        (
            "```folio\n{\"kind\":\"form_values\",\"values\":{\"name\":\"x\"},\"extra\":1}\n```",
            "Unexpected field `extra`",
        ),
        ("```folio\n{\"kind\":\"other\"}\n```", "Unknown edit kind"),
        (
            "```folio\n{\"kind\":\"markdown_replace\",\"text\":\"   \"}\n```",
            "Markdown edit text is empty",
        ),
        (
            "```folio\n{\"kind\":\"form_values\",\"values\":{\"name\":\"x\"}}\n",
            "not closed",
        ),
        ("```folio\nnot json\n```", "not valid JSON"),
        (
            "```folio\n{\"kind\":\"markdown_replace\",\"text\":\"x\"}\n```\nTrailing",
            "must be the last part",
        ),
        (
            "```folio bad\n{\"kind\":\"markdown_replace\",\"text\":\"x\"}\n```",
            "on its own line",
        ),
    ];
    for (raw, expected) in cases {
        let err = edit::parse_edit_response(raw, &fields).unwrap_err();
        assert!(err.contains(expected), "expected {expected:?} in {err:?}");
    }
    let err = edit::parse_edit_response(
        "```folio\n{\"kind\":\"form_values\",\"values\":{\"name\":\"x\"}}\n```",
        &[],
    )
    .unwrap_err();
    assert!(err.contains("no form fields"));
}

#[test]
fn visible_reply_hides_the_edit_block_and_partial_fences() {
    assert_eq!(
        edit::visible_reply_text("Hello\n\n```folio\n{\"kind\""),
        "Hello"
    );
    assert_eq!(edit::visible_reply_text("Hello\n\n``"), "Hello");
    assert_eq!(edit::visible_reply_text("Hello\n\n```f"), "Hello");
    assert_eq!(edit::visible_reply_text("  plain answer  "), "plain answer");
    assert_eq!(edit::visible_reply_text("```"), "");
    assert_eq!(edit::visible_reply_text("  hello  "), "hello");
}

#[test]
fn prompt_includes_document_context_fields_and_fixed_format() {
    let state = test_state(scene_installed_claude());
    let prompt = edit::build_prompt(&state, "Fill this in with my details", &[]);
    assert!(prompt.contains("Document: Folio intake form.pdf (PDF)"));
    assert!(prompt.contains("- name: full_name"));
    assert!(prompt.contains("kind: text"));
    assert!(prompt.contains("Contractor full name"));
    assert!(prompt.contains("form_values"));
    assert!(prompt.contains("Fill this in with my details"));
    assert!(prompt.contains("no tools"));

    let mut markdown_state = AppState::default();
    assert!(crate::shell::open_path(
        &mut markdown_state,
        &crate::shared::fixture("README.md")
    ));
    let history = vec![
        Message {
            id: 1,
            role: Role::User,
            text: "Earlier question".to_owned(),
            status: ReplyStatus::Done,
            error: None,
            applied: None,
        },
        Message {
            id: 2,
            role: Role::Assistant,
            text: "Earlier answer".to_owned(),
            status: ReplyStatus::Done,
            error: None,
            applied: None,
        },
    ];
    let prompt = edit::build_prompt(&markdown_state, "Tighten the intro", &history);
    assert!(prompt.contains("Document: README.md (Markdown)"));
    assert!(prompt.contains("A tiny, fast viewer"));
    assert!(prompt.contains("markdown_replace"));
    assert!(prompt.contains("User: Earlier question"));
    assert!(prompt.contains("Assistant: Earlier answer"));
}

#[test]
fn markdown_edit_applies_and_undo_restores_the_source() {
    let mut state = AppState::default();
    assert!(crate::shell::open_path(
        &mut state,
        &crate::shared::fixture("README.md")
    ));
    let before = crate::markdown::text(&state).unwrap();
    let raw = "Tidied the wording.\n\n```folio\n{\"kind\":\"markdown_replace\",\"text\":\"# Folio\\n\\nA tiny, fast viewer.\\n\"}\n```";
    let (_, edit) = edit::parse_edit_response(raw, &[]).unwrap();
    let applied = apply_edit(&mut state, edit.unwrap()).unwrap();
    assert_eq!(applied.kind, AppliedKind::Markdown);
    assert_eq!(applied.label, "Markdown updated");
    assert_eq!(
        crate::markdown::text(&state).as_deref(),
        Some("# Folio\n\nA tiny, fast viewer.\n")
    );
    crate::markdown::undo(&mut state);
    assert_eq!(
        crate::markdown::text(&state).as_deref(),
        Some(before.as_str())
    );
}

#[test]
fn fake_claude_on_path_streams_form_fill_applies_and_undoes() {
    let dir = temp_dir("e2e");
    let script = r#"#!/bin/sh
input=$(cat)
case "$input" in
  *"Folio intake form.pdf"*) ;;
  *) printf '%s\n' '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"missing document context"}'; exit 0 ;;
esac
case "$input" in
  *"name: full_name"*) ;;
  *) printf '%s\n' '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"missing form fields"}'; exit 0 ;;
esac
printf '%s\n' '{"type":"system","subtype":"init"}'
printf '%s\n' '{"type":"stream_event","event":{"type":"message_start","message":{}}}'
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Filled the contractor details."}}}'
sleep 0.2
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"\n\n```folio\n{\"kind\":\"form_values\",\"values\":{\"full_name\":\"Aroha Patel\",\"email\":\"aroha@example.com\",\"ird_number\":\"049-123-456\",\"start_date\":\"3 Feb 2027\",\"hourly_rate\":\"$160 / hour\"}}\n```\n"}}}'
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"text","text":"Filled the contractor details.\n\n```folio\n{\"kind\":\"form_values\",\"values\":{\"full_name\":\"Aroha Patel\",\"email\":\"aroha@example.com\",\"ird_number\":\"049-123-456\",\"start_date\":\"3 Feb 2027\",\"hourly_rate\":\"$160 / hour\"}}\n```\n"}]}}'
printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"Filled the contractor details."}'
"#;
    let claude = write_script(&dir, "claude", script);
    let found = process::discover_with(Some(dir.to_str().unwrap()), None);
    assert_eq!(found.claude.as_deref(), Some(claude.as_path()));
    assert!(found.codex.is_none());

    let mut state = test_state(found);
    let before = field_map(&state);
    start_prompt(&mut state, "Fill this in with my details".to_owned());

    let key = doc_key_for(&state);
    let mut saw_streaming_text = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let streaming_text = state
            .agent
            .chats
            .get(&key)
            .and_then(|chat| {
                chat.messages
                    .iter()
                    .find(|message| message.role == Role::Assistant)
            })
            .is_some_and(|message| {
                message.status == ReplyStatus::Streaming
                    && message.text.contains("Filled the contractor details.")
            });
        if streaming_text {
            saw_streaming_text = true;
        }
        poll(&mut state, 0.0);
        let status = state
            .agent
            .chats
            .get(&key)
            .and_then(|chat| {
                chat.messages
                    .iter()
                    .find(|message| message.role == Role::Assistant)
            })
            .map(|message| message.status);
        if status != Some(ReplyStatus::Streaming) {
            break;
        }
        assert!(Instant::now() < deadline, "agent stream timed out");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        saw_streaming_text,
        "expected the reply to stream before completion"
    );

    let assistant_id = {
        let chat = state.agent.chats.get(&key).unwrap();
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[0].role, Role::User);
        assert_eq!(chat.messages[0].text, "Fill this in with my details");
        let assistant = chat
            .messages
            .iter()
            .find(|message| message.role == Role::Assistant)
            .unwrap();
        assert_eq!(assistant.status, ReplyStatus::Done);
        assert_eq!(assistant.text, "Filled the contractor details.");
        assert!(assistant.error.is_none());
        let applied = assistant.applied.as_ref().expect("applied chip");
        assert_eq!(applied.kind, AppliedKind::FormValues);
        assert_eq!(applied.label, "5 fields filled");
        assert!(applied.undoable);
        assert!(!applied.undone);
        assistant.id
    };

    let after = field_map(&state);
    assert_eq!(after.get("full_name").map(String::as_str), Some("Aroha Patel"));
    assert_eq!(
        after.get("email").map(String::as_str),
        Some("aroha@example.com")
    );
    assert_eq!(
        after.get("hourly_rate").map(String::as_str),
        Some("$160 / hour")
    );
    assert!(state.agent.active.is_none());

    assert!(undo_change(&mut state, &key, assistant_id));
    assert_eq!(field_map(&state), before);
    let assistant = state
        .agent
        .chats
        .get(&key)
        .unwrap()
        .messages
        .iter()
        .find(|message| message.role == Role::Assistant)
        .unwrap();
    let applied = assistant.applied.as_ref().unwrap();
    assert!(applied.undone);
    assert!(!applied.undoable);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stop_cancels_the_running_process_and_marks_the_reply_stopped() {
    let dir = temp_dir("stop");
    let claude = write_script(
        &dir,
        "claude",
        "#!/bin/sh\ncat >/dev/null\nwhile :; do :; done\n",
    );
    let mut state = test_state(Installed {
        claude: Some(claude),
        codex: None,
    });
    start_prompt(&mut state, "Keep going".to_owned());
    thread::sleep(Duration::from_millis(80));
    stop_run(&mut state);
    assert!(state.agent.active.is_none());
    let key = doc_key_for(&state);
    let assistant = state
        .agent
        .chats
        .get(&key)
        .unwrap()
        .messages
        .iter()
        .find(|message| message.role == Role::Assistant)
        .unwrap();
    assert_eq!(assistant.status, ReplyStatus::Stopped);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn view_shows_each_state_and_undo_button_works() {
    let mut state = test_state(scene_installed_both());
    let before = field_map(&state);
    scene_applied(&mut state, false);
    let before_name = field_map(&state).get("full_name").cloned().unwrap_or_default();
    assert_eq!(before_name, "Aroha Patel");
    let mut rt = rune::Runtime::new(
        state,
        crate::shell::view,
        (1080.0, 720.0),
        rune::Env::new(false, 2.0),
    );
    rt.frame(0.0);
    assert!(rt.find("agent-applied").is_some());
    assert!(rt.find("agent-quick-summarise").is_some());
    assert!(rt.find("agent-quick-fill").is_some());
    assert!(rt.find("agent-run").is_some());
    let (px, py) = rt.find("agent-provider").expect("provider switch");
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.agent.provider, Provider::Codex);
    let (x, y) = rt.find("agent-undo").expect("undo button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("agent-undo").is_none());
    let key = doc_key_for(&rt.state);
    let message = rt
        .state
        .agent
        .chats
        .get(&key)
        .unwrap()
        .messages
        .iter()
        .find(|message| message.role == Role::Assistant)
        .unwrap();
    assert!(
        message
            .applied
            .as_ref()
            .is_some_and(|applied| applied.undone)
    );
    assert_eq!(field_map(&rt.state), before);

    let mut streaming = test_state(scene_installed_both());
    scene_streaming(&mut streaming, false);
    let mut rt = rune::Runtime::new(
        streaming,
        crate::shell::view,
        (1080.0, 720.0),
        rune::Env::new(false, 2.0),
    );
    rt.frame(0.0);
    assert!(rt.find("agent-stop").is_some());
    assert!(rt.find("agent-run").is_none());

    let mut missing = test_state(Installed::default());
    scene_not_installed(&mut missing, false);
    let mut rt = rune::Runtime::new(
        missing,
        crate::shell::view,
        (1080.0, 720.0),
        rune::Env::new(false, 2.0),
    );
    rt.frame(0.0);
    assert!(rt.find("agent-not-installed").is_some());
    assert!(rt.find("agent-run").is_none());
    assert!(rt.find("agent-install-claude").is_some());
    assert!(rt.find("agent-install-codex").is_some());

    let mut error = test_state(scene_installed_claude());
    scene_error(&mut error, true);
    let mut rt = rune::Runtime::new(
        error,
        crate::shell::view,
        (1080.0, 720.0),
        rune::Env::new(true, 2.0),
    );
    rt.frame(0.0);
    assert!(rt.find("agent-error").is_some());

    let mut markdown = test_state(scene_installed_both());
    markdown.shell.agent_open = true;
    assert!(crate::shell::open_path(
        &mut markdown,
        &crate::shared::fixture("README.md")
    ));
    let mut rt = rune::Runtime::new(
        markdown,
        crate::shell::view,
        (1080.0, 720.0),
        rune::Env::new(false, 2.0),
    );
    rt.frame(0.0);
    assert!(rt.find("agent-quick-grammar").is_some());
    assert!(rt.find("agent-quick-fill").is_none());
}

#[test]
fn ask_opens_the_panel_and_sends_the_prompt() {
    let dir = temp_dir("ask");
    let claude = write_script(
        &dir,
        "claude",
        "#!/bin/sh\ncat >/dev/null\nsleep 1\n",
    );
    let mut state = test_state(Installed {
        claude: Some(claude),
        codex: None,
    });
    state.shell.agent_open = false;
    ask(&mut state, "Fill this in with my details");
    assert!(state.shell.agent_open, "Ask agent opens the panel");
    let key = doc_key_for(&state);
    let chat = state.agent.chats.get(&key).expect("chat created");
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[0].role, Role::User);
    assert_eq!(chat.messages[0].text, "Fill this in with my details");
    assert_eq!(chat.messages[1].status, ReplyStatus::Streaming);
    stop_run(&mut state);
    let _ = fs::remove_dir_all(&dir);
}
