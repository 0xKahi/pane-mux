//! Disk cache shared by dashboard processes.
use super::{Provider, ProviderSnapshot, UsageErrorKind, UsageWindow};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub const AUTO_TTL_SECS: i64 = 60;
pub const MANUAL_COOLDOWN_SECS: i64 = 15;
pub const STALE_LOCK_SECS: u64 = 45;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CachedProviderState {
    pub retry_until: Option<i64>,
    pub throttle_count: u32,
    pub attempt_at: Option<i64>,
    pub last_success_at: Option<i64>,
    pub last_success_windows: Vec<UsageWindow>,
    pub last_error: Option<UsageErrorKind>,
    pub last_error_detail: Option<String>,
}

impl CachedProviderState {
    fn snapshot(&self, provider: Provider) -> ProviderSnapshot {
        ProviderSnapshot {
            provider,
            windows: self.last_success_windows.clone(),
            error: self.last_error,
            error_detail: self.last_error_detail.clone(),
            updated_at: self.last_success_at,
            attempt_at: self.attempt_at,
            stale: self.last_error.is_some() && !self.last_success_windows.is_empty(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct UsageCache {
    dir: PathBuf,
}

struct LockGuard(PathBuf);
impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Default for UsageCache {
    fn default() -> Self {
        Self::with_dir(Self::default_dir())
    }
}

impl UsageCache {
    pub fn with_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn default_dir() -> PathBuf {
        std::env::var_os("XDG_CACHE_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
            })
            .join("pane-mux/usage-cache")
    }

    fn path(&self, provider: Provider, suffix: &str) -> PathBuf {
        self.profile_path(provider, &provider.profile(), suffix)
    }

    fn profile_path(&self, provider: Provider, profile: &std::path::Path, suffix: &str) -> PathBuf {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        std::path::absolute(profile)
            .unwrap_or_else(|_| profile.to_owned())
            .hash(&mut hash);
        self.dir.join(format!(
            "{}-{:016x}.{suffix}",
            provider.as_str(),
            hash.finish()
        ))
    }

    fn acquire(&self, provider: Provider) -> io::Result<LockGuard> {
        fs::create_dir_all(&self.dir)?;
        let path = self.path(provider, "lock");
        for attempt in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(LockGuard(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt == 0 => {
                    let stale = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| SystemTime::now().duration_since(t).ok())
                        .is_some_and(|age| age > Duration::from_secs(STALE_LOCK_SECS));
                    if !stale {
                        return Err(error);
                    }
                    match fs::remove_file(&path) {
                        Ok(()) => (),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                        Err(e) => return Err(e),
                    }
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("two lock attempts always return")
    }

    pub fn read(&self, provider: Provider) -> CachedProviderState {
        fs::read(self.path(provider, "json"))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    fn write(&self, provider: Provider, state: &CachedProviderState) -> io::Result<()> {
        let temp = self.path(provider, &format!("json.{}.tmp", std::process::id()));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&temp)?;
            let json = serde_json::to_vec(state)?;
            file.write_all(&json)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, self.path(provider, "json"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    fn should_fetch(
        &self,
        provider: Provider,
        state: &CachedProviderState,
        now: i64,
        manual: bool,
    ) -> bool {
        let floor = match (provider, manual) {
            (Provider::Claude, false) => 300,
            (Provider::Claude, true) => 60,
            (_, false) => AUTO_TTL_SECS,
            (_, true) => MANUAL_COOLDOWN_SECS,
        };
        state.retry_until.is_none_or(|end| now >= end)
            && state
                .attempt_at
                .is_none_or(|attempt| now.saturating_sub(attempt) >= floor)
    }

    pub fn refresh_provider(
        &self,
        provider: Provider,
        now: i64,
        manual: bool,
        fetcher: impl FnOnce() -> Result<Vec<UsageWindow>, (UsageErrorKind, String)>,
    ) -> ProviderSnapshot {
        let _lock = match self.acquire(provider) {
            Ok(lock) => lock,
            Err(_) => return self.read(provider).snapshot(provider),
        };
        let mut state = self.read(provider);
        if !self.should_fetch(provider, &state, now, manual) {
            return state.snapshot(provider);
        }
        state.attempt_at = Some(now);
        // Never issue a request unless other processes can see the attempt.
        if let Err(error) = self.write(provider, &state) {
            state.last_error = Some(UsageErrorKind::Unavailable);
            state.last_error_detail = Some(format!("Could not persist usage attempt: {error}"));
            return state.snapshot(provider);
        }
        let result = fetcher();
        if let Err((UsageErrorKind::RateLimited(until), _)) = &result {
            let delay = (60_i64 << state.throttle_count.min(4)).min(600);
            state.retry_until = Some(until.unwrap_or_else(|| now.saturating_add(delay)));
            state.throttle_count = state.throttle_count.saturating_add(1);
        } else {
            state.retry_until = None;
            state.throttle_count = 0;
        }
        match result {
            Ok(windows) => {
                state.last_success_at = Some(now);
                state.last_success_windows = windows;
                state.last_error = None;
                state.last_error_detail = None;
            }
            Err((kind, detail)) => {
                state.last_error = Some(kind);
                state.last_error_detail = Some(detail);
                if matches!(kind, UsageErrorKind::NoAuth | UsageErrorKind::Expired) {
                    state.last_success_windows.clear();
                    state.last_success_at = None;
                }
            }
        }
        if self.write(provider, &state).is_err() {
            state.last_error = Some(UsageErrorKind::Unavailable);
            state.last_error_detail = Some("Could not persist usage result".into());
        }
        state.snapshot(provider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn cache() -> UsageCache {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        UsageCache::with_dir(std::env::temp_dir().join(format!(
            "pmux-usage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }

    #[test]
    fn ttl_and_manual_floor() {
        let cache = cache();
        let state = CachedProviderState {
            attempt_at: Some(100),
            ..Default::default()
        };
        for (provider, auto, manual) in [
            (Provider::Claude, 300, 60),
            (Provider::Codex, 60, 15),
            (Provider::Agy, 60, 15),
        ] {
            for (is_manual, delay) in [(false, auto), (true, manual)] {
                assert!(!cache.should_fetch(provider, &state, 99 + delay, is_manual));
                assert!(cache.should_fetch(provider, &state, 100 + delay, is_manual));
            }
            assert_ne!(
                cache.profile_path(provider, "a".as_ref(), "json"),
                cache.profile_path(provider, "b".as_ref(), "json")
            );
            assert_ne!(
                cache.path(provider, "json"),
                cache.dir.join(format!("{}.json", provider.as_str()))
            );
        }
    }

    #[test]
    fn backoff_survives_reopen_and_success_resets_it() {
        let cache = cache();
        let p = Provider::Claude;
        let throttle = |until| Err((UsageErrorKind::RateLimited(until), "limited".into()));
        cache.refresh_provider(p, 100, false, || throttle(Some(600)));
        let reopened = UsageCache::with_dir(cache.dir.clone());
        for manual in [false, true] {
            reopened.refresh_provider(p, 599, manual, || panic!("still throttled"));
        }
        reopened.refresh_provider(p, 600, true, || throttle(None));
        assert_eq!(cache.read(p).retry_until, Some(720));
        cache.refresh_provider(p, 719, true, || panic!("exponential cooldown"));
        cache.refresh_provider(p, 720, true, || Ok(vec![]));
        assert_eq!(cache.read(p).retry_until, None);
        assert_eq!(cache.read(p).throttle_count, 0);
        fs::remove_dir_all(cache.dir).unwrap();
    }

    #[test]
    fn fresh_lock_skips_fetch_and_stale_lock_recovers() {
        let cache = cache();
        fs::create_dir_all(&cache.dir).unwrap();
        let lock = cache.path(Provider::Agy, "lock");
        let file = fs::File::create(&lock).unwrap();
        cache.refresh_provider(Provider::Agy, 100, false, || panic!("fresh lock"));
        file.set_modified(SystemTime::now() - Duration::from_secs(STALE_LOCK_SECS + 1))
            .unwrap();
        let snapshot = cache.refresh_provider(Provider::Agy, 100, false, || Ok(vec![]));
        assert_eq!(snapshot.updated_at, Some(100));
        assert!(!lock.exists());
        fs::remove_dir_all(cache.dir).unwrap();
    }

    #[test]
    fn round_trip_and_transient_retention() {
        let cache = cache();
        let windows = vec![UsageWindow {
            label: "5hr".into(),
            percent: 42.125,
            resets_at: Some(1000),
        }];
        cache.refresh_provider(Provider::Claude, 100, false, || Ok(windows.clone()));
        assert_eq!(cache.read(Provider::Claude).last_success_windows, windows);
        for (i, kind) in [
            UsageErrorKind::Network,
            UsageErrorKind::HttpError,
            UsageErrorKind::Unavailable,
        ]
        .into_iter()
        .enumerate()
        {
            let snapshot =
                cache.refresh_provider(Provider::Claude, 400 + i as i64 * 300, false, || {
                    Err((kind, "failed".into()))
                });
            assert!(snapshot.stale);
            assert_eq!(snapshot.windows, windows);
            assert_eq!(snapshot.updated_at, Some(100));
        }
        let snapshot = cache.refresh_provider(Provider::Claude, 1300, false, || {
            Err((UsageErrorKind::Expired, "expired".into()))
        });
        assert!(snapshot.windows.is_empty());
        assert!(!snapshot.stale);
        assert!(
            fs::read_dir(&cache.dir).unwrap().all(|entry| entry
                .unwrap()
                .path()
                .extension()
                .unwrap()
                == "json")
        );
        fs::remove_dir_all(cache.dir).unwrap();
    }
}
