use serde::{de, ser};
use std::fmt;

/// 带字节偏移的格式错误，便于在测试与日志中精确定位失败现场。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireErrorKind {
    BadMagic,
    UnsupportedVersion(u8),
    UnexpectedEof,
    InvalidBool(u8),
    InvalidOptionTag(u8),
    InvalidUtf8,
    VarintOverflow,
    LengthOverflow,
    TrailingBytes(usize),
    NonSelfDescribing,
    MissingLength,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError {
    pub at: usize,
    pub kind: WireErrorKind,
}

impl WireError {
    pub fn new(at: usize, kind: WireErrorKind) -> Self {
        Self { at, kind }
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "wire error at byte {}: {:?}", self.at, self.kind)
    }
}

impl std::error::Error for WireError {}

impl ser::Error for WireError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::new(0, WireErrorKind::Custom(msg.to_string()))
    }
}

impl de::Error for WireError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::new(0, WireErrorKind::Custom(msg.to_string()))
    }
}
