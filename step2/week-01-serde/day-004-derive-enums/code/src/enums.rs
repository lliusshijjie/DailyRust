use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub trace_id: String,
}

/// 1. 外部标签（Externally tagged，Serde 默认）
///    - 变体名作为外层 object 的 key
///    - 支持全部四种变体形状（unit / newtype / tuple / struct）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExternalEvent {
    Ping,
    Code(u16),
    Pair(String, u32),
    Created { id: u64, name: String },
}

/// 2. 内部标签（Internally tagged）
///    - `tag` 字段直接混入变体内容对象里
///    - 注意：不能直接包含 tuple 变体（编译期被 serde_derive 拒绝），
///      newtype 变体也只允许内部能序列化为 map/unit 的类型（如结构体 `Meta`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum InternalEvent {
    Ping,
    WithMeta(Meta),
    Created { id: u64, name: String },
}

/// 3. 相邻标签（Adjacently tagged）
///    - `tag` 与 `content` 成为并列字段，重新支持 tuple/标量 newtype 变体。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload")]
pub enum AdjacentEvent {
    Ping,
    Code(u16),
    Pair(String, u32),
    Created { id: u64, name: String },
}

/// 4. 无标签（Untagged）
///    - 不写入变体名；反序列化按声明顺序逐个试探，第一个匹配成功者获胜！
///    - 下面 `First` 与 `Second` 在 JSON 中形状相同，顺序决定了歧义归属。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UntaggedEvent {
    Code(u16),
    Pair(String, u32),
    Created { id: u64, name: String },
    Fallback { id: u64 },
}

/// 验证顺序敏感性：`Small` 与 `Wide` 都是 `{ id: u64 }`，总是先命中前面的变体。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AmbiguousUntagged {
    First { id: u64 },
    Second { id: u64 },
}
