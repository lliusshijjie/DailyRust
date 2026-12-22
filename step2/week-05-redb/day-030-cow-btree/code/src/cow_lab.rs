use crate::header_peek::peek_header;
use redb::{CompactionMode, Database, TableDefinition};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const DATA: TableDefinition<u64, &[u8]> = TableDefinition::new("data");
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// RAII 临时数据库路径：始终创建在系统临时目录，析构时自动删除。
struct TempDbPath {
    path: PathBuf,
}

impl TempDbPath {
    fn new(tag: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("daliyrust-w05-d030-{tag}-{}-{id}.redb", std::process::id());
        Self {
            path: std::env::temp_dir().join(name),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDbPath {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageMetric {
    pub stage: &'static str,
    pub file_len: u64,
    pub tree_height: u32,
    pub leaf_pages: u64,
    pub branch_pages: u64,
    pub allocated_pages: u64,
    pub primary_slot: usize,
    pub tx_id: u64,
    pub root_page: Option<(u32, u32, u8)>,
}

fn record_stage(stage: &'static str, path: &Path, stats: redb::DatabaseStats) -> StageMetric {
    let file_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let hdr = peek_header(path);
    StageMetric {
        stage,
        file_len,
        tree_height: stats.tree_height(),
        leaf_pages: stats.leaf_pages(),
        branch_pages: stats.branch_pages(),
        allocated_pages: stats.allocated_pages(),
        primary_slot: hdr.primary_slot,
        tx_id: hdr.tx_id,
        root_page: hdr.root_page,
    }
}

fn lcg_next(state: &mut u64) -> u64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *state
}

/// 跟踪顺序插入、触发 B+ 树分裂、随机插入、覆盖写（COW 新根页 + 翻转主槽）以及删除后压缩的完整过程。
/// Windows 下 redb 持有文件独占锁，因此每阶段提交后先关闭再读取 512B 文件头。
pub fn run_cow_btree_experiment() -> Vec<StageMetric> {
    let tmp = TempDbPath::new("cow");
    drop(Database::create(tmp.path()).expect("create temp redb"));
    let mut metrics = Vec::new();
    let val_128 = vec![0xA5u8; 128];

    // 1. 顺序插入 10 条（单层叶子页）
    let s1 = {
        let db = Database::open(tmp.path()).expect("open db");
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(DATA).unwrap();
            for k in 0..10u64 {
                t.insert(k, val_128.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s
    };
    metrics.push(record_stage("seq_insert_10", tmp.path(), s1));

    // 2. 顺序插入 600 条（触发 B+ 树分裂，出现 branch 页）
    let s2 = {
        let db = Database::open(tmp.path()).expect("open db");
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(DATA).unwrap();
            for k in 10..610u64 {
                t.insert(k, val_128.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s
    };
    metrics.push(record_stage("seq_insert_600", tmp.path(), s2));

    // 3. 随机插入 600 条（触发叶子内部插入与分裂）
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    let mut rand_keys = Vec::with_capacity(600);
    for _ in 0..600 {
        rand_keys.push(10_000 + (lcg_next(&mut rng) % 50_000));
    }
    let s3 = {
        let db = Database::open(tmp.path()).expect("open db");
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(DATA).unwrap();
            for &k in &rand_keys {
                t.insert(k, val_128.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s
    };
    metrics.push(record_stage("random_insert_600", tmp.path(), s3));

    // 4. 覆盖写 600 条（验证 COW：新 root_page + 主提交槽翻转）
    let val_new = vec![0x5Au8; 128];
    let s4 = {
        let db = Database::open(tmp.path()).expect("open db");
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(DATA).unwrap();
            for k in 0..600u64 {
                t.insert(k, val_new.as_slice()).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s
    };
    metrics.push(record_stage("overwrite_600", tmp.path(), s4));

    // 5. 删除 800 条
    let s5 = {
        let db = Database::open(tmp.path()).expect("open db");
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(DATA).unwrap();
            for k in 0..400u64 {
                t.remove(k).unwrap();
            }
            for &k in rand_keys.iter().take(400) {
                t.remove(k).unwrap();
            }
        }
        let s = w.stats().unwrap();
        w.commit().unwrap();
        s
    };
    metrics.push(record_stage("delete_800", tmp.path(), s5));

    // 6. 执行 compact(CompactionMode::Balanced)
    let s6 = {
        let mut db = Database::open(tmp.path()).expect("open db");
        let _ = db.compact(CompactionMode::Balanced).unwrap();
        let w = db.begin_write().unwrap();
        let s = w.stats().unwrap();
        w.abort().unwrap();
        s
    };
    metrics.push(record_stage("after_compact", tmp.path(), s6));

    metrics
}
