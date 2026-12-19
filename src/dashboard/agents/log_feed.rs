//! Incremental, bounded JSONL activity feed.
use crate::dashboard::types::{Harness, LogEntry, LogEntryKind};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

#[derive(Debug, Default)]
pub struct IncrementalLogFeed {
    pub path: Option<PathBuf>,
    pub offset: u64,
    pub last_len: u64,
    pub inode: Option<u64>,
    pub entries: VecDeque<LogEntry>,
    pending_reads: u32,
    pending_explore: bool,
    tools: HashMap<String, String>,
    discarding_partial: bool,
}

impl IncrementalLogFeed {
    /// Return new or updated entries; `entries` retains the full bounded history.
    pub fn poll_file(&mut self, path: &Path, harness: Harness) -> Vec<LogEntry> {
        let Ok(mut file) = File::open(path) else {
            return Vec::new();
        };
        let Ok(meta) = file.metadata() else {
            return Vec::new();
        };
        #[cfg(unix)]
        let inode = {
            use std::os::unix::fs::MetadataExt;
            Some(meta.ino())
        };
        #[cfg(not(unix))]
        let inode = None;
        if self.path.as_deref() != Some(path)
            || meta.len() < self.offset
            || inode != self.inode
            || meta.len() < self.last_len
        {
            self.offset = 0;
            self.entries.clear();
            self.pending_reads = 0;
            self.pending_explore = false;
            self.tools.clear();
            self.discarding_partial = false;
        }
        if self.offset == 0 && meta.len() > 256 * 1024 {
            self.offset = meta.len() - 256 * 1024;
            self.discarding_partial = true;
        }
        self.path = Some(path.to_owned());
        self.inode = inode;
        self.last_len = meta.len();
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        let Some(end) = bytes.iter().rposition(|b| *b == b'\n') else {
            return Vec::new();
        };
        self.offset += (end + 1) as u64;
        let mut changed: Vec<LogEntry> = Vec::new();
        for line in bytes[..=end].split(|b| *b == b'\n') {
            if self.discarding_partial {
                self.discarding_partial = false;
                continue;
            }
            let Ok(value) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let minute = minute(&value);
            let mut events = Vec::new();
            parse_events(harness, &value, &mut self.tools, &mut events);
            for (kind, text, explore) in events {
                let entry = if kind == LogEntryKind::ReadBurst {
                    self.pending_reads = self.pending_reads.saturating_add(1);
                    self.pending_explore |= explore;
                    let text = if self.pending_explore {
                        format!("▸ explored {} items", self.pending_reads)
                    } else {
                        format!("▸ read {} files", self.pending_reads)
                    };
                    if self
                        .entries
                        .back()
                        .is_some_and(|e| e.kind == LogEntryKind::ReadBurst)
                    {
                        self.entries.pop_back();
                    }
                    if changed
                        .last()
                        .is_some_and(|e| e.kind == LogEntryKind::ReadBurst)
                    {
                        changed.pop();
                    }
                    LogEntry {
                        minute: minute.clone(),
                        kind,
                        text,
                        repeat: 1,
                    }
                } else {
                    self.pending_reads = 0;
                    self.pending_explore = false;
                    LogEntry {
                        minute: minute.clone(),
                        kind,
                        text,
                        repeat: 1,
                    }
                };
                if entry.kind != LogEntryKind::Prompt
                    && self
                        .entries
                        .back()
                        .is_some_and(|e| e.kind == entry.kind && e.text == entry.text)
                {
                    let last = self.entries.back_mut().expect("checked entry");
                    last.repeat = last.repeat.saturating_add(1);
                    if changed
                        .last()
                        .is_some_and(|e| e.kind == last.kind && e.text == last.text)
                    {
                        changed.pop();
                    }
                    changed.push(last.clone());
                } else {
                    changed.push(entry.clone());
                    self.entries.push_back(entry);
                }
                while self.entries.len() > 300 {
                    self.entries.pop_front();
                }
            }
        }
        changed
    }
}

