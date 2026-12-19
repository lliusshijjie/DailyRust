use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Serde 默认给 `&[u8]` 的 `Serialize` 会走 `serialize_seq<u8>`，
/// 而加上 `#[serde(borrow)]` 后 `Deserialize` 会走 `deserialize_bytes`。
/// 这里显式用 `serialize_bytes` / `visit_borrowed_bytes`（同 `serde_bytes` 做法），
/// 保证二进制格式下真正零拷贝往返。
mod borrowed_bytes {
    use serde::de::{self, Deserializer, Visitor};
    use serde::ser::Serializer;
    use std::fmt;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<&'de [u8], D::Error> {
        struct BorrowedBytesVisitor;

        impl<'de> Visitor<'de> for BorrowedBytesVisitor {
            type Value = &'de [u8];

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a borrowed byte slice")
            }

            fn visit_borrowed_bytes<E: de::Error>(self, v: &'de [u8]) -> Result<Self::Value, E> {
                Ok(v)
            }
        }

        deserializer.deserialize_bytes(BorrowedBytesVisitor)
    }
}

/// 周复盘综合模型：同时包含借用 `&str`、借用字节切片 `&[u8]`、`Option`、
/// 四种变体形态的枚举以及带 `#[serde(borrow)]` 的 `Cow<'a, str>`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Payload<'a> {
    Ping,
    Raw(#[serde(with = "borrowed_bytes")] &'a [u8]),
    Metric(&'a str, f64),
    Alert {
        code: u16,
        #[serde(borrow)]
        message: Cow<'a, str>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope<'a> {
    pub id: u64,
    pub topic: &'a str,
    pub reply_to: Option<&'a str>,
    #[serde(borrow)]
    pub payload: Payload<'a>,
    #[serde(borrow)]
    pub tags: Vec<&'a str>,
}
