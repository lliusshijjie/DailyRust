use redb::{Key, TypeName, Value};
use std::cmp::Ordering;

/// 自定义复合定长键 `(tenant: u16, ts_ms: u64)`：
/// 采用大端字节序编码，保证 `compare` 的字典序与 `(tenant, ts_ms)` 全序完全一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MetricKey {
    pub tenant: u16,
    pub ts_ms: u64,
}

impl Value for MetricKey {
    type SelfType<'a> = MetricKey;
    type AsBytes<'a> = [u8; 10];

    fn fixed_width() -> Option<usize> {
        Some(10)
    }

    fn from_bytes<'a>(data: &'a [u8]) -> Self::SelfType<'a>
    where
        Self: 'a,
    {
        let tenant = u16::from_be_bytes(data[0..2].try_into().unwrap());
        let ts_ms = u64::from_be_bytes(data[2..10].try_into().unwrap());
        MetricKey { tenant, ts_ms }
    }

    fn as_bytes<'a, 'b: 'a>(value: &'a Self::SelfType<'b>) -> Self::AsBytes<'a>
    where
        Self: 'b,
    {
        let mut out = [0u8; 10];
        out[0..2].copy_from_slice(&value.tenant.to_be_bytes());
        out[2..10].copy_from_slice(&value.ts_ms.to_be_bytes());
        out
    }

    fn type_name() -> TypeName {
        TypeName::new("w05_day034::MetricKey")
    }
}

impl Key for MetricKey {
    fn compare(data1: &[u8], data2: &[u8]) -> Ordering {
        data1.cmp(data2)
    }
}
