use redb::{CompactionMode, Database, Durability, ReadableDatabase, ReadableTable, TableDefinition};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const ACCOUNTS: TableDefinition<&str, u64> = TableDefinition::new("accounts");
const BLOAT: TableDefinition<u64, &[u8]> = TableDefinition::new("bloat");
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDbFile {
    path: PathBuf,
}

impl TempDbFile {
    fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("daliyrust-w05-d035-{}-{id}.redb", std::process::id());
        Self {
            path: std::env::temp_dir().join(name),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDbFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombinedRecoveryReport {
    pub baseline_pages: u64,
    pub pinned_peak_pages: u64,
    pub after_restore_and_compact_pages: u64,
    pub reader_saw_v1_sum: u64,
    pub restored_sum: u64,
    pub integrity_ok: bool,
}

/// 组合长读事务钉住、persistent savepoint、膨胀写入、跨重启回滚、压缩与完整性校验。
pub fn run_combined_recovery_experiment() -> CombinedRecoveryReport {
    let tmp = TempDbFile::new();

    let (sp_id, baseline_pages, pinned_peak_pages, reader_saw_v1_sum) = {
        let db = Database::create(tmp.path()).expect("create temp db");
        let (sp_id, baseline_pages) = {
            {
                let w = db.begin_write().unwrap();
                {
                    let mut acc = w.open_table(ACCOUNTS).unwrap();
                    acc.insert("a0", 5_000).unwrap();
                    acc.insert("a1", 5_000).unwrap();
                }
                w.commit().unwrap();
            }
            let mut w = db.begin_write().unwrap();
            w.set_durability(Durability::Immediate).unwrap();
            let sp_id = w.persistent_savepoint().unwrap();
            let pages = w.stats().unwrap().allocated_pages();
            w.commit().unwrap();
            (sp_id, pages)
        };

        let long_reader = db.begin_read().unwrap();
        let mut pinned_peak_pages = baseline_pages;
        for round in 1..=3u8 {
            let w = db.begin_write().unwrap();
            {
                let mut acc = w.open_table(ACCOUNTS).unwrap();
                acc.insert("a0", 1_000).unwrap();
                acc.insert("a1", 1_000).unwrap();
                let mut b = w.open_table(BLOAT).unwrap();
                let payload = vec![round; 256];
                for k in 0..200u64 {
                    b.insert(k, payload.as_slice()).unwrap();
                }
            }
            pinned_peak_pages = pinned_peak_pages.max(w.stats().unwrap().allocated_pages());
            w.commit().unwrap();
        }

        let reader_saw_v1_sum: u64 = long_reader
            .open_table(ACCOUNTS)
            .unwrap()
            .iter()
            .unwrap()
            .map(|e| e.unwrap().1.value())
            .sum();
        drop(long_reader);
        (sp_id, baseline_pages, pinned_peak_pages, reader_saw_v1_sum)
    };

    // 重启并从 persistent savepoint 回滚，随后删除保存点并压缩 + 校验完整性。
    let mut db = Database::open(tmp.path()).expect("reopen temp db");
    {
        let mut w = db.begin_write().unwrap();
        w.set_durability(Durability::Immediate).unwrap();
        let sp = w.get_persistent_savepoint(sp_id).unwrap();
        w.restore_savepoint(&sp).unwrap();
        w.delete_persistent_savepoint(sp_id).unwrap();
        w.commit().unwrap();
    }

    let _ = db.compact(CompactionMode::Balanced).unwrap();
    let integrity_ok = db.check_integrity().unwrap();

    let (after_restore_and_compact_pages, restored_sum) = {
        let w = db.begin_write().unwrap();
        let pages = w.stats().unwrap().allocated_pages();
        w.abort().unwrap();
        let r = db.begin_read().unwrap();
        let sum: u64 = r
            .open_table(ACCOUNTS)
            .unwrap()
            .iter()
            .unwrap()
            .map(|e| e.unwrap().1.value())
            .sum();
        (pages, sum)
    };

    CombinedRecoveryReport {
        baseline_pages,
        pinned_peak_pages,
        after_restore_and_compact_pages,
        reader_saw_v1_sum,
        restored_sum,
        integrity_ok,
    }
}
