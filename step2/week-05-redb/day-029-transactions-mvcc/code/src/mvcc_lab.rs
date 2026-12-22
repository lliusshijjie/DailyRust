use redb::backends::InMemoryBackend;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

const KV: TableDefinition<&str, &str> = TableDefinition::new("kv");
const BLOB: TableDefinition<u64, &[u8]> = TableDefinition::new("blob");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MvccReport {
    pub snap1_k1: Option<String>,
    pub snap1_k3: Option<String>,
    pub snap2_k1: Option<String>,
    pub snap2_k3: Option<String>,
    pub after_abort_k1: Option<String>,
    pub after_abort_k4: Option<String>,
    pub reader_saw_before: Option<String>,
    pub reader_saw_after_commits: Option<String>,
    pub latest_after_commits: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinningReport {
    pub baseline_pages: u64,
    pub pinned_peak_pages: u64,
    pub after_release_pages: u64,
}

fn read_str(tx: &redb::ReadTransaction, key: &str) -> Option<String> {
    let table = tx.open_table(KV).ok()?;
    table.get(key).ok().flatten().map(|g| g.value().to_string())
}

/// 1. 验证 MVCC 快照隔离、提交可见性、abort 不可见以及读写并发不阻塞。
pub fn run_mvcc_visibility_experiment() -> MvccReport {
    let db = Arc::new(
        Database::builder()
            .create_with_backend(InMemoryBackend::new())
            .expect("create in-memory redb"),
    );

    // 提交 v1
    {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(KV).unwrap();
            t.insert("k1", "v1").unwrap();
            t.insert("k2", "v2").unwrap();
        }
        w.commit().unwrap();
    }
    let snap1 = db.begin_read().unwrap();

    // 提交 v2
    {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(KV).unwrap();
            t.insert("k1", "v1-updated").unwrap();
            t.insert("k3", "v3").unwrap();
        }
        w.commit().unwrap();
    }
    let snap2 = db.begin_read().unwrap();

    // Tx 3 写入后显式 abort
    {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(KV).unwrap();
            t.insert("k1", "v1-aborted").unwrap();
            t.insert("k4", "v4").unwrap();
        }
        w.abort().unwrap();
    }
    let after_abort = db.begin_read().unwrap();

    // 并发读线程：在主线程连续提交 5 个写事务期间始终持有同一个 ReadTransaction
    let reader_ready = Arc::new((Mutex::new(false), Condvar::new()));
    let writer_done = Arc::new((Mutex::new(false), Condvar::new()));
    let reader_ready_c = Arc::clone(&reader_ready);
    let writer_done_c = Arc::clone(&writer_done);
    let db_reader = Arc::clone(&db);

    let handle = thread::spawn(move || {
        let tx = db_reader.begin_read().unwrap();
        let before = read_str(&tx, "k1");
        {
            let (lock, cv) = &*reader_ready_c;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        {
            let (lock, cv) = &*writer_done_c;
            let guard = lock.lock().unwrap();
            let (_g, _) = cv
                .wait_timeout_while(guard, Duration::from_secs(2), |d| !*d)
                .expect("wait writer done");
        }
        let after = read_str(&tx, "k1");
        (before, after)
    });

    {
        let (lock, cv) = &*reader_ready;
        let guard = lock.lock().unwrap();
        let (_g, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |r| !*r)
            .expect("wait reader ready");
    }

    for rev in 1..=5 {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(KV).unwrap();
            t.insert("k1", format!("rev-{rev}").as_str()).unwrap();
        }
        w.commit().unwrap();
    }
    {
        let (lock, cv) = &*writer_done;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }

    let (reader_saw_before, reader_saw_after_commits) = handle.join().unwrap();
    let latest_tx = db.begin_read().unwrap();

    MvccReport {
        snap1_k1: read_str(&snap1, "k1"),
        snap1_k3: read_str(&snap1, "k3"),
        snap2_k1: read_str(&snap2, "k1"),
        snap2_k3: read_str(&snap2, "k3"),
        after_abort_k1: read_str(&after_abort, "k1"),
        after_abort_k4: read_str(&after_abort, "k4"),
        reader_saw_before,
        reader_saw_after_commits,
        latest_after_commits: read_str(&latest_tx, "k1"),
    }
}

/// 2. 长读事务钉住旧页：在持有 `ReadTransaction` 期间覆盖写会导致已分配页数上升，
///    释放读事务并再次提交后旧页得以回收。
pub fn run_reader_pinning_experiment() -> PinningReport {
    let db = Database::builder()
        .create_with_backend(InMemoryBackend::new())
        .expect("create in-memory redb");

    let initial_stats = {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BLOB).unwrap();
            let payload = vec![0x11u8; 512];
            for k in 0..200u64 {
                t.insert(k, payload.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s
    };

    let long_reader = db.begin_read().unwrap();
    let mut pinned_peak_pages = initial_stats.allocated_pages();
    for round in 1..=4u8 {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BLOB).unwrap();
            let payload = vec![round; 512];
            for k in 0..200u64 {
                t.insert(k, payload.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        pinned_peak_pages = pinned_peak_pages.max(s.allocated_pages());
        w.commit().unwrap();
    }

    drop(long_reader);
    let mut after_release_pages = pinned_peak_pages;
    for round in 5..=6u8 {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BLOB).unwrap();
            t.insert(0, vec![round; 512].as_slice()).unwrap();
        }
        let s = w.stats().unwrap();
        after_release_pages = s.allocated_pages();
        w.commit().unwrap();
    }

    PinningReport {
        baseline_pages: initial_stats.allocated_pages(),
        pinned_peak_pages,
        after_release_pages,
    }
}
