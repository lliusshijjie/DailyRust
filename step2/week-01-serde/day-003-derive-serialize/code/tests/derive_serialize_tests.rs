use serde::Serialize;
use std::marker::PhantomData;
use w01_day003_derive_serialize::trace::{StructCall, StructTraceRecorder};
use w01_day003_derive_serialize::types::{
    AutoBounded, CustomBounded, DerivedConfig, Envelope, ManualConfig, NotSerializable,
    PhantomFixed,
};

fn assert_is_serialize<T: Serialize>() {}

#[test]
fn derive_and_manual_emit_identical_calls_when_token_is_some() {
    let derived = DerivedConfig {
        name: "svc".into(),
        retries: 2,
        token: Some("abc".into()),
        internal_secret: "secret".into(),
    };
    let manual = ManualConfig {
        name: "svc".into(),
        retries: 2,
        token: Some("abc".into()),
        internal_secret: "secret".into(),
    };

    let d_calls = StructTraceRecorder::record(&derived).unwrap();
    let m_calls = StructTraceRecorder::record(&manual).unwrap();
    assert_eq!(d_calls, m_calls);
    assert_eq!(
        d_calls[0],
        StructCall::Begin {
            name: "DerivedConfig",
            len: 3
        }
    );
    assert!(
        !d_calls
            .iter()
            .any(|c| matches!(c, StructCall::SerializeField { key: "internal_secret", .. }))
    );
}

#[test]
fn skip_serializing_if_updates_len_and_emits_skip_field() {
    let derived = DerivedConfig {
        name: "svc".into(),
        retries: 2,
        token: None,
        internal_secret: "secret".into(),
    };
    let manual = ManualConfig {
        name: "svc".into(),
        retries: 2,
        token: None,
        internal_secret: "secret".into(),
    };

    let d_calls = StructTraceRecorder::record(&derived).unwrap();
    let m_calls = StructTraceRecorder::record(&manual).unwrap();
    assert_eq!(d_calls, m_calls);
    assert_eq!(
        d_calls[0],
        StructCall::Begin {
            name: "DerivedConfig",
            len: 2
        }
    );
    assert!(d_calls.contains(&StructCall::SkipField { key: "token" }));
    assert_eq!(*d_calls.last().unwrap(), StructCall::End);
}

#[test]
fn bound_inference_and_overrides_work() {
    assert_is_serialize::<AutoBounded<u32>>();
    assert_is_serialize::<PhantomFixed<NotSerializable>>();
    assert_is_serialize::<CustomBounded<NotSerializable>>();
    assert_is_serialize::<Envelope<PhantomFixed<NotSerializable>>>();

    let fixed = PhantomFixed::<NotSerializable> {
        value: 99,
        marker: PhantomData,
    };
    assert_eq!(serde_json::to_string(&fixed).unwrap(), r#"{"value":99}"#);

    let custom = CustomBounded {
        id: 7,
        payload: NotSerializable,
    };
    assert_eq!(
        serde_json::to_string(&custom).unwrap(),
        r#"{"id":7,"payload":"marker-only"}"#
    );
}
