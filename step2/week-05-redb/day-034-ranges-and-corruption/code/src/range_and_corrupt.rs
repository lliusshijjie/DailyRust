use crate::custom_key::MetricKey;
use redb::{BackendError, Database, ReadableDatabase, ReadableTable, StorageBackend, TableDefinition};
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, RwLock};

const METRICS: TableDefinition<MetricKey, u64> = TableDefinition::new("metrics");
const WRONG_METRICS: TableDefinition<u64, u64> = TableDefinition::new("metrics");
const PAYLOADS: TableDefinition<&str, &str> = TableDefinition::new("payloads");

#[derive(Clone, Default, Debug)]
struct MemBackend(Arc<RwLock<Vec<u8>>>);

impl MemBackend {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(Arc::new(RwLock::new(bytes)))
    }

    fn snapshot(&self) -> Vec<u8> {
        self.0.read().unwrap().clone()
    }
}

impl StorageBackend for MemBackend {
    fn len(&self) -> Result<u64, BackendError> {
        Ok(self.0.read().unwrap().len() as u64)
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> Result<(), BackendError> {
        let guard = self.0.read().unwrap();
        let start = usize::try_from(offset).map_err(|_| io::Error::other("offset overflow"))?;
        let end = start
            .checked_add(out.len())
            .ok_or_else(|| io::Error::other("read overflow"))?;
        if end > guard.len() {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        out.copy_from_slice(&guard[start..end]);
        Ok(())
    }

    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        let new_len = usize::try_from(len).map_err(|_| io::Error::other("len overflow"))?;
        self.0.write().unwrap().resize(new_len, 0);
        Ok(())
    }

    fn sync_data(&self) -> Result<(), BackendError> {
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        let mut guard = self.0.write().unwrap();
        let start = usize::try_from(offset).map_err(|_| io::Error::other("offset overflow"))?;
        let end = start
            .checked_add(data.len())
            .ok_or_else(|| io::Error::other("write overflow"))?;
        if end > guard.len() {
            guard.resize(end, 0);
        }
        guard[start..end].copy_from_slice(data);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeOracleReport {
    pub total_entries: usize,
    pub full_match: bool,
    pub half_open_match: bool,
    pub inclusive_match: bool,
    pub reverse_match: bool,
    pub type_mismatch_error: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptionReport {
    pub magic_corrupt_rejected: bool,
    pub both_slots_corrupt_rejected: bool,
    pub data_page_corrupt_rejected: bool,
}

/// 1. 与 `BTreeMap` 逐项对照自定义复合键的全扫描、半开区间、闭区间、反向扫描，
///    并验证用错误类型打开同一张表时的 `TableTypeMismatch` 错误路径。
pub fn run_range_oracle_experiment() -> RangeOracleReport {
    let db = Database::builder()
        .create_with_backend(MemBackend::default())
        .expect("create db");
    let mut oracle = BTreeMap::<MetricKey, u64>::new();

    {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(METRICS).unwrap();
            for tenant in 1..=4u16 {
                for step in 0..30u64 {
                    let key = MetricKey {
                        tenant,
                        ts_ms: (step * 100) + u64::from(tenant),
                    };
                    let val = u64::from(tenant) * 1000 + step;
                    t.insert(key, val).unwrap();
                    oracle.insert(key, val);
                }
            }
        }
        w.commit().unwrap();
    }

    let r = db.begin_read().unwrap();
    let t = r.open_table(METRICS).unwrap();

    let full_redb: Vec<(MetricKey, u64)> = t
        .iter()
        .unwrap()
        .map(|res| {
            let (k, v) = res.unwrap();
            (k.value(), v.value())
        })
        .collect();
    let full_oracle: Vec<(MetricKey, u64)> = oracle.iter().map(|(&k, &v)| (k, v)).collect();

    let start = MetricKey {
        tenant: 2,
        ts_ms: 500,
    };
    let end = MetricKey {
        tenant: 3,
        ts_ms: 1203,
    };

    let ho_redb: Vec<(MetricKey, u64)> = t
        .range(start..end)
        .unwrap()
        .map(|res| {
            let (k, v) = res.unwrap();
            (k.value(), v.value())
        })
        .collect();
    let ho_oracle: Vec<(MetricKey, u64)> = oracle.range(start..end).map(|(&k, &v)| (k, v)).collect();

    let inc_redb: Vec<(MetricKey, u64)> = t
        .range(start..=end)
        .unwrap()
        .map(|res| {
            let (k, v) = res.unwrap();
            (k.value(), v.value())
        })
        .collect();
    let inc_oracle: Vec<(MetricKey, u64)> =
        oracle.range(start..=end).map(|(&k, &v)| (k, v)).collect();

    let rev_redb: Vec<(MetricKey, u64)> = t
        .range(start..=end)
        .unwrap()
        .rev()
        .map(|res| {
            let (k, v) = res.unwrap();
            (k.value(), v.value())
        })
        .collect();
    let rev_oracle: Vec<(MetricKey, u64)> = oracle
        .range(start..=end)
        .rev()
        .map(|(&k, &v)| (k, v))
        .collect();

    let type_mismatch_error = r
        .open_table(WRONG_METRICS)
        .expect_err("wrong key type must fail")
        .to_string();

    RangeOracleReport {
        total_entries: oracle.len(),
        full_match: full_redb == full_oracle,
        half_open_match: ho_redb == ho_oracle,
        inclusive_match: inc_redb == inc_oracle,
        reverse_match: rev_redb == rev_oracle,
        type_mismatch_error,
    }
}

/// 2. 注入三类损坏（magic、双提交槽校验和、数据页载荷）并验证 redb 检出损坏。
pub fn run_corruption_detection_experiment() -> CorruptionReport {
    let mem = MemBackend::default();
    let db = Database::builder()
        .create_with_backend(mem.clone())
        .expect("create db");
    {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(PAYLOADS).unwrap();
            t.insert("marker", "MARKER_PAYLOAD_42").unwrap();
        }
        w.commit().unwrap();
    }
    drop(db);
    let clean = mem.snapshot();

    // 1. 篡改 magic byte
    let mut bad_magic = clean.clone();
    bad_magic[0] ^= 0xFF;
    let magic_corrupt_rejected = Database::builder()
        .set_check_integrity_on_open(true)
        .create_with_backend(MemBackend::from_bytes(bad_magic))
        .is_err();

    // 2. 同时篡改两个提交槽的校验和（slot 0: 64+112, slot 1: 192+112）
    let mut bad_slots = clean.clone();
    bad_slots[64 + 112] ^= 0xFF;
    bad_slots[192 + 112] ^= 0xFF;
    let both_slots_corrupt_rejected = Database::builder()
        .set_check_integrity_on_open(true)
        .create_with_backend(MemBackend::from_bytes(bad_slots))
        .is_err();

    // 3. 篡改数据页内的载荷字节
    let needle = b"MARKER_PAYLOAD_42";
    let pos = clean
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("payload marker must exist in database bytes");
    let mut bad_data = clean;
    bad_data[pos] ^= 0x01;
    let data_page_corrupt_rejected = match Database::builder()
        .set_check_integrity_on_open(true)
        .open_read_only_with_backend(MemBackend::from_bytes(bad_data))
    {
        Err(_) => true,
        Ok(ro) => match ro.begin_read() {
            Err(_) => true,
            Ok(r) => match r.open_table(PAYLOADS) {
                Err(_) => true,
                Ok(t) => t.get("marker").is_err(),
            },
        },
    };

    CorruptionReport {
        magic_corrupt_rejected,
        both_slots_corrupt_rejected,
        data_page_corrupt_rejected,
    }
}
