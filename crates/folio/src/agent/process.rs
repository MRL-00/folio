//! Finding and running the Claude and Codex command-line tools off the UI thread.
//!
//! Discovery probes the user's login shell for PATH because apps launched from Finder do not
//! inherit the terminal's PATH. Document contents are only ever sent to the child on stdin;
//! nothing here logs prompts or replies.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use serde_json::Value;

use super::Provider;

const PATH_MARKER_START: &str = "__FOLIO_PATH_START__";
const PATH_MARKER_END: &str = "__FOLIO_PATH_END__";
const PATH_PROBE_COMMAND: &str = "printf '__FOLIO_PATH_START__%s__FOLIO_PATH_END__' \"$PATH\"";

/// The agent CLI programs found on disk. Empty fields mean that tool is not installed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
}

impl Installed {
    pub fn program(&self, provider: Provider) -> Option<&Path> {
        match provider {
            Provider::Claude => self.claude.as_deref(),
            Provider::Codex => self.codex.as_deref(),
        }
    }

    pub fn has(&self, provider: Provider) -> bool {
        self.program(provider).is_some()
    }

    pub fn any(&self) -> bool {
        self.claude.is_some() || self.codex.is_some()
    }

    pub fn both(&self) -> bool {
        self.claude.is_some() && self.codex.is_some()
    }

    pub fn first_available(&self) -> Option<Provider> {
        if self.claude.is_some() {
            Some(Provider::Claude)
        } else if self.codex.is_some() {
            Some(Provider::Codex)
        } else {
            None
        }
    }

    pub fn resolve(&self, preferred: Provider) -> Option<Provider> {
        if self.has(preferred) {
            Some(preferred)
        } else if self.has(preferred.toggle()) {
            Some(preferred.toggle())
        } else {
            None
        }
    }
}

static DISCOVERED: OnceLock<Installed> = OnceLock::new();

/// Find `claude` and `codex` once per process using the current environment plus the user's
/// login-shell PATH.
pub fn installed() -> Installed {
    DISCOVERED.get_or_init(discover_providers).clone()
}

fn discover_providers() -> Installed {
    let current = std::env::var("PATH").ok();
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(default_shell);
    let login = shell.and_then(|shell| {
        probe_login_path_with(&shell, true).or_else(|| probe_login_path_with(&shell, false))
    });
    discover_with(current.as_deref(), login.as_deref())
}

fn default_shell() -> Option<String> {
    if Path::new("/bin/zsh").is_file() {
        Some("/bin/zsh".to_owned())
    } else if Path::new("/bin/bash").is_file() {
        Some("/bin/bash".to_owned())
    } else {
        None
    }
}

/// Probe a shell for its PATH. `probe_login_path_with` is kept separate so tests can point it
/// at a small script that prints the marker without needing a login shell.
pub(super) fn probe_login_path_with(shell: &str, interactive: bool) -> Option<String> {
    let flag = if interactive { "-ilc" } else { "-lc" };
    let output = Command::new(shell)
        .arg(flag)
        .arg(PATH_PROBE_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse_path_output(&String::from_utf8_lossy(&output.stdout))
}

pub(super) fn parse_path_output(output: &str) -> Option<String> {
    let start = output.find(PATH_MARKER_START)? + PATH_MARKER_START.len();
    let rest = &output[start..];
    let end = rest.find(PATH_MARKER_END)?;
    let path = rest[..end].trim();
    (!path.is_empty()).then(|| path.to_owned())
}

/// Build the search path from the app's own PATH, the login shell's PATH, then common macOS
/// install locations. Earlier entries win.
pub(super) fn merged_search_path(current: Option<&str>, login: Option<&str>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(current) = current {
        push_path_list(&mut dirs, current);
    }
    if let Some(login) = login {
        push_path_list(&mut dirs, login);
    }
    for dir in fallback_dirs() {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn push_path_list(dirs: &mut Vec<PathBuf>, raw: &str) {
    for dir in std::env::split_paths(raw) {
        if dir.as_os_str().is_empty() || dirs.contains(&dir) {
            continue;
        }
        dirs.push(dir);
    }
}

fn fallback_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
        PathBuf::from("/usr/sbin"),
        PathBuf::from("/sbin"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".claude/local"));
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".npm-global/bin"));
    }
    dirs
}

pub(super) fn discover_with(current: Option<&str>, login: Option<&str>) -> Installed {
    let dirs = merged_search_path(current, login);
    discover_in_dirs(&dirs)
}

