use crate::visitors::{BorrowedStrSeed, CowStrSeed, OwnedStringSeed, VisitorCall};
use serde::de::DeserializeSeed;
use std::borrow::Cow;
use std::io::Cursor;

#[derive(Debug)]
pub struct ProbeOutcome {
    pub label: &'static str,
    pub calls: Vec<VisitorCall>,
    pub result: String,
    pub is_ok: bool,
    pub is_borrowed: bool,
}

pub fn probe_from_str(label: &'static str, input: &str) -> [ProbeOutcome; 3] {
    let mut log_str = Vec::new();
    let mut de_str = serde_json::Deserializer::from_str(input);
    let r_str = BorrowedStrSeed { log: &mut log_str }.deserialize(&mut de_str);
    let o_str = match r_str {
        Ok(s) => ProbeOutcome {
            label: "&str",
            calls: log_str,
            result: format!("Ok({s:?})"),
            is_ok: true,
            is_borrowed: true,
        },
        Err(e) => ProbeOutcome {
            label: "&str",
            calls: log_str,
            result: format!("Err({e})"),
            is_ok: false,
            is_borrowed: false,
        },
    };

    let mut log_string = Vec::new();
    let mut de_string = serde_json::Deserializer::from_str(input);
    let r_string = OwnedStringSeed {
        log: &mut log_string,
    }
    .deserialize(&mut de_string);
    let o_string = match r_string {
        Ok(s) => ProbeOutcome {
            label: "String",
            calls: log_string,
            result: format!("Ok({s:?})"),
            is_ok: true,
            is_borrowed: false,
        },
        Err(e) => ProbeOutcome {
            label: "String",
            calls: log_string,
            result: format!("Err({e})"),
            is_ok: false,
            is_borrowed: false,
        },
    };

    let mut log_cow = Vec::new();
    let mut de_cow = serde_json::Deserializer::from_str(input);
    let r_cow = CowStrSeed { log: &mut log_cow }.deserialize(&mut de_cow);
    let o_cow = match r_cow {
        Ok(Cow::Borrowed(s)) => ProbeOutcome {
            label: "Cow<'de, str>",
            calls: log_cow,
            result: format!("Ok(Borrowed({s:?}))"),
            is_ok: true,
            is_borrowed: true,
        },
        Ok(Cow::Owned(s)) => ProbeOutcome {
            label: "Cow<'de, str>",
            calls: log_cow,
            result: format!("Ok(Owned({s:?}))"),
            is_ok: true,
            is_borrowed: false,
        },
        Err(e) => ProbeOutcome {
            label: "Cow<'de, str>",
            calls: log_cow,
            result: format!("Err({e})"),
            is_ok: false,
            is_borrowed: false,
        },
    };

    let _ = label;
    [o_str, o_string, o_cow]
}

/// 来自 `std::io::Read` 的输入生命周期短于反序列化器本身：
/// `serde_json::from_reader` 只能把临时缓冲交给 `visit_str`，
/// 即使内容没有转义，`&str` 借用也会失败，而 `Cow` 会退化为 `Owned`。
pub fn probe_from_reader(input: &[u8]) -> (Result<String, String>, Result<bool, String>) {
    let mut log_str = Vec::new();
    let mut de_str = serde_json::Deserializer::from_reader(Cursor::new(input));
    let str_res = BorrowedStrSeed { log: &mut log_str }
        .deserialize(&mut de_str)
        .map(str::to_owned)
        .map_err(|e| e.to_string());

    let mut log_cow = Vec::new();
    let mut de_cow = serde_json::Deserializer::from_reader(Cursor::new(input));
    let cow_res = CowStrSeed { log: &mut log_cow }
        .deserialize(&mut de_cow)
        .map(|c| matches!(c, Cow::Borrowed(_)))
        .map_err(|e| e.to_string());

    (str_res, cow_res)
}
