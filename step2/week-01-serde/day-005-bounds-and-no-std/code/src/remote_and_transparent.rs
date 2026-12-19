use core::marker::PhantomData;
use serde::{Deserialize, Serialize};
use std::string::String;
use std::vec::Vec;

/// 模拟来自外部 crate 的类型：受孤儿规则限制，不能在当前 crate 直接
/// `impl Serialize for ForeignDuration`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForeignDuration {
    pub secs: u64,
    pub nanos: u32,
}

/// 远程派生镜像定义：字段名、类型与可见性必须与目标类型对齐。
#[derive(Serialize, Deserialize)]
#[serde(remote = "ForeignDuration")]
pub struct ForeignDurationDef {
    pub secs: u64,
    pub nanos: u32,
}

/// 给 `Vec<ForeignDuration>` 提供的适配器模块。
pub mod vec_duration {
    use super::{ForeignDuration, ForeignDurationDef};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::vec::Vec;

    pub fn serialize<S: Serializer>(
        values: &[ForeignDuration],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Helper<'a>(#[serde(with = "ForeignDurationDef")] &'a ForeignDuration);

        serializer.collect_seq(values.iter().map(Helper))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<ForeignDuration>, D::Error> {
        #[derive(Deserialize)]
        struct Helper(#[serde(with = "ForeignDurationDef")] ForeignDuration);

        let helpers = Vec::<Helper>::deserialize(deserializer)?;
        Ok(helpers.into_iter().map(|h| h.0).collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobTiming {
    pub name: String,
    #[serde(with = "ForeignDurationDef")]
    pub timeout: ForeignDuration,
    #[serde(with = "vec_duration")]
    pub splits: Vec<ForeignDuration>,
}

/// `#[serde(transparent)]` 让包装类型在任何格式下都直接委托给唯一非跳过字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UserId(pub u64);

/// 即使有多个字段，只要其余字段全部 `#[serde(skip)]`，依然满足 `transparent` 约束。
/// 反例（会触发编译错误）：若去掉 `#[serde(skip)]`，serde_derive 会报错：
/// `#[serde(transparent)] requires struct to have at most one non-skipped field`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TransparentTagged<T> {
    #[serde(skip)]
    pub local_tag: u8,
    pub inner: T,
}

/// 泛型 newtype：Serde 自动生成 `impl<T: Serialize> Serialize for GenericBox<T>`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenericBox<T>(pub T);

/// 带 `PhantomData<T>` 的泛型类型：必须使用 `#[serde(bound = "")]`，
/// 否则 `MarkerBox<OpaqueMarker>` 会报：
/// `the trait bound OpaqueMarker: Serialize is not satisfied`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpaqueMarker;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerBox<T> {
    pub id: u32,
    #[serde(skip, bound = "")]
    pub _marker: PhantomData<T>,
}