pub(super) fn discover_in_dirs(dirs: &[PathBuf]) -> Installed {
    Installed {
        claude: find_on_path("claude", dirs),
        codex: find_on_path("codex", dirs),
    }
}

pub(super) fn find_on_path(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn args_for(provider: Provider) -> &'static [&'static str] {
    match provider {
        // No tools at all: Folio applies edits itself, and Claude gets no file or shell access.
        Provider::Claude => &[
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--tools",
            "",
            "--disallowedTools",
            "mcp__*",
            "--no-session-persistence",
        ],
        // Codex runs read-only outside a git checkout, with no saved session files.
        Provider::Codex => &[
            "exec",
            "--json",
            "--sandbox",
            "read-only",
            "--skip-git-repo-check",
            "--ephemeral",
            "-",
        ],
    }
}

/// Shared cancellation handle for the running child process.
pub struct StopControl {
    cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl StopControl {
    pub(super) fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            child: Mutex::new(None),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.kill_child();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn kill_child(&self) {
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            let _ = child.kill();
        }
    }

    fn set_child(&self, mut child: Child) {
        if self.cancelled.load(Ordering::SeqCst) {
            let _ = child.kill();
        }
        if let Ok(mut guard) = self.child.lock() {
            *guard = Some(child);
        }
    }

    fn take_child(&self) -> Option<Child> {
        self.child.lock().ok().and_then(|mut guard| guard.take())
    }
}

pub enum WorkerEvent {
    /// The full accumulated reply so far (not a delta).
    Text(String),
    Done(String),
    Failed {
        text: String,
        message: String,
    },
    Stopped(String),
}

pub struct RunSpec {
    pub provider: Provider,
    pub program: PathBuf,
    pub prompt: String,
    pub cwd: Option<PathBuf>,
}

pub fn spawn_worker(
    spec: RunSpec,
    tx: Sender<WorkerEvent>,
    wake: Option<super::Waker>,
) -> Result<Arc<StopControl>, String> {
    let stop = Arc::new(StopControl::new());
    let stop_thread = Arc::clone(&stop);
    thread::Builder::new()
        .name("folio-agent".to_owned())
        .spawn(move || worker_main(spec, stop_thread, tx, wake))
        .map_err(|err| format!("Could not start the agent worker: {err}"))?;
    Ok(stop)
}

fn send(tx: &Sender<WorkerEvent>, wake: &Option<super::Waker>, event: WorkerEvent) {
    let _ = tx.send(event);
    if let Some(wake) = wake {
        wake();
    }
}

