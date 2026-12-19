pub mod de;
pub mod ser;

pub use de::LengthPrefixDeserializer;
pub use ser::LengthPrefixSerializer;

use serde::{de as serde_de, ser as serde_ser};
use std::fmt;

/// 长度前缀的非自描述二进制格式错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LpError {
    UnexpectedEof,
    InvalidBool(u8),
    InvalidOptionTag(u8),
    InvalidUtf8,
    MissingLength,
    NonSelfDescribing,
    TrailingBytes(usize),
    Custom(String),
}

impl fmt::Display for LpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => f.write_str("unexpected EOF"),
            Self::InvalidBool(b) => write!(f, "invalid bool tag: {b}"),
            Self::InvalidOptionTag(b) => write!(f, "invalid option tag: {b}"),
            Self::InvalidUtf8 => f.write_str("invalid UTF-8"),
            Self::MissingLength => f.write_str("seq/map requires known length"),
            Self::NonSelfDescribing => {
                f.write_str("format is not self-describing; deserialize_any is unsupported")
            }
            Self::TrailingBytes(n) => write!(f, "trailing bytes remaining: {n}"),
            Self::Custom(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for LpError {}

impl serde_ser::Error for LpError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::Custom(msg.to_string())
    }
}

impl serde_de::Error for LpError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::Custom(msg.to_string())
    }
}