fn shorten(s: &str, limit: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= limit {
        s
    } else {
        format!(
            "{}…",
            s.chars().take(limit.saturating_sub(1)).collect::<String>()
        )
    }
}
fn short_path(s: &str) -> String {
    let parts: Vec<_> = s.split('/').filter(|s| !s.is_empty()).collect();
    let tail = parts.len().saturating_sub(3);
    format!(
        "{}{}",
        if tail > 0 { "…/" } else { "" },
        parts[tail..].join("/")
    )
}
fn text(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v.get(k)?.as_str().map(str::to_owned))
}
fn content(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_owned();
    }
    if let Some(a) = v.as_array() {
        return a
            .iter()
            .filter_map(|v| text(v, &["text"]))
            .collect::<Vec<_>>()
            .join(" ");
    }
    text(v, &["text", "message"]).unwrap_or_default()
}

type Events = Vec<(LogEntryKind, String, bool)>;

fn kind(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or_default()
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn prompt(value: &Value, excluded: &[&str], events: &mut Events) {
    let text = content(value);
    if !text.trim().is_empty() && !excluded.iter().any(|marker| text.contains(marker)) {
        events.push((LogEntryKind::Prompt, shorten(&text, 120), false));
    }
}
fn shell(name: &str) -> bool {
    matches!(
        name.rsplit(['/', '.'])
            .next()
            .unwrap_or(name)
            .to_ascii_lowercase()
            .as_str(),
        "bash" | "shell" | "run_command" | "exec_command" | "exec"
    )
}
fn tool_call(v: &Value, tools: &mut HashMap<String, String>, events: &mut Events) {
    let Some(name) = text(v, &["name", "tool_name"]) else {
        return;
    };
    if let Some(id) = text(v, &["id", "call_id"]) {
        if tools.len() >= 1024 {
            tools.clear();
        }
        tools.insert(id, name.clone());
    }
    let args = v
        .get("arguments")
        .or_else(|| v.get("input"))
        .or_else(|| v.get("args"))
        .unwrap_or(&Value::Null);
    let parsed = args
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let args = parsed.as_ref().unwrap_or(args);
    let path = text(
        args,
        &["path", "file_path", "file", "filename", "target_file"],
    )
    .unwrap_or_default();
    let name = name
        .rsplit(['/', '.'])
        .next()
        .unwrap_or(&name)
        .to_ascii_lowercase();
    if name == "apply_patch" && args.is_string() {
        for line in args.as_str().unwrap_or_default().lines() {
            for (prefix, kind) in [
                ("*** Update File: ", LogEntryKind::Edit),
                ("*** Add File: ", LogEntryKind::Create),
                ("*** Delete File: ", LogEntryKind::Delete),
            ] {
                if let Some(path) = line.strip_prefix(prefix) {
                    events.push((kind, short_path(path.trim()), false));
                    return;
                }
            }
        }
        return;
    }
    let (kind, label, explore) = match name.as_str() {
        "read" | "read_file" | "view_file" => (LogEntryKind::ReadBurst, String::new(), false),
        "grep" | "glob" | "find" | "ls" | "list_dir" | "search" => {
            (LogEntryKind::ReadBurst, String::new(), true)
        }
        "write" | "write_file" | "create" | "create_file" => {
            (LogEntryKind::Create, short_path(&path), false)
        }
        "edit" | "edit_file" | "patch" | "apply_patch" | "replace" => {
            (LogEntryKind::Edit, short_path(&path), false)
        }
        "delete" | "delete_file" | "rm" => (LogEntryKind::Delete, short_path(&path), false),
        _ if shell(&name) => {
            let command = text(args, &["command", "cmd", "command_line"])
                .or_else(|| args.as_str().map(str::to_owned))
                .unwrap_or_default();
            (LogEntryKind::Shell, shorten(&command, 90), false)
        }
        _ => (LogEntryKind::Info, shorten(&name, 90), false),
    };
    events.push((kind, label, explore));
}
fn tool_result(v: &Value, tools: &mut HashMap<String, String>, events: &mut Events) {
    let recorded = text(v, &["tool_use_id", "call_id", "id"]).and_then(|id| tools.remove(&id));
    let name = recorded.or_else(|| text(v, &["toolName", "tool_name"]));
    if !name.as_deref().is_some_and(shell) {
        return;
    }
    let output = v
        .get("content")
        .or_else(|| v.get("output"))
        .map(content)
        .unwrap_or_default();
    if let Some(kind) = test_kind(&output) {
        events.push((kind, shorten(&output, 90), false));
    }
}
fn pi_events(v: &Value, tools: &mut HashMap<String, String>, events: &mut Events) {
    if kind(v) != "message" {
        return;
    }
    let message = &v["message"];
    match message["role"].as_str().unwrap_or_default() {
        "user" => prompt(&message["content"], &[], events),
        "assistant" => {
            for item in items(&message["content"]) {
                if matches!(kind(item), "toolCall" | "tool_use") {
                    tool_call(item, tools, events);
                }
            }
        }
        "toolResult" => tool_result(message, tools, events),
        _ => {}
    }
}
fn claude_events(v: &Value, tools: &mut HashMap<String, String>, events: &mut Events) {
    let message = &v["message"];
    match kind(v) {
        "assistant" => {
            for item in items(&message["content"]) {
                if kind(item) == "tool_use" {
                    tool_call(item, tools, events);
                }
            }
        }
        "user" => {
            prompt(
                &message["content"],
                &[
                    "<local-command-caveat>",
                    "<command-name>",
                    "<local-command-stdout>",
                    "<system-reminder>",
                ],
                events,
            );
            for item in items(&message["content"]) {
                if kind(item) == "tool_result" {
                    tool_result(item, tools, events);
                }
            }
        }
        _ => {}
    }
}
fn codex_events(v: &Value, tools: &mut HashMap<String, String>, events: &mut Events) {
    if !matches!(kind(v), "response_item" | "event_msg") {
        return;
    }
    let p = &v["payload"];
    match kind(p) {
        "custom_tool_call" | "function_call" => tool_call(p, tools, events),
        "custom_tool_call_output" | "function_call_output" => tool_result(p, tools, events),
        "user_message" => prompt(&p["message"], &["<environment_context>"], events),
        "message" if p["role"] == "user" => {
            prompt(&p["content"], &["<environment_context>"], events)
        }
        _ => {}
    }
}
fn antigravity_events(v: &Value, tools: &mut HashMap<String, String>, events: &mut Events) {
    let message = v.get("message").filter(|v| v.is_object()).unwrap_or(v);
    let role = message["role"].as_str().unwrap_or_default();
    match kind(message) {
        "tool_call" | "tool_use" => {
            tool_call(message, tools, events);
            return;
        }
        "tool_result" | "toolResult" => {
            tool_result(message, tools, events);
            return;
        }
        _ => {}
    }
    if role == "user" || kind(message) == "user" {
        prompt(
            message
                .get("content")
                .or_else(|| message.get("parts"))
                .unwrap_or(&Value::Null),
            &[],
            events,
        );
    } else if matches!(role, "assistant" | "model") || kind(message) == "assistant" {
        for item in items(
            message
                .get("content")
                .or_else(|| message.get("parts"))
                .unwrap_or(&Value::Null),
        ) {
            if matches!(kind(item), "tool_call" | "tool_use" | "toolCall") {
                tool_call(item, tools, events);
            } else if let Some(call) = item.get("functionCall") {
                tool_call(call, tools, events);
            }
        }
    } else if matches!(role, "tool" | "toolResult") {
        tool_result(message, tools, events);
    }
}
fn parse_events(
    harness: Harness,
    v: &Value,
    tools: &mut HashMap<String, String>,
    events: &mut Events,
) {
    match harness {
        Harness::Pi => pi_events(v, tools, events),
        Harness::Claude => claude_events(v, tools, events),
        Harness::Codex => codex_events(v, tools, events),
        Harness::Antigravity => antigravity_events(v, tools, events),
    }
}
fn test_kind(s: &str) -> Option<LogEntryKind> {
    let lower = s.to_ascii_lowercase();
    let words: Vec<_> = lower.split_whitespace().collect();
    let positive_count = |label: &str| {
        words.windows(2).any(|pair| {
            pair[1].trim_matches(|c: char| !c.is_alphabetic()) == label
                && pair[0].parse::<u64>().is_ok_and(|n| n > 0)
        })
    };
    if lower.contains("test result: failed")
        || lower.contains("fail\t")
        || lower.contains("failed (")
        || positive_count("failed")
    {
        Some(LogEntryKind::TestFail)
    } else if lower.contains("test result: ok.") || positive_count("passed") {
        Some(LogEntryKind::TestPass)
    } else {
        None
    }
}
fn minute(v: &Value) -> String {
    let Some(t) = v
        .get("timestamp")
        .or_else(|| v.get("time"))
        .or_else(|| v.get("ts"))
    else {
        return "--:--".into();
    };
    if let Some(s) = t.as_str() {
        if let Some(time) = s
            .split('T')
            .nth(1)
            .and_then(|t| t.get(..5))
            .filter(|t| t.as_bytes().get(2) == Some(&b':'))
        {
            return time.to_owned();
        }
        if let Ok(n) = s.parse::<f64>() {
            return epoch_minute(n);
        }
    }
    t.as_f64().map_or_else(|| "--:--".into(), epoch_minute)
}
fn epoch_minute(n: f64) -> String {
    let seconds = if n >= 100_000_000_000.0 {
        n / 1000.0
    } else {
        n
    };
    let seconds = seconds as u64;
    format!("{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::agents::adapters::tests::Fixture;
    use serde_json::json;
    use std::io::Write;
    fn line(v: Value) -> String {
        format!("{v}\n")
    }
    fn tool(name: &str) -> String {
        line(
            json!({"timestamp":"2026-01-01T12:34:00Z","type":"message","message":{"role":"assistant","content":[{"type":"toolCall","name":name,"arguments":{"path":"/a/b/c/d.rs"}}]}}),
        )
    }
    fn user(s: &str) -> String {
        line(json!({"type":"message","message":{"role":"user","content":s}}))
    }
    #[test]
    fn incremental_partial_and_resets() {
        let f = Fixture::new();
        let p = f.file("log", &tool("write"));
        let mut feed = IncrementalLogFeed::default();
        assert_eq!(feed.poll_file(&p, Harness::Pi).len(), 1);
        assert!(feed.poll_file(&p, Harness::Pi).is_empty());
        let mut file = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        let next = tool("edit");
        file.write_all(next.trim_end().as_bytes()).unwrap();
        assert!(feed.poll_file(&p, Harness::Pi).is_empty());
        file.write_all(b"\n").unwrap();
        assert_eq!(feed.poll_file(&p, Harness::Pi)[0].kind, LogEntryKind::Edit);
        std::fs::write(&p, user("hi")).unwrap();
        feed.poll_file(&p, Harness::Pi);
        assert_eq!(feed.entries.len(), 1);
        std::fs::rename(f.file("new", &tool("delete")), &p).unwrap();
        feed.poll_file(&p, Harness::Pi);
        assert_eq!(feed.entries.len(), 1);
        assert_eq!(feed.entries[0].kind, LogEntryKind::Delete);
    }
    #[test]
    fn bursts_duplicates_and_prompts() {
        let f = Fixture::new();
        let p = f.file(
            "log",
            &(tool("read")
                + &tool("grep")
                + &tool("glob")
                + &tool("edit")
                + &tool("edit")
                + &user("hi")
                + &user("hi")),
        );
        let mut feed = IncrementalLogFeed::default();
        feed.poll_file(&p, Harness::Pi);
        assert_eq!(feed.entries.len(), 4);
        assert_eq!(feed.entries[0].text, "▸ explored 3 items");
        assert_eq!(feed.entries[0].minute, "12:34");
        assert_eq!(feed.entries[1].repeat, 2);
        assert_eq!(feed.entries[1].text, "…/b/c/d.rs");
        assert_eq!(feed.entries[2].repeat, 1);
        assert_eq!(feed.entries[3].repeat, 1);
        let p = f.file("reads", &tool("read"));
        feed.poll_file(&p, Harness::Pi);
        let mut file = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        file.write_all(tool("read").as_bytes()).unwrap();
        assert_eq!(feed.poll_file(&p, Harness::Pi)[0].text, "▸ read 2 files");
    }
    #[test]
    fn shell_results_only_and_zero_failed() {
        assert_eq!(
            test_kind("test result: ok. 12 passed; 0 failed; 0 ignored"),
            Some(LogEntryKind::TestPass)
        );
        for s in [
            "test result: FAILED",
            "FAIL\tpackage",
            "FAILED (failures=1)",
            "2 failed; 12 passed",
        ] {
            assert_eq!(test_kind(s), Some(LogEntryKind::TestFail));
        }
        let f = Fixture::new();
        let p = f.file("log", &(tool("read")
            + &line(json!({"type":"message","message":{"role":"toolResult","toolName":"read","content":[{"type":"text","text":"test result: FAILED"}]}}))
            + &line(json!({"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","name":"bash","arguments":{"command":"cargo test"}}]}}))
            + &line(json!({"type":"message","message":{"role":"toolResult","toolName":"bash","content":[{"type":"text","text":"test result: ok. 12 passed; 0 failed; 0 ignored"}]}}))));
        let mut feed = IncrementalLogFeed::default();
        let entries = feed.poll_file(&p, Harness::Pi);
        assert_eq!(
            entries.iter().map(|e| e.kind).collect::<Vec<_>>(),
            vec![
                LogEntryKind::ReadBurst,
                LogEntryKind::Shell,
                LogEntryKind::TestPass
            ]
        );
        assert_eq!(entries[0].text, "▸ read 1 files");
    }
    #[test]
    fn claude_metadata_and_meta_prompts_are_ignored() {
        let f = Fixture::new();
        let data = [
            json!({"type":"user","message":{"content":"<local-command-caveat>ignore"},"serverClassifierContext":{"remotes":[{"name":"origin"}]}}),
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"read","name":"read","input":{}},{"type":"tool_use","id":"shell","name":"bash","input":{"command":"cargo test"}}]}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"read","content":"test result: FAILED"},{"type":"tool_result","tool_use_id":"shell","content":"test result: ok. 12 passed; 0 failed;"}]}}),
        ].into_iter().map(line).collect::<String>();
        let p = f.file("log", &data);
        let entries = IncrementalLogFeed::default().poll_file(&p, Harness::Claude);
        assert_eq!(
            entries.iter().map(|e| e.kind).collect::<Vec<_>>(),
            vec![
                LogEntryKind::ReadBurst,
                LogEntryKind::Shell,
                LogEntryKind::TestPass
            ]
        );
    }
    #[test]
    fn codex_custom_tools() {
        let f = Fixture::new();
        let data = [
            json!({"type":"event_msg","payload":{"type":"user_message","message":"<environment_context>cwd</environment_context>"}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"fix tests"}}),
            json!({"type":"response_item","payload":{"type":"custom_tool_call","call_id":"a","name":"exec","input":"cargo test"}}),
            json!({"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: /a/b/c/d.rs\n@@\n*** End Patch"}}),
            json!({"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"a","output":"test result: ok. 12 passed; 0 failed;"}}),
            json!({"type":"response_item","payload":{"type":"function_call","call_id":"b","name":"exec_command","arguments":"{\"cmd\":\"cargo test\"}"}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"b","output":"2 failed"}}),
        ].into_iter().map(line).collect::<String>();
        let p = f.file("log", &data);
        let entries = IncrementalLogFeed::default().poll_file(&p, Harness::Codex);
        assert_eq!(
            entries.iter().map(|e| e.kind).collect::<Vec<_>>(),
            vec![
                LogEntryKind::Prompt,
                LogEntryKind::Shell,
                LogEntryKind::Edit,
                LogEntryKind::TestPass,
                LogEntryKind::Shell,
                LogEntryKind::TestFail
            ]
        );
        assert_eq!(entries[1].text, "cargo test");
        assert_eq!(entries[2].text, "…/b/c/d.rs");
    }
    #[test]
    fn antigravity_structured_items() {
        let f = Fixture::new();
        let p = f.file("log", &(line(json!({"role":"user","parts":[{"text":"hello"}],"metadata":{"name":"noise"}}))
            + &line(json!({"role":"model","parts":[{"functionCall":{"name":"write_file","args":{"path":"/a/b/c/d.rs"}}}]}))));
        let entries = IncrementalLogFeed::default().poll_file(&p, Harness::Antigravity);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].kind, LogEntryKind::Create);
    }
    #[test]
    fn fifo_tail_and_shortening() {
        let f = Fixture::new();
        let p = f.file(
            "log",
            &(0..310).map(|i| user(&i.to_string())).collect::<String>(),
        );
        let mut feed = IncrementalLogFeed::default();
        feed.poll_file(&p, Harness::Pi);
        assert_eq!(feed.entries.len(), 300);
        assert_eq!(feed.entries[0].text, "10");
        let data = user("old") + &"x".repeat(1024 * 1024) + "\n" + &user("new");
        let p = f.file("large", &data);
        let entries = feed.poll_file(&p, Harness::Pi);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "new");
        assert_eq!(feed.offset, data.len() as u64);
        assert_eq!(shorten(&"a".repeat(200), 90).chars().count(), 90);
        assert_eq!(
            epoch_minute(1_700_000_000_000.0),
            epoch_minute(1_700_000_000.0)
        );
    }
}
