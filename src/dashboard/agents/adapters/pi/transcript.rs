//! Index only branch links, telemetry and token counts, not transcript contents.
use super::super::{
    Telemetry, context_window, effort, known_context_window, model, percentage, string,
};
use crate::dashboard::types::ThinkingLevel;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Clone, Default)]
pub(super) struct Transcript {
    offset: u64,
    entries: Vec<Entry>,
    ids: HashMap<String, usize>,
    header: Option<usize>,
}

#[derive(Debug, Clone, Default)]
struct Entry {
    parent: Option<usize>,
    model: Option<String>,
    provider: Option<String>,
    window: Option<u64>,
    thinking: Option<ThinkingLevel>,
    usage: Option<u64>,
    tokens: u64,
    system: Option<u64>,
    event: Event,
}

#[derive(Debug, Clone, Default)]
enum Event {
    #[default]
    Normal,
    Compact(Option<usize>),
    Edit(usize, Option<u64>),
}

impl Transcript {
    pub(super) fn update(&mut self, path: &Path, len: u64, append: bool) -> io::Result<()> {
        let mut file = File::open(path)?;
        if !append {
            *self = Self::default();
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::new(file.take(len - self.offset));
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line)? > 0 {
            match serde_json::from_slice::<Value>(&line) {
                Ok(v) => self.push(&v),
                // Retry a partially written final record on the next append.
                Err(_) if !line.ends_with(b"\n") => break,
                Err(_) => (),
            }
            self.offset += line.len() as u64;
            line.clear();
        }
        Ok(())
    }

    fn push(&mut self, v: &Value) {
        let Some(kind) = v["type"].as_str() else {
            return;
        };
        let lookup = |key: &str| self.ids.get(v[key].as_str()?).copied();
        // Older transcripts without parent links are linear. Explicit null starts a branch.
        let parent = if v.get("parentId").is_some() {
            lookup("parentId").or(self.header)
        } else {
            self.entries.len().checked_sub(1)
        };
        let mut entry = Entry {
            parent,
            ..Entry::default()
        };
        let msg = &v["message"];
        let assistant = msg["role"] == "assistant";
        if assistant
            || matches!(
                kind,
                "session" | "model_change" | "thinking_level_change" | "thinking_change"
            )
        {
            let data = if assistant { msg } else { v };
            entry.model = model(data);
            entry.provider = string(data, &["provider"]);
            entry.thinking = effort(data);
            entry.window = context_window(&data["usage"])
                .or_else(|| context_window(data))
                .filter(|n| *n > 0);
        }
        match kind {
            "session" => self.header = Some(self.entries.len()),
            "compaction" => {
                entry.event = Event::Compact(lookup("firstKeptEntryId"));
                entry.tokens = len(&v["summary"]).div_ceil(4);
                entry.system = v.get("systemMessage").map(system_tokens);
            }
            "context_edit" => {
                if let Some(target) = lookup("targetId") {
                    entry.event =
                        Event::Edit(target, v["replacement"].get("content").map(content_tokens));
                }
            }
            "custom_message" => entry.tokens = content_tokens(&v["content"]),
            "branch_summary" => entry.tokens = len(&v["summary"]).div_ceil(4),
            "message" | "assistant" => match msg["role"].as_str() {
                Some("assistant") => {
                    entry.usage = assistant_tokens(msg);
                    entry.tokens = content_tokens(&msg["content"]);
                }
                Some("system") => entry.system = Some(system_tokens(msg)),
                Some("user" | "toolResult" | "custom") => {
                    entry.tokens = content_tokens(&msg["content"])
                }
                Some("bashExecution") if msg["excludeFromContext"] != true => {
                    entry.tokens = (len(&msg["command"]) + len(&msg["output"])).div_ceil(4);
                }
                _ => (),
            },
            _ => (),
        }
        if let Some(id) = v["id"].as_str() {
            self.ids.insert(id.into(), self.entries.len());
        }
        self.entries.push(entry);
    }

