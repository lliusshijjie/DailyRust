use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use std::marker::PhantomData;

/// Derive 版本：含普通字段、永久跳过字段、`skip_serializing_if` 动态跳过字段。
#[derive(Debug, Clone, Serialize)]
pub struct DerivedConfig {
    pub name: String,
    pub retries: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing)]
    pub internal_secret: String,
}

/// 手写版本：精确还原 `serde_derive` 生成的调用协议：
/// - `len` 只计入实际会被序列化的字段（动态跳过条件在 `serialize_struct` 前求和）
/// - 被 `skip_serializing_if` 跳过的字段会调用 `skip_field(key)`，而不是完全沉默
/// - 被 `skip_serializing` 静态跳过的字段在宏展开时完全不会生成代码
#[derive(Debug, Clone)]
pub struct ManualConfig {
    pub name: String,
    pub retries: u8,
    pub token: Option<String>,
    pub internal_secret: String,
}

impl Serialize for ManualConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let len = 2 + usize::from(self.token.is_some());
        let mut state = serializer.serialize_struct("DerivedConfig", len)?;
        state.serialize_field("name", &self.name)?;
        state.serialize_field("retries", &self.retries)?;
        if let Some(token) = &self.token {
            state.serialize_field("token", token)?;
        } else {
            state.skip_field("token")?;
        }
        state.end()
    }
}

/// 故意不实现 `Serialize` 的标记类型，用来验证泛型 bound 推断。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotSerializable;

/// 默认 derive 推断：只要结构体出现泛型参数 `T`，
/// 即使 `T` 仅用于 `PhantomData<T>`，serde_derive 也会自动加上 `T: Serialize`。
#[derive(Debug, Serialize)]
pub struct AutoBounded<T> {
    pub value: u64,
    #[serde(skip)]
    pub marker: PhantomData<T>,
}

/// 显式 `#[serde(bound = "")]` 覆盖自动推断，让 `PhantomFixed<NotSerializable>` 可直接序列化。
#[derive(Debug, Serialize)]
pub struct PhantomFixed<T> {
    pub value: u64,
    #[serde(skip, bound = "")]
    pub marker: PhantomData<T>,
}

pub trait HasSummary {
    fn summary(&self) -> String;
}

impl HasSummary for NotSerializable {
    fn summary(&self) -> String {
        "marker-only".to_string()
    }
}

fn serialize_summary<T: HasSummary, S: Serializer>(
    value: &T,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.summary())
}

/// 当字段使用 `serialize_with` 时，如果不覆盖 `bound`，
/// serde_derive 仍可能按字段类型推导多余的 `T: Serialize`。
#[derive(Debug, Serialize)]
pub struct CustomBounded<T>
where
    T: HasSummary,
{
    pub id: u32,
    #[serde(
        serialize_with = "serialize_summary",
        bound(serialize = "T: HasSummary")
    )]
    pub payload: T,
}

/// 泛型包装类型：观察 `T: Serialize` 仅在真正需要时生效。
#[derive(Debug, Serialize)]
pub struct Envelope<T> {
    pub version: u8,
    pub body: T,
}
