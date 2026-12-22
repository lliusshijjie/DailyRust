use crate::snapshot_backend::{ImageBackend, RecordingBackend};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

const BALANCES: TableDefinition<&str, u64> = TableDefinition::new("balances");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashState {
    OldConsistent,
    NewConsistent,
    Inconsistent(String),
}

#[derive(Debug, Clone)]
pub struct CutPointResult {
    pub seq: usize,
    pub op_desc: String,
    pub state: CrashState,
    pub integrity_ok: bool,
}

/// 在写页、翻主槽与 `sync_data` 的每一个切点保存快照，逐个重新打开并校验一致性。
pub fn run_commit_crash_experiment(two_phase: bool) -> Vec<CutPointResult> {
    let backend = RecordingBackend::new();
    let db = Database::builder()
        .create_with_backend(backend.clone())
        .expect("create db");

    // V1: a=100, b=100 (守恒 sum=200)
    {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(BALANCES).unwrap();
            t.insert("a", 100).unwrap();
            t.insert("b", 100).unwrap();
        }
        w.commit().unwrap();
    }

    // 开启切点录制，执行 V2 转账: a=60, b=140 (守恒 sum=200)
    backend.set_recording(true);
    {
        let mut w = db.begin_write().unwrap();
        w.set_two_phase_commit(two_phase);
        {
            let mut t = w.open_table(BALANCES).unwrap();
            t.insert("a", 60).unwrap();
            t.insert("b", 140).unwrap();
        }
        w.commit().unwrap();
    }
    backend.set_recording(false);
    let cuts = backend.take_cut_points();

    let mut results = Vec::with_capacity(cuts.len());
    for cp in cuts {
        let opened = Database::builder()
            .set_check_integrity_on_open(true)
            .create_with_backend(ImageBackend::new(cp.image));

        let (state, integrity_ok) = match opened {
            Err(err) => (CrashState::Inconsistent(format!("open failed: {err}")), false),
            Ok(mut snap_db) => {
                let integrity_ok = snap_db.check_integrity().unwrap_or(false);
                let r = snap_db.begin_read().unwrap();
                let t = r.open_table(BALANCES).unwrap();
                let a = t.get("a").unwrap().map(|v| v.value());
                let b = t.get("b").unwrap().map(|v| v.value());
                let state = match (a, b) {
                    (Some(100), Some(100)) => CrashState::OldConsistent,
                    (Some(60), Some(140)) => CrashState::NewConsistent,
                    other => CrashState::Inconsistent(format!("unexpected state {other:?}")),
                };
                (state, integrity_ok)
            }
        };

        results.push(CutPointResult {
            seq: cp.seq,
            op_desc: cp.op.to_string(),
            state,
            integrity_ok,
        });
    }

    results
}
