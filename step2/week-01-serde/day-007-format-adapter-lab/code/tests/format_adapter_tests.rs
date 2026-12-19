use std::borrow::Cow;
use w01_day007_format_adapter_lab::de::WireDeserializer;
use w01_day007_format_adapter_lab::domain::{Envelope, Payload};
use w01_day007_format_adapter_lab::error::WireErrorKind;
use w01_day007_format_adapter_lab::ser::WireSerializer;
use w01_day007_format_adapter_lab::wire::{BugMode, first_divergence};

#[test]
fn round_trip_covers_all_variants_option_and_zero_copy_borrowing() {
    let cases = [
        Envelope {
            id: 1,
            topic: "sys.ping",
            reply_to: None,
            payload: Payload::Ping,
            tags: vec![],
        },
        Envelope {
            id: 2,
            topic: "bin.blob",
            reply_to: Some("ack"),
            payload: Payload::Raw(&[0xDE, 0xAD, 0xBE, 0xEF]),
            tags: vec!["raw"],
        },
        Envelope {
            id: 3,
            topic: "metrics.cpu",
            reply_to: None,
            payload: Payload::Metric("core0", 0.75),
            tags: vec!["node-1", "prod"],
        },
        Envelope {
            id: 999,
            topic: "alerts.http",
            reply_to: Some("oncall"),
            payload: Payload::Alert {
                code: 502,
                message: Cow::Borrowed("bad gateway"),
            },
            tags: vec!["sev1"],
        },
    ];

    for packet in cases {
        let (wire, ser_trace) = WireSerializer::to_bytes_with_trace(&packet, BugMode::None).unwrap();
        let (decoded, de_trace): (Envelope<'_>, _) =
            WireDeserializer::from_bytes_with_trace(&wire, BugMode::None).unwrap();
        assert_eq!(decoded, packet);
        assert!(first_divergence(&ser_trace, &de_trace).is_none());

        // 验证 topic 确实零拷贝借用自 `wire`。
        let start = wire.as_ptr() as usize;
        let end = start + wire.len();
        let topic_ptr = decoded.topic.as_ptr() as usize;
        assert!(topic_ptr >= start && topic_ptr < end);

        if let Payload::Alert { message, .. } = &decoded.payload {
            assert!(matches!(message, Cow::Borrowed(_)));
            let msg_ptr = message.as_ptr() as usize;
            assert!(msg_ptr >= start && msg_ptr < end);
        }
    }
}

#[test]
fn injected_option_tag_bug_is_localized_by_trace_and_error() {
    let packet = Envelope {
        id: 10,
        topic: "ok",
        reply_to: None,
        payload: Payload::Ping,
        tags: vec![],
    };

    let (_, good_trace) = WireSerializer::to_bytes_with_trace(&packet, BugMode::None).unwrap();
    let (bad_wire, bad_trace) =
        WireSerializer::to_bytes_with_trace(&packet, BugMode::InvertedOptionTag).unwrap();

    let (idx, good_entry, bad_entry) = first_divergence(&good_trace, &bad_trace).unwrap();
    assert_eq!(good_entry.unwrap().event, "option(tag=0)");
    assert_eq!(bad_entry.unwrap().event, "option(tag=1)");
    assert_eq!(idx, 3); // tuple(len=5), u64(10), str(len=2), option(...)

    // 反序列化把 None 误认为 Some，继续读取后续字节后报 UnexpectedEof / InvalidUtf8。
    assert!(WireDeserializer::from_bytes::<Envelope<'_>>(&bad_wire).is_err());
}

#[test]
fn corrupted_wire_inputs_report_offset_and_error_kind() {
    let packet = Envelope {
        id: 5,
        topic: "t",
        reply_to: None,
        payload: Payload::Ping,
        tags: vec![],
    };
    let mut wire = WireSerializer::to_bytes(&packet).unwrap();

    // 1. Bad magic
    let mut bad_magic = wire.clone();
    bad_magic[0] = b'X';
    let err = WireDeserializer::from_bytes::<Envelope<'_>>(&bad_magic).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::BadMagic);
    assert_eq!(err.at, 0);

    // 2. Unsupported version
    let mut bad_ver = wire.clone();
    bad_ver[2] = 99;
    let err = WireDeserializer::from_bytes::<Envelope<'_>>(&bad_ver).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::UnsupportedVersion(99));
    assert_eq!(err.at, 2);

    // 3. Truncated EOF
    let err = WireDeserializer::from_bytes::<Envelope<'_>>(&wire[..wire.len() - 1]).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::UnexpectedEof);

    // 4. Trailing bytes (normal catches it; SkipTrailingCheck silently ignores it)
    wire.push(0xFF);
    let err = WireDeserializer::from_bytes::<Envelope<'_>>(&wire).unwrap_err();
    assert_eq!(err.kind, WireErrorKind::TrailingBytes(1));

    let (ignored, _) =
        WireDeserializer::from_bytes_with_trace::<Envelope<'_>>(&wire, BugMode::SkipTrailingCheck)
            .unwrap();
    assert_eq!(ignored, packet);
}