fn worker_main(
    spec: RunSpec,
    stop: Arc<StopControl>,
    tx: Sender<WorkerEvent>,
    wake: Option<super::Waker>,
) {
    let label = spec.provider.label();
    let mut command = Command::new(&spec.program);
    command
        .args(args_for(spec.provider))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = &spec.cwd
        && dir.is_dir()
    {
        command.current_dir(dir);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            send(
                &tx,
                &wake,
                WorkerEvent::Failed {
                    text: String::new(),
                    message: format!("Could not start {label}: {err}"),
                },
            );
            return;
        }
    };
    let stdin = child.stdin.take();
    let Some(stdout) = child.stdout.take() else {
        stop.kill_child();
        send(
            &tx,
            &wake,
            WorkerEvent::Failed {
                text: String::new(),
                message: format!("{label} has no output stream."),
            },
        );
        return;
    };
    let stderr = child.stderr.take();
    let stderr_handle = stderr.map(|stderr| thread::spawn(move || drain_stderr(stderr)));
    stop.set_child(child);

    if let Some(mut stdin) = stdin {
        let _ = stdin.write_all(spec.prompt.as_bytes());
        let _ = stdin.flush();
    }

    let mut parser = match spec.provider {
        Provider::Claude => Parser::Claude(ClaudeParser::default()),
        Provider::Codex => Parser::Codex(CodexParser::default()),
    };
    let mut last = String::new();
    let mut read_error = None;
    for line in BufReader::new(stdout).lines() {
        if stop.is_cancelled() {
            break;
        }
        match line {
            Ok(line) => {
                if let Err(err) = parser.feed_line(&line) {
                    read_error = Some(err);
                    break;
                }
                let current = parser.text();
                if current != last {
                    last = current;
                    send(&tx, &wake, WorkerEvent::Text(last.clone()));
                }
            }
            Err(err) => {
                read_error = Some(format!("Could not read {label} output: {err}"));
                break;
            }
        }
    }
    if read_error.is_some() {
        stop.kill_child();
    }

    let status = stop.take_child().and_then(|mut child| child.wait().ok());
    let stderr_text = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let partial = parser.text();

    if stop.is_cancelled() {
        send(&tx, &wake, WorkerEvent::Stopped(partial));
        return;
    }
    if let Some(message) = read_error {
        send(
            &tx,
            &wake,
            WorkerEvent::Failed {
                text: partial,
                message,
            },
        );
        return;
    }

    let exit_ok = status.is_some_and(|status| status.success());
    match parser.finish() {
        ParserOutcome::Done(text) if exit_ok => {
            send(&tx, &wake, WorkerEvent::Done(text));
        }
        ParserOutcome::Done(text) => {
            let message = exit_message(spec.provider, status.and_then(|s| s.code()), &stderr_text);
            send(&tx, &wake, WorkerEvent::Failed { text, message });
        }
        ParserOutcome::Empty if !exit_ok => {
            let message = exit_message(spec.provider, status.and_then(|s| s.code()), &stderr_text);
            send(
                &tx,
                &wake,
                WorkerEvent::Failed {
                    text: partial,
                    message,
                },
            );
        }
        ParserOutcome::Empty => {
            send(
                &tx,
                &wake,
                WorkerEvent::Failed {
                    text: partial,
                    message: format!("{label} returned an empty reply."),
                },
            );
        }
        ParserOutcome::Error(error) if !exit_ok => {
            let detail = stderr_summary(&stderr_text);
            let message = if detail.is_empty() {
                error
            } else {
                format!("{error}: {detail}")
            };
            send(
                &tx,
                &wake,
                WorkerEvent::Failed {
                    text: partial,
                    message,
                },
            );
        }
        ParserOutcome::Error(error) => {
            send(
                &tx,
                &wake,
                WorkerEvent::Failed {
                    text: partial,
                    message: error,
                },
            );
        }
    }
}

fn exit_message(provider: Provider, code: Option<i32>, stderr_text: &str) -> String {
    let label = provider.label();
    let detail = stderr_summary(stderr_text);
    match code {
        Some(code) if detail.is_empty() => format!("{label} exited with status {code}."),
        Some(code) => format!("{label} exited with status {code}: {detail}"),
        None if detail.is_empty() => format!("{label} stopped unexpectedly."),
        None => format!("{label} stopped unexpectedly: {detail}"),
    }
}

fn stderr_summary(stderr_text: &str) -> String {
    let collapsed = stderr_text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 240 {
        let mut out: String = collapsed.chars().take(239).collect();
        out.push('…');
        out
    } else {
        collapsed
    }
}

fn drain_stderr(mut stderr: std::process::ChildStderr) -> String {
    let mut out = String::new();
    let mut buf = [0u8; 1024];
    loop {
        match stderr.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if out.len() < 4096 {
                    let take = n.min(4096 - out.len());
                    out.push_str(&String::from_utf8_lossy(&buf[..take]));
                }
            }
        }
    }
    out
}

enum Parser {
    Claude(ClaudeParser),
    Codex(CodexParser),
}

impl Parser {
    fn feed_line(&mut self, line: &str) -> Result<(), String> {
        match self {
            Parser::Claude(parser) => parser.feed_line(line),
            Parser::Codex(parser) => parser.feed_line(line),
        }
    }

    fn text(&self) -> String {
        match self {
            Parser::Claude(parser) => parser.text().to_owned(),
            Parser::Codex(parser) => parser.text(),
        }
    }

    fn finish(self) -> ParserOutcome {
        match self {
            Parser::Claude(parser) => parser.finish(),
            Parser::Codex(parser) => parser.finish(),
        }
    }
}

pub(super) enum ParserOutcome {
    Done(String),
    Empty,
    Error(String),
}

/// Incremental parser for `claude -p --output-format stream-json`. Supports both
/// `--include-partial-messages` text deltas and the older full `assistant` message events, and
/// never doubles text when both are present.
#[derive(Default)]
pub(super) struct ClaudeParser {
    text: String,
    in_message_deltas: bool,
    error: Option<String>,
}

