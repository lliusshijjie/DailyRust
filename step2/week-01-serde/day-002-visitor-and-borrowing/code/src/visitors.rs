use serde::de::{self, DeserializeSeed, Deserializer, Visitor};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fmt;

/// 记录 `Visitor` 实际命中的分支方法。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisitorCall {
    VisitBorrowedStr(String),
    VisitStr(String),
    VisitString(String),
    VisitU64(u64),
    VisitBool(bool),
    VisitUnit,
}

/// 1. 借用目标 `&'de str`：只有 `visit_borrowed_str` 成功；
///    遇到转义字符或 `from_reader` 时会落到 `visit_str` 并报错。
pub struct BorrowedStrSeed<'log> {
    pub log: &'log mut Vec<VisitorCall>,
}

impl<'de> DeserializeSeed<'de> for BorrowedStrSeed<'_> {
    type Value = &'de str;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct StrVisitor<'log> {
            log: &'log mut Vec<VisitorCall>,
        }

        impl<'de> Visitor<'de> for StrVisitor<'_> {
            type Value = &'de str;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a borrowed UTF-8 string slice")
            }

            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitBorrowedStr(v.to_string()));
                Ok(v)
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitStr(v.to_string()));
                Err(E::invalid_type(de::Unexpected::Str(v), &self))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitString(v.clone()));
                Err(E::invalid_type(de::Unexpected::Str(&v), &self))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitU64(v));
                Err(E::invalid_type(de::Unexpected::Unsigned(v), &self))
            }

            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitBool(v));
                Err(E::invalid_type(de::Unexpected::Bool(v), &self))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitUnit);
                Err(E::invalid_type(de::Unexpected::Unit, &self))
            }
        }

        deserializer.deserialize_str(StrVisitor { log: self.log })
    }
}

/// 2. 拥有目标 `String`：无论 `visit_borrowed_str` / `visit_str` / `visit_string` 都能产出 `String`。
pub struct OwnedStringSeed<'log> {
    pub log: &'log mut Vec<VisitorCall>,
}

impl<'de> DeserializeSeed<'de> for OwnedStringSeed<'_> {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct StringVisitor<'log> {
            log: &'log mut Vec<VisitorCall>,
        }

        impl<'de> Visitor<'de> for StringVisitor<'_> {
            type Value = String;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a UTF-8 string")
            }

            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitBorrowedStr(v.to_string()));
                Ok(v.to_owned())
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitStr(v.to_string()));
                Ok(v.to_owned())
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitString(v.clone()));
                Ok(v)
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitU64(v));
                Err(E::invalid_type(de::Unexpected::Unsigned(v), &self))
            }
        }

        deserializer.deserialize_string(StringVisitor { log: self.log })
    }
}

/// 3. `Cow<'de, str>`：无转义切片输入时零拷贝走 `Cow::Borrowed`；
///    有转义或来自 `Read` 时平滑回退到 `Cow::Owned`。
pub struct CowStrSeed<'log> {
    pub log: &'log mut Vec<VisitorCall>,
}

impl<'de> DeserializeSeed<'de> for CowStrSeed<'_> {
    type Value = Cow<'de, str>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct CowVisitor<'log> {
            log: &'log mut Vec<VisitorCall>,
        }

        impl<'de> Visitor<'de> for CowVisitor<'_> {
            type Value = Cow<'de, str>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a borrowed or owned UTF-8 string")
            }

            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitBorrowedStr(v.to_string()));
                Ok(Cow::Borrowed(v))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitStr(v.to_string()));
                Ok(Cow::Owned(v.to_owned()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitString(v.clone()));
                Ok(Cow::Owned(v))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitU64(v));
                Err(E::invalid_type(de::Unexpected::Unsigned(v), &self))
            }
        }

        deserializer.deserialize_str(CowVisitor { log: self.log })
    }
}

/// 4. 通过 `deserialize_any` 驱动 `Visitor`：
///    对比 `deserialize_str`（格式层在看到数字 `4` 时就提前报错，不会调用 `visit_u64`），
///    `deserialize_any` 会按 JSON 实际类型分派到 `Visitor::visit_u64`。
pub struct AnyToStrSeed<'log> {
    pub log: &'log mut Vec<VisitorCall>,
}

impl<'de> DeserializeSeed<'de> for AnyToStrSeed<'_> {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct AnyProbeVisitor<'log> {
            log: &'log mut Vec<VisitorCall>,
        }

        impl<'de> Visitor<'de> for AnyProbeVisitor<'_> {
            type Value = String;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a UTF-8 string")
            }

            fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitBorrowedStr(v.to_string()));
                Ok(v.to_owned())
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitStr(v.to_string()));
                Ok(v.to_owned())
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                self.log.push(VisitorCall::VisitU64(v));
                Err(E::invalid_type(de::Unexpected::Unsigned(v), &self))
            }
        }

        deserializer.deserialize_any(AnyProbeVisitor { log: self.log })
    }
}

/// 5. 带外部上下文的 `DeserializeSeed`：不依赖全局状态，在反序列化期间拼接前缀。
pub struct PrefixSeed<'p> {
    pub prefix: &'p str,
}

impl<'de> DeserializeSeed<'de> for PrefixSeed<'_> {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(format!("{}{s}", self.prefix))
    }
}

/// 对比 derive 默认行为与显式 `#[serde(borrow)]`：
/// Serde 为 `Cow<'a, str>` 提供的默认 `Deserialize` impl 会始终分配 `Cow::Owned`，
/// 只有加上 `#[serde(borrow)]`（或自定义 visitor）才会尝试零拷贝借用。
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultCow<'a> {
    pub text: Cow<'a, str>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorrowedCow<'a> {
    #[serde(borrow)]
    pub text: Cow<'a, str>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorrowedRef<'a> {
    pub text: &'a str,
}