    pub(super) fn telemetry(
        &self,
        path: &Path,
        limit: impl Fn(&str, &str) -> Option<u64>,
    ) -> Telemetry {
        let mut branch = Vec::new();
        let mut next = self.entries.len().checked_sub(1);
        while let Some(i) = next {
            branch.push(i);
            next = self.entries[i].parent;
        }
        branch.reverse();
        let mut t = Telemetry {
            transcript_path: Some(path.into()),
            ..Telemetry::default()
        };
        let mut provider = None;
        let mut window = None;
        let mut compact = None;
        for &i in &branch {
            let e = &self.entries[i];
            if let Some(id) = &e.model {
                let changed = t.model.as_ref().is_some_and(|old| old != id);
                if changed || (e.provider.is_some() && provider.is_some() && e.provider != provider)
                {
                    window = None;
                }
                if changed || e.provider.is_some() {
                    provider = e.provider.clone();
                }
                t.model = Some(id.clone());
            }
            window = e.window.or(window);
            t.thinking = e.thinking.or(t.thinking);
            if let Event::Compact(first) = e.event {
                compact = Some((i, first));
            }
        }
        let window = window
            .or_else(|| limit(provider.as_deref()?, t.model.as_deref()?))
            .or_else(|| known_context_window(t.model.as_deref()?));
        if let Some(window) = window {
            t.context_percent = self
                .used(&branch, compact)
                .and_then(|n| percentage(n, window));
        }
        t
    }

    fn used(&self, branch: &[usize], compact: Option<(usize, Option<usize>)>) -> Option<u64> {
        let (last, first) = compact.map_or((None, 0), |(i, kept)| (Some(i), kept.unwrap_or(i)));
        let active = || branch.iter().copied().filter(|&i| i >= first);
        let mut edits = HashMap::new();
        let mut checkpoint = None;
        let mut system = 0;
        let mut estimated = 0u64;
        let mut post_compact_usage = false;
        for i in active() {
            if let Event::Edit(target, replacement) = self.entries[i].event {
                edits.insert(target, replacement);
            }
        }
        for i in active() {
            let e = &self.entries[i];
            if matches!(e.event, Event::Compact(_)) && Some(i) != last {
                continue;
            }
            if let Some(n) = e.system
                && Some(i) >= last
            {
                system = n;
            }
            if matches!(e.event, Event::Edit(..) | Event::Compact(_)) {
                checkpoint = None;
            }
            let tokens = match edits.get(&i) {
                Some(None) => continue,
                Some(Some(n)) => *n,
                None => e.tokens,
            };
            estimated = estimated.saturating_add(tokens);
            if let Some(n) = e.usage {
                checkpoint = Some(n);
                post_compact_usage |= Some(i) > last;
            } else if let Some(n) = &mut checkpoint {
                *n = n
                    .saturating_add(tokens)
                    .saturating_add(e.system.unwrap_or(0));
            }
        }
        if last.is_some() && !post_compact_usage {
            return None;
        }
        checkpoint.or_else(|| estimated.checked_add(system).filter(|n| *n > 0))
    }
}

fn assistant_tokens(message: &Value) -> Option<u64> {
    if matches!(message["stopReason"].as_str(), Some("error" | "aborted")) {
        return None;
    }
    let usage = &message["usage"];
    usage["totalTokens"]
        .as_u64()
        .filter(|n| *n > 0)
        .or_else(|| {
            let sum = ["input", "output", "cacheRead", "cacheWrite"]
                .iter()
                .filter_map(|k| usage[*k].as_u64())
                .fold(0u64, u64::saturating_add);
            (sum > 0).then_some(sum)
        })
}

// Pi estimates four JavaScript UTF-16 code units per token, rounded per message.
fn len(v: &Value) -> u64 {
    v.as_str().unwrap_or_default().encode_utf16().count() as u64
}
fn content_chars(content: &Value) -> u64 {
    let Some(blocks) = content.as_array() else {
        return len(content);
    };
    blocks
        .iter()
        .map(|b| match b["type"].as_str() {
            Some("text") => len(&b["text"]),
            Some("image") => 4800,
            Some("thinking") => len(&b["thinking"]),
            Some("toolCall") => {
                len(&b["name"]) + b["arguments"].to_string().encode_utf16().count() as u64
            }
            _ => 0,
        })
        .sum()
}
fn content_tokens(content: &Value) -> u64 {
    content_chars(content).div_ceil(4)
}
fn system_tokens(msg: &Value) -> u64 {
    let mut chars = content_chars(&msg["content"]);
    if let Some(sections) = msg["sections"].as_object() {
        chars += sections.values().map(len).sum::<u64>();
    }
    if let Some(tools) = msg.get("toolsAdded") {
        chars += tools.to_string().encode_utf16().count() as u64;
    }
    chars.div_ceil(4)
}
