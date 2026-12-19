use std::borrow::Cow;
use w01_day007_format_adapter_lab::de::WireDeserializer;
use w01_day007_format_adapter_lab::domain::{Envelope, Payload};
use w01_day007_format_adapter_lab::ser::WireSerializer;
use w01_day007_format_adapter_lab::wire::{BugMode, first_divergence};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let packet = Envelope {
        id: 1024,
        topic: "payments.settled",
        reply_to: Some("billing.ack"),
        payload: Payload::Alert {
            code: 503,
            message: Cow::Borrowed("upstream slow"),
        },
        tags: vec!["prod", "v1"],
    };

    // 1. 正常往返与零拷贝验证
    let (wire, ser_trace) = WireSerializer::to_bytes_with_trace(&packet, BugMode::None)?;
    let (decoded, de_trace): (Envelope<'_>, _) =
        WireDeserializer::from_bytes_with_trace(&wire, BugMode::None)?;
    assert_eq!(packet, decoded);
    assert!(first_divergence(&ser_trace, &de_trace).is_none());

    let wire_range = wire.as_ptr() as usize..wire.as_ptr() as usize + wire.len();
    let topic_borrowed = wire_range.contains(&(decoded.topic.as_ptr() as usize));
    let msg_borrowed = match &decoded.payload {
        Payload::Alert {
            message: Cow::Borrowed(s),
            ..
        } => wire_range.contains(&(s.as_ptr() as usize)),
        _ => false,
    };

    println!("=== clean round-trip ===");
    println!("wire bytes ({} B): {:02x?}", wire.len(), wire);
    println!("topic zero-copy? {topic_borrowed} | alert.message zero-copy? {msg_borrowed}");
    println!("trace entries ({}):", ser_trace.len());
    for entry in &ser_trace {
        println!("  @{:02}: {}", entry.offset, entry.event);
    }

    // 2. 注入 Option tag 反转 bug，用轨迹与错误定位失败点
    println!("\n=== injected bug: InvertedOptionTag ===");
    let (bad_wire, bad_ser_trace) =
        WireSerializer::to_bytes_with_trace(&packet, BugMode::InvertedOptionTag)?;
    match WireDeserializer::from_bytes_with_trace::<Envelope<'_>>(&bad_wire, BugMode::None) {
        Ok(val) => println!("unexpected success: {val:?}"),
        Err(err) => println!("round-trip failed as expected: {err}"),
    }
    let _ = bad_ser_trace;

    // 对 Option::None 场景展示首个轨迹分叉点
    let none_packet = Envelope {
        id: 1,
        topic: "health",
        reply_to: None,
        payload: Payload::Ping,
        tags: vec![],
    };
    let (good_none, good_ser) = WireSerializer::to_bytes_with_trace(&none_packet, BugMode::None)?;
    let (bad_none, bad_ser) =
        WireSerializer::to_bytes_with_trace(&none_packet, BugMode::InvertedOptionTag)?;
    let (_, good_de): (Envelope<'_>, _) =
        WireDeserializer::from_bytes_with_trace(&good_none, BugMode::None)?;
    let bad_de_res =
        WireDeserializer::from_bytes_with_trace::<Envelope<'_>>(&bad_none, BugMode::None);
    println!(
        "none packet divergence (buggy ser vs clean ser): {:?}",
        first_divergence(&good_ser, &bad_ser)
    );
    println!("none packet clean de trace len: {}", good_de.len());
    println!("none packet buggy decode result: {bad_de_res:?}");

    Ok(())
}
