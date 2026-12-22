use redb::{CompactionMode, Database, Durability, ReadableDatabase, ReadableTable, TableDefinition};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const BLOB: TableDefinition<u64, &[u8]> = TableDefinition::new("blob");
const META: TableDefinition<&str, &str> = TableDefinition::new("meta");
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDbFile {
    path: PathBuf,
}

impl TempDbFile {
    fn new(tag: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("daliyrust-w05-d033-{tag}-{}-{id}.redb", std::process::id());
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
pub struct ReclaimReport {
    pub baseline_pages: u64,
    pub pinned_peak_pages: u64,
    pub after_drop_pages: u64,
    pub pinned_file_len: u64,
    pub after_compact_file_len: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavepointRestartReport {
    pub sp_id: u64,
    pub listed_after_restart: bool,
    pub restored_config: Option<String>,
    pub restored_count: Option<String>,
    pub extra_removed: bool,
    pub deleted_ok: bool,
}

/// 1. 长读事务钉住旧版本页 -> 文件增长 -> 释放读事务并压缩 -> 回收空间。
pub fn run_reader_reclamation_experiment() -> ReclaimReport {
    let tmp = TempDbFile::new("reclaim");
    let mut db = Database::create(tmp.path()).expect("create temp db");

    let baseline_pages = {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BLOB).unwrap();
            let payload = vec![0x01u8; 256];
            for k in 0..250u64 {
                t.insert(k, payload.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s.allocated_pages()
    };

    let long_reader = db.begin_read().unwrap();
    let mut pinned_peak_pages = baseline_pages;
    for round in 1..=5u8 {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BLOB).unwrap();
            let payload = vec![round; 256];
            for k in 0..250u64 {
                t.insert(k, payload.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        pinned_peak_pages = pinned_peak_pages.max(s.allocated_pages());
        w.commit().unwrap();
    }
    let pinned_file_len = fs::metadata(tmp.path()).unwrap().len();

    // 释放长读事务并执行清理提交 + 压缩
    drop(long_reader);
    let mut after_drop_pages = pinned_peak_pages;
    for round in 6..=7u8 {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BLOB).unwrap();
            if round == 6 {
                for k in 0..200u64 {
                    t.remove(k).unwrap();
                }
            } else {
                t.insert(249, vec![round; 256].as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        after_drop_pages = s.allocated_pages();
        w.commit().unwrap();
    }

    let _ = db.compact(CompactionMode::Balanced).unwrap();
    let after_compact_file_len = fs::metadata(tmp.path()).unwrap().len();

    ReclaimReport {
        baseline_pages,
        pinned_peak_pages,
        after_drop_pages,
        pinned_file_len,
        after_compact_file_len,
    }
}

/// 2. Persistent savepoint 跨数据库重启保留并可回滚到保存点状态。
pub fn run_persistent_savepoint_restart_experiment() -> SavepointRestartReport {
    let tmp = TempDbFile::new("savepoint");

    let sp_id = {
        let db = Database::create(tmp.path()).expect("create db");
        // 先提交 v1，再在干净写事务中创建 persistent savepoint（redb 5 要求保存点记录已提交状态）。
        {
            let w = db.begin_write().unwrap();
            {
                let mut t = w.open_table(META).unwrap();
                t.insert("config", "v1").unwrap();
                t.insert("count", "10").unwrap();
            }
            w.commit().unwrap();
        }

        let sp_id = {
            let mut w = db.begin_write().unwrap();
            w.set_durability(Durability::Immediate).unwrap();
            let sp_id = w.persistent_savepoint().expect("create persistent savepoint");
            w.commit().unwrap();
            sp_id
        };

        // 后续写入 v2-corrupt 与多余键 extra
        let w2 = db.begin_write().unwrap();
        {
            let mut t = w2.open_table(META).unwrap();
            t.insert("config", "v2-corrupt").unwrap();
            t.insert("count", "999").unwrap();
            t.insert("extra", "junk").unwrap();
        }
        w2.commit().unwrap();
        sp_id
    };

    // 关闭并重新打开数据库（模拟重启）
    let db = Database::open(tmp.path()).expect("reopen db");
    let listed_after_restart = {
        let w = db.begin_write().unwrap();
        let found = w.list_persistent_savepoints().unwrap().any(|id| id == sp_id);
        w.abort().unwrap();
        found
    };

    // 读取并恢复保存点
    {
        let mut w = db.begin_write().unwrap();
        let sp = w.get_persistent_savepoint(sp_id).expect("load savepoint");
        w.restore_savepoint(&sp).expect("restore savepoint");
        w.commit().unwrap();
    }

    let (restored_config, restored_count, extra_removed) = {
        let r = db.begin_read().unwrap();
        let t = r.open_table(META).unwrap();
        let cfg = t.get("config").unwrap().map(|v| v.value().to_string());
        let cnt = t.get("count").unwrap().map(|v| v.value().to_string());
        let extra = t.get("extra").unwrap().is_none();
        (cfg, cnt, extra)
    };

    let deleted_ok = {
        let mut w = db.begin_write().unwrap();
        w.set_durability(Durability::Immediate).unwrap();
        let ok = w.delete_persistent_savepoint(sp_id).unwrap();
        w.commit().unwrap();
        ok
    };

    SavepointRestartReport {
        sp_id,
        listed_after_restart,
        restored_config,
        restored_count,
        extra_removed,
        deleted_ok,
    }
}
