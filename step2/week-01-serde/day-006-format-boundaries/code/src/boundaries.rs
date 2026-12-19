use crate::models::{FlattenedRecord, StrictPacket};
use serde_json::error::Category;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundaryLayer {
    /// 格式层：语法损坏（括号不匹配、尾随逗号、非法转义）。
    FormatSyntax,
    /// 格式层：输入提前结束。
    FormatEof,
    /// 格式层：递归深度超出限制（serde_json 默认 128）。
    FormatRecursionLimit,
    /// 数据模型层：合法 JSON 但类型/字段/约束不满足目标 Rust 类型。
    DataModel,
    /// 未知分类（不应出现）。
    Other,
}

#[derive(Debug, Clone)]
pub struct BoundaryCase {
    pub name: &'static str,
    pub layer: BoundaryLayer,
    pub category: Category,
    pub message: String,
}

fn classify(err: &serde_json::Error) -> BoundaryLayer {
    match err.classify() {
        Category::Syntax => {
            if err.to_string().contains("recursion limit") {
                BoundaryLayer::FormatRecursionLimit
            } else {
                BoundaryLayer::FormatSyntax
            }
        }
        Category::Eof => BoundaryLayer::FormatEof,
        Category::Data => BoundaryLayer::DataModel,
        Category::Io => BoundaryLayer::Other,
    }
}

pub fn run_bad_input_suite() -> Vec<BoundaryCase> {
    let mut out = Vec::new();

    let trailing_comma = r#"{"version":1,"count":2,}"#;
    let err = serde_json::from_str::<StrictPacket>(trailing_comma).unwrap_err();
    out.push(BoundaryCase {
        name: "trailing comma",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    let truncated = r#"{"version":1,"count":"#;
    let err = serde_json::from_str::<StrictPacket>(truncated).unwrap_err();
    out.push(BoundaryCase {
        name: "truncated EOF",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    let wrong_type = r#"{"version":1,"count":"not-a-number"}"#;
    let err = serde_json::from_str::<StrictPacket>(wrong_type).unwrap_err();
    out.push(BoundaryCase {
        name: "wrong type (string for u64)",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    let unknown_field = r#"{"version":1,"count":2,"smuggled":true}"#;
    let err = serde_json::from_str::<StrictPacket>(unknown_field).unwrap_err();
    out.push(BoundaryCase {
        name: "unknown field (deny_unknown_fields)",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    let u64_overflow = r#"{"version":1,"count":18446744073709551616}"#;
    let err = serde_json::from_str::<StrictPacket>(u64_overflow).unwrap_err();
    out.push(BoundaryCase {
        name: "integer overflow (u64::MAX + 1)",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    let dup_in_flatten = r#"{"id":1,"service":"api","service":"shadow","region":"cn","retries":1,"note":"x"}"#;
    let err = serde_json::from_str::<FlattenedRecord>(dup_in_flatten).unwrap_err();
    out.push(BoundaryCase {
        name: "duplicate key in flattened struct",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let err = serde_json::from_str::<serde_json::Value>(&deep).unwrap_err();
    out.push(BoundaryCase {
        name: "deep nesting (200 levels)",
        layer: classify(&err),
        category: err.classify(),
        message: err.to_string(),
    });

    out
}
