use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

fn default_retries() -> u8 {
    3
}

/// 演示 `rename`、`rename_all`、`alias`、`default`、`skip` 与 `deny_unknown_fields`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServiceConfig {
    #[serde(rename = "svcName", alias = "service_name")]
    pub service_name: String,

    #[serde(default = "default_retries")]
    pub max_retries: u8,

    #[serde(default)]
    pub enabled: bool,

    #[serde(skip)]
    pub runtime_token: String,

    #[serde(skip_serializing)]
    pub bootstrap_secret: Option<String>,

    #[serde(skip_deserializing)]
    pub computed_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerInfo {
    pub team: String,
    pub oncall: String,
}

/// 演示 `flatten`：把 `OwnerInfo` 字段平铺到顶层，并把未知字段收入 `extra`。
/// 注意：Serde 不允许 `#[serde(deny_unknown_fields)]` 与 `#[serde(flatten)]` 同用。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlattenedRecord {
    pub id: u64,
    #[serde(flatten)]
    pub owner: OwnerInfo,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