impl ClaudeParser {
    pub(super) fn feed_line(&mut self, line: &str) -> Result<(), String> {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            return Ok(());
        }
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|err| format!("Unexpected output from Claude: {err}"))?;
        match value.get("type").and_then(Value::as_str) {
            Some("stream_event") => self.feed_stream_event(&value),
            Some("assistant") => {
                if !self.in_message_deltas
                    && let Some(blocks) =
                        value.pointer("/message/content").and_then(Value::as_array)
                {
                    for block in blocks {
                        if block.get("type").and_then(Value::as_str) == Some("text")
                            && let Some(text) = block.get("text").and_then(Value::as_str)
                        {
                            self.text.push_str(text);
                        }
                    }
                }
                self.in_message_deltas = false;
            }
            Some("result") => {
                let failed = value
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || value
                        .get("subtype")
                        .and_then(Value::as_str)
                        .is_some_and(|subtype| subtype != "success");
                if failed {
                    let message = value
                        .get("result")
                        .and_then(Value::as_str)
                        .filter(|text| !text.trim().is_empty())
                        .or_else(|| value.get("error").and_then(Value::as_str))
                        .unwrap_or("Claude reported an error.");
                    self.error = Some(message.to_owned());
                } else if self.text.is_empty()
                    && let Some(result) = value.get("result").and_then(Value::as_str)
                {
                    self.text.push_str(result);
                }
            }
            Some("error") => {
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| value.get("error").and_then(Value::as_str))
                    .unwrap_or("Claude reported an error.");
                self.error = Some(message.to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn feed_stream_event(&mut self, value: &Value) {
        let Some(event) = value.get("event") else {
            return;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => self.in_message_deltas = false,
            Some("content_block_delta") => {
                let Some(delta) = event.get("delta") else {
                    return;
                };
                if delta.get("type").and_then(Value::as_str) != Some("text_delta") {
                    return;
                }
                if let Some(text) = delta.get("text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.text.push_str(text);
                    self.in_message_deltas = true;
                }
            }
            _ => {}
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn finish(self) -> ParserOutcome {
        if let Some(error) = self.error {
            ParserOutcome::Error(error)
        } else if self.text.trim().is_empty() {
            ParserOutcome::Empty
        } else {
            ParserOutcome::Done(self.text)
        }
    }
}

/// Incremental parser for `codex exec --json`. Agent messages are keyed by item id so
/// `item.updated` snapshots replace rather than duplicate text.
#[derive(Default)]
pub(super) struct CodexParser {
    items: Vec<(String, String)>,
    next_legacy: u64,
    error: Option<String>,
}

impl CodexParser {
    pub(super) fn feed_line(&mut self, line: &str) -> Result<(), String> {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            return Ok(());
        }
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|err| format!("Unexpected output from Codex: {err}"))?;
        match value.get("type").and_then(Value::as_str) {
            Some("item.started") | Some("item.updated") | Some("item.completed") => {
                let Some(item) = value.get("item") else {
                    return Ok(());
                };
                if item.get("type").and_then(Value::as_str) == Some("agent_message")
                    && let Some(text) = item.get("text").and_then(Value::as_str)
                {
                    let id = item.get("id").and_then(Value::as_str).map(str::to_owned);
                    self.set_item(id, text.to_owned());
                }
            }
            Some("agent_message") => {
                let text = value
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| value.get("text").and_then(Value::as_str));
                if let Some(text) = text {
                    let id = format!("legacy-{}", self.next_legacy);
                    self.next_legacy += 1;
                    self.items.push((id, text.to_owned()));
                }
            }
            Some("turn.failed") => {
                let message = value
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Codex reported an error.");
                self.error = Some(message.to_owned());
            }
            Some("error") => {
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Codex reported an error.");
                self.error = Some(message.to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn set_item(&mut self, id: Option<String>, text: String) {
        if let Some(id) = id {
            if let Some(entry) = self.items.iter_mut().find(|(key, _)| *key == id) {
                entry.1 = text;
                return;
            }
            self.items.push((id, text));
        } else {
            let id = format!("item-{}", self.next_legacy);
            self.next_legacy += 1;
            self.items.push((id, text));
        }
    }

    pub(super) fn text(&self) -> String {
        self.items
            .iter()
            .map(|(_, text)| text.as_str())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub(super) fn finish(self) -> ParserOutcome {
        if let Some(error) = self.error {
            ParserOutcome::Error(error)
        } else {
            let text = self.text();
            if text.trim().is_empty() {
                ParserOutcome::Empty
            } else {
                ParserOutcome::Done(text)
            }
        }
    }
}
