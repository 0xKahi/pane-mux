use super::*;
use std::{sync::mpsc, thread, time::Duration};

#[test]
fn corrupt_history_is_ignored_for_ranking_but_preserved_on_record() {
    let temp = crate::rex::tests::TempPath::new();
    let path = temp.0.clone();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"not json").unwrap();
    let mut cache = Cache::default();
    let mut tree = Tree::default();
    cache.rank(&mut tree, Some(&path), Some("server"));
    assert_eq!(cache.reads, 1);
    let error = record(&path, "server", None, "target").unwrap_err();
    assert!(error.to_string().contains("invalid Rex recency history"));
    assert_eq!(fs::read(&path).unwrap(), b"not json");
}

#[test]
fn record_waits_for_lock_then_reads_latest_history() {
    let temp = crate::rex::tests::TempPath::new();
    let path = temp.0.clone();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let guard = lock(&path).unwrap();
    let (started_tx, started_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let other = path.clone();
    let worker = thread::spawn(move || {
        started_tx.send(()).unwrap();
        done_tx
            .send(record(&other, "server", Some("left"), "target").unwrap())
            .unwrap();
    });
    started_rx.recv().unwrap();
    assert!(done_rx.recv_timeout(Duration::from_millis(100)).is_err());
    // Simulate a writer finishing its atomic replacement while holding the lock.
    fs::write(&path, br#"{"other":["keep"],"server":["previous"]}"#).unwrap();
    drop(guard);
    let history = done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.join().unwrap();
    assert_eq!(history["other"], ["keep"]);
    assert_eq!(history["server"], ["target", "left", "previous"]);
    assert_eq!(load(&path).unwrap(), history);
}

#[test]
fn concurrent_records_preserve_every_update() {
    let temp = crate::rex::tests::TempPath::new();
    let path = temp.0.clone();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    thread::scope(|scope| {
        for i in 0..10 {
            let path = &path;
            scope.spawn(move || {
                record(path, "server", None, &i.to_string()).unwrap();
            });
        }
    });
    let history = load(&path).unwrap();
    assert_eq!(history["server"].len(), 10);
    for i in 0..10 {
        assert!(history["server"].contains(&i.to_string()));
    }
}
