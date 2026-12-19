use crate::attributes::{FlattenedRecord, ServiceConfig};
use crate::enums::{AdjacentEvent, AmbiguousUntagged, ExternalEvent, InternalEvent, Meta, UntaggedEvent};

#[derive(Debug, Clone)]
pub struct MatrixRow {
    pub case: &'static str,
    pub input: String,
    pub ok: bool,
    pub detail: String,
}

pub fn run_matrix() -> Vec<MatrixRow> {
    let mut rows = Vec::new();

    // 1. 四种枚举表示的序列化对照
    let ext = ExternalEvent::Created {
        id: 1,
        name: "order".into(),
    };
    let ext_json = serde_json::to_string(&ext).unwrap();
    rows.push(MatrixRow {
        case: "external serialize",
        input: ext_json.clone(),
        ok: serde_json::from_str::<ExternalEvent>(&ext_json).is_ok(),
        detail: "round-trip ok".into(),
    });

    let int = InternalEvent::WithMeta(Meta {
        trace_id: "t-1".into(),
    });
    let int_json = serde_json::to_string(&int).unwrap();
    rows.push(MatrixRow {
        case: "internal serialize (newtype struct)",
        input: int_json.clone(),
        ok: serde_json::from_str::<InternalEvent>(&int_json).is_ok(),
        detail: "round-trip ok".into(),
    });

    let int_missing_tag = r#"{"id":1,"name":"order"}"#;
    let err = serde_json::from_str::<InternalEvent>(int_missing_tag).unwrap_err();
    rows.push(MatrixRow {
        case: "internal missing tag",
        input: int_missing_tag.into(),
        ok: false,
        detail: err.to_string(),
    });

    let adj = AdjacentEvent::Pair("eu".into(), 2);
    let adj_json = serde_json::to_string(&adj).unwrap();
    rows.push(MatrixRow {
        case: "adjacent tuple serialize",
        input: adj_json.clone(),
        ok: serde_json::from_str::<AdjacentEvent>(&adj_json).is_ok(),
        detail: "round-trip ok".into(),
    });

    let adj_bad = r#"{"kind":"Code"}"#;
    let err = serde_json::from_str::<AdjacentEvent>(adj_bad).unwrap_err();
    rows.push(MatrixRow {
        case: "adjacent missing content",
        input: adj_bad.into(),
        ok: false,
        detail: err.to_string(),
    });

    let untagged_created = r#"{"id":9,"name":"job"}"#;
    let parsed_u: UntaggedEvent = serde_json::from_str(untagged_created).unwrap();
    rows.push(MatrixRow {
        case: "untagged matched Created",
        input: untagged_created.into(),
        ok: true,
        detail: format!("{parsed_u:?}"),
    });

    let amb_input = r#"{"id":7}"#;
    let parsed_amb: AmbiguousUntagged = serde_json::from_str(amb_input).unwrap();
    rows.push(MatrixRow {
        case: "untagged order wins",
        input: amb_input.into(),
        ok: true,
        detail: format!("{parsed_amb:?}"),
    });

    // 2. 属性矩阵：rename / alias / default / skip / deny_unknown_fields / flatten
    let cfg_alias = r#"{"service_name":"billing","bootstrapSecret":"s3cr3t"}"#;
    let cfg: ServiceConfig = serde_json::from_str(cfg_alias).unwrap();
    rows.push(MatrixRow {
        case: "alias + default + skip_deserializing",
        input: cfg_alias.into(),
        ok: true,
        detail: format!(
            "name={} retries={} enabled={} secret={:?} digest={:?}",
            cfg.service_name, cfg.max_retries, cfg.enabled, cfg.bootstrap_secret, cfg.computed_digest
        ),
    });

    let cfg_unknown = r#"{"svcName":"billing","extraField":1}"#;
    let err = serde_json::from_str::<ServiceConfig>(cfg_unknown).unwrap_err();
    rows.push(MatrixRow {
        case: "deny_unknown_fields rejects extra",
        input: cfg_unknown.into(),
        ok: false,
        detail: err.to_string(),
    });

    let flat_ok = r#"{"id":10,"team":"core","oncall":"alice","region":"cn"}"#;
    let flat: FlattenedRecord = serde_json::from_str(flat_ok).unwrap();
    rows.push(MatrixRow {
        case: "flatten captures owner + extra",
        input: flat_ok.into(),
        ok: true,
        detail: format!("owner={:?} extra={:?}", flat.owner, flat.extra),
    });

    let flat_missing = r#"{"id":10,"team":"core"}"#;
    let err = serde_json::from_str::<FlattenedRecord>(flat_missing).unwrap_err();
    rows.push(MatrixRow {
        case: "flatten missing required field",
        input: flat_missing.into(),
        ok: false,
        detail: err.to_string(),
    });

    rows
}
