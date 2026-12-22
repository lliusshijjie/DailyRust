use crate::backend::{ImageBackend, RecordingBackend, SnapshotOp};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

const ACCOUNTS: TableDefinition<&str, u64> = TableDefinition::new("accounts");
const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const INVARIANT_SUM: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitMode {
    OnePhase,
    TwoPhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixReport {
    pub mode: CommitMode,
    pub total_cut_points: usize,
    pub old_consistent: usize,
    pub new_consistent: usize,
    pub invalid_count: usize,
    pub header_writes: usize,
    pub syncs: usize,
    pub first_new_seq: Option<usize>,
}

/// 对所有账户进行原子转账的切点快照矩阵验证：
/// 证明无论在 1PC 还是 2PC 下，每一个 I/O 切点都只能恢复到完整的旧版本 (v1) 或新版本 (v2)，
/// 且四账户总额始终严格等于 `10_000`。
pub fn run_crash_snapshot_matrix(mode: CommitMode) -> MatrixReport {
    let backend = RecordingBackend::new();
    let db = Database::builder()
        .create_with_backend(backend.clone())
        .expect("create db");

    // V1: 4 账户均分 2500，总额 10000
    {
        let w = db.begin_write().unwrap();
        {
            let mut acc = w.open_table(ACCOUNTS).unwrap();
            acc.insert("a0", 2_500).unwrap();
            acc.insert("a1", 2_500).unwrap();
            acc.insert("a2", 2_500).unwrap();
            acc.insert("a3", 2_500).unwrap();
            w.open_table(META).unwrap().insert("version", 1).unwrap();
        }
        w.commit().unwrap();
    }

    // 录制 V2 原子转账切点
    backend.set_recording(true);
    {
        let mut w = db.begin_write().unwrap();
        w.set_two_phase_commit(matches!(mode, CommitMode::TwoPhase));
        {
            let mut acc = w.open_table(ACCOUNTS).unwrap();
            acc.insert("a0", 1_000).unwrap();
            acc.insert("a1", 4_000).unwrap();
            acc.insert("a2", 3_200).unwrap();
            acc.insert("a3", 1_800).unwrap();
            w.open_table(META).unwrap().insert("version", 2).unwrap();
        }
        w.commit().unwrap();
    }
    backend.set_recording(false);
    let cuts = backend.take_cut_points();

    let mut old_consistent = 0usize;
    let mut new_consistent = 0usize;
    let mut invalid_count = 0usize;
    let mut header_writes = 0usize;
    let mut syncs = 0usize;
    let mut first_new_seq = None;

    for cp in &cuts {
        match cp.op {
            SnapshotOp::Write {
                touches_header: true,
                ..
            } => header_writes += 1,
            SnapshotOp::SyncData => syncs += 1,
            _ => {}
        }

        let opened = Database::builder()
            .set_check_integrity_on_open(true)
            .create_with_backend(ImageBackend::new(cp.image.clone()));

        let Ok(mut snap_db) = opened else {
            invalid_count += 1;
            continue;
        };
        if !snap_db.check_integrity().unwrap_or(false) {
            invalid_count += 1;
            continue;
        }

        let r = snap_db.begin_read().unwrap();
        let ver = r.open_table(META).unwrap().get("version").unwrap().map(|v| v.value());
        let sum: u64 = r
            .open_table(ACCOUNTS)
            .unwrap()
            .iter()
            .unwrap()
            .map(|e| e.unwrap().1.value())
            .sum();

        match (ver, sum) {
            (Some(1), INVARIANT_SUM) => old_consistent += 1,
            (Some(2), INVARIANT_SUM) => {
                new_consistent += 1;
                if first_new_seq.is_none() {
                    first_new_seq = Some(cp.seq);
                }
            }
            _ => invalid_count += 1,
        }
    }

    MatrixReport {
        mode,
        total_cut_points: cuts.len(),
        old_consistent,
        new_consistent,
        invalid_count,
        header_writes,
        syncs,
        first_new_seq,
    }
}
