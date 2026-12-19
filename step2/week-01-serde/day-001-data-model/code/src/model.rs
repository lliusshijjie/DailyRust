use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Newtype struct：Serde 数据模型里是独立的 `newtype_struct`，
/// JSON 等自描述格式通常把它扁平化为内部值本身。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderId(pub u64);

/// Tuple struct：按位置编码，没有字段名。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint(pub f64, pub f64);

/// 枚举覆盖 Serde 数据模型里的全部四种变体形状。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OrderState {
    Pending,
    Paid(u64),
    Routed(String, u16),
    Cancelled { code: u16, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineItem {
    pub sku: String,
    pub qty: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub id: OrderId,
    pub note: Option<String>,
    pub location: GeoPoint,
    pub state: OrderState,
    pub items: Vec<LineItem>,
    pub labels: BTreeMap<String, String>,
}

pub fn sample_order(state: OrderState, note: Option<&str>) -> Order {
    let mut labels = BTreeMap::new();
    labels.insert("env".to_string(), "prod".to_string());
    labels.insert("tier".to_string(), "gold".to_string());

    Order {
        id: OrderId(42),
        note: note.map(str::to_string),
        location: GeoPoint(31.23, 121.47),
        state,
        items: vec![
            LineItem {
                sku: "RUST-BOOK".to_string(),
                qty: 2,
            },
            LineItem {
                sku: "CRAB-MUG".to_string(),
                qty: 1,
            },
        ],
        labels,
    }
}
