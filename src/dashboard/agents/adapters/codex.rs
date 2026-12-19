use super::{Telemetry, TelemetryCache, cached_parse, files, known_context_window, newest, parse};
use crate::dashboard::types::Harness;
use crate::dashboard::types::ThinkingLevel;
use rusqlite::{Connection, OpenFlags};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub fn parse_codex_rollout(path: &Path) -> Telemetry {
    parse(path, Harness::Codex, None)
}

pub fn read_codex_sqlite(db_path: &Path, cwd: Option<&str>) -> Telemetry {
    read_cached(db_path, cwd, &mut None)
}
fn read_cached(db_path: &Path, cwd: Option<&str>, cache: &mut Option<TelemetryCache>) -> Telemetry {
    let Some(cwd) = cwd else {
        return Telemetry::default();
    };
    fn read(
        db_path: &Path,
        cwd: &str,
        cache: &mut Option<TelemetryCache>,
    ) -> rusqlite::Result<Telemetry> {
        let conn = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(Duration::from_millis(100))?;
        // Older state databases do not have every telemetry column.
        let mut schema = conn.prepare("PRAGMA table_info(threads)")?;
        let columns = schema
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let column = |name: &str| {
            if columns.iter().any(|c| c == name) {
                name.to_owned()
            } else {
                "NULL".to_owned()
            }
        };
        let order = if columns.iter().any(|c| c == "updated_at") {
            "updated_at DESC"
        } else {
            "rowid DESC"
        };
        let filter = " WHERE cwd = ?1";
        let sql = format!(
            "SELECT rollout_path, {}, {} FROM threads{filter} ORDER BY {order} LIMIT 1",
            column("model"),
            column("reasoning_effort")
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([cwd])?;
        let Some(row) = rows.next()? else {
            return Ok(Telemetry::default());
        };
        let path: String = row.get(0)?;
        let model: Option<String> = row.get(1)?;
        let effort: Option<String> = row.get(2)?;
        let path = PathBuf::from(path);
        let path = if path.is_absolute() {
            path
        } else {
            db_path.parent().unwrap_or(Path::new(".")).join(path)
        };
        let mut t = cached_parse(
            &path,
            Harness::Codex,
            model.as_deref().and_then(known_context_window),
            cache,
        );
        t.model = t.model.or(model);
        t.thinking = t
            .thinking
            .or_else(|| effort.as_deref().and_then(ThinkingLevel::parse));
        Ok(t)
    }
    read(db_path, cwd, cache).unwrap_or_default()
}

pub fn resolve(home: &Path, cwd: Option<&str>) -> Telemetry {
    resolve_cached(home, cwd, &mut None)
}
pub(super) fn resolve_cached(
    home: &Path,
    cwd: Option<&str>,
    cache: &mut Option<TelemetryCache>,
) -> Telemetry {
    newest(files(&home.join(".codex")).into_iter().filter(|p| {
        p.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("state_") && s.ends_with(".sqlite"))
    }))
    .map_or_else(Telemetry::default, |p| read_cached(&p, cwd, cache))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::agents::adapters::tests::Fixture;
    #[test]
    fn real_sqlite_and_rollout() {
        let f = Fixture::new();
        let p = f.file("rollout.jsonl", "{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":{\"last_token_usage\":{\"input_tokens\":100000},\"model_context_window\":400000}}}\n");
        let db = f.0.join("state.sqlite");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE threads (rollout_path TEXT, model TEXT, reasoning_effort TEXT, cwd TEXT, updated_at INTEGER);").unwrap();
        conn.execute(
            "INSERT INTO threads VALUES (?1, 'gpt-5', 'high', '/work', 1)",
            [p.to_str().unwrap()],
        )
        .unwrap();
        let t = read_codex_sqlite(&db, Some("/work"));
        assert_eq!(t.context_percent, Some(25));
        assert_eq!(t.model.as_deref(), Some("gpt-5"));
        assert_eq!(t.thinking, Some(ThinkingLevel::High));
        assert!(read_codex_sqlite(&db, Some("/other")).model.is_none());
        assert!(read_codex_sqlite(&db, None).transcript_path.is_none());
        assert!(
            read_codex_sqlite(&f.0.join("missing"), None)
                .model
                .is_none()
        );
        assert!(
            read_codex_sqlite(&f.file("bad", "bad"), None)
                .model
                .is_none()
        );
        assert!(
            parse_codex_rollout(&f.file("bad-rollout", "bad"))
                .model
                .is_none()
        );
        assert!(parse_codex_rollout(&f.0.join("missing")).model.is_none());
        conn.execute_batch("DROP TABLE threads").unwrap();
        assert!(read_codex_sqlite(&db, None).model.is_none());
    }
}
