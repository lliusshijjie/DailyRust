use w01_day004_derive_enums::attributes::{FlattenedRecord, ServiceConfig};
use w01_day004_derive_enums::enums::{
    AdjacentEvent, AmbiguousUntagged, ExternalEvent, InternalEvent, Meta, UntaggedEvent,
};

#[test]
fn four_enum_representations_match_expected_json_shapes() {
    let ext = ExternalEvent::Code(404);
    assert_eq!(serde_json::to_string(&ext).unwrap(), r#"{"Code":404}"#);
    assert_eq!(serde_json::from_str::<ExternalEvent>(r#""Ping""#).unwrap(), ExternalEvent::Ping);

    let int = InternalEvent::Created {
        id: 5,
        name: "hi".into(),
    };
    assert_eq!(
        serde_json::to_string(&int).unwrap(),
        r#"{"type":"Created","id":5,"name":"hi"}"#
    );
    let int_meta = InternalEvent::WithMeta(Meta {
        trace_id: "x".into(),
    });
    assert_eq!(
        serde_json::to_string(&int_meta).unwrap(),
        r#"{"type":"WithMeta","trace_id":"x"}"#
    );
    assert!(serde_json::from_str::<InternalEvent>(r#"{"id":5,"name":"hi"}"#).is_err());

    let adj = AdjacentEvent::Pair("us".into(), 9);
    assert_eq!(
        serde_json::to_string(&adj).unwrap(),
        r#"{"kind":"Pair","payload":["us",9]}"#
    );
    assert_eq!(
        serde_json::to_string(&AdjacentEvent::Ping).unwrap(),
        r#"{"kind":"Ping"}"#
    );
    assert!(serde_json::from_str::<AdjacentEvent>(r#"{"kind":"Code"}"#).is_err());

    assert_eq!(
        serde_json::from_str::<UntaggedEvent>("200").unwrap(),
        UntaggedEvent::Code(200)
    );
    assert_eq!(
        serde_json::from_str::<UntaggedEvent>(r#"{"id":1}"#).unwrap(),
        UntaggedEvent::Fallback { id: 1 }
    );
    assert_eq!(
        serde_json::from_str::<AmbiguousUntagged>(r#"{"id":1}"#).unwrap(),
        AmbiguousUntagged::First { id: 1 }
    );
}

#[test]
fn attributes_rename_default_skip_and_flatten_behave_as_expected() {
    let raw = r#"{"service_name":"auth","bootstrapSecret":"top-secret"}"#;
    let mut cfg: ServiceConfig = serde_json::from_str(raw).unwrap();
    assert_eq!(cfg.service_name, "auth");
    assert_eq!(cfg.max_retries, 3);
    assert!(!cfg.enabled);
    assert_eq!(cfg.bootstrap_secret.as_deref(), Some("top-secret"));
    assert_eq!(cfg.runtime_token, "");

    cfg.runtime_token = "live".into();
    cfg.computed_digest = "sha256:abc".into();
    let encoded = serde_json::to_string(&cfg).unwrap();
    assert!(encoded.contains(r#""svcName":"auth""#));
    assert!(encoded.contains(r#""computedDigest":"sha256:abc""#));
    assert!(!encoded.contains("runtimeToken"));
    assert!(!encoded.contains("bootstrapSecret"));

    // deny_unknown_fields 应拒绝未知字段
    assert!(serde_json::from_str::<ServiceConfig>(r#"{"svcName":"auth","boom":1}"#).is_err());

    // flatten 平铺并捕获额外字段
    let flat_raw = r#"{"id":7,"team":"infra","oncall":"bob","zone":"ap-1"}"#;
    let flat: FlattenedRecord = serde_json::from_str(flat_raw).unwrap();
    assert_eq!(flat.owner.team, "infra");
    assert_eq!(flat.extra.get("zone").and_then(|v| v.as_str()), Some("ap-1"));
    assert!(serde_json::from_str::<FlattenedRecord>(r#"{"id":7,"team":"infra"}"#).is_err());
}
