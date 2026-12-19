use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 直接字段结构体：derive 走 `deserialize_struct` + `deserialize_identifier`，
/// 未知字段直接走 `deserialize_ignored_any`，无需先缓冲成 `Content`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectRecord {
    pub id: u64,
    pub service: String,
    pub region: String,
    pub retries: u8,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraFields {
    pub region: String,
    pub retries: u8,
    pub note: String,
}

/// 使用 `flatten` 的同构结构体：
/// derive 必须改走 `deserialize_map` + `deserialize_any`，先把未消费字段缓冲进
/// 私有 `Content` 枚举（往往带来额外堆分配和拷贝），最后再二次反序列化。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenedRecord {
    pub id: u64,
    pub service: String,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 带动态 `flatten` map 的记录：演示不可信输入下的内存放大与未知键吸收。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlattenedDynamic {
    pub id: u64,
    #[serde(flatten)]
    pub rest: BTreeMap<String, String>,
}

/// 严格模式：未知字段会被数据模型层拒绝。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrictPacket {
    pub version: u8,
    pub count: u64,
}
