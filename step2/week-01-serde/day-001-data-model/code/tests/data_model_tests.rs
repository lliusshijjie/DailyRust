use w01_day001_data_model::length_prefix::{
    LengthPrefixDeserializer, LengthPrefixSerializer, LpError,
};
use w01_day001_data_model::model::{Order, OrderState, sample_order};
use w01_day001_data_model::trace_ser::{TraceEvent, TraceSerializer};

#[test]
fn trace_records_struct_newtype_option_and_all_enum_variants() {
    let cases = [
        (
            OrderState::Pending,
            None,
            TraceEvent::UnitVariant {
                name: "OrderState",
                variant_index: 0,
                variant: "Pending",
            },
            TraceEvent::None,
        ),
        (
            OrderState::Paid(500),
            Some("hi"),
            TraceEvent::NewtypeVariant {
                name: "OrderState",
                variant_index: 1,
                variant: "Paid",
            },
            TraceEvent::Some,
        ),
        (
            OrderState::Routed("hz".into(), 7),
            None,
            TraceEvent::TupleVariantStart {
                name: "OrderState",
                variant_index: 2,
                variant: "Routed",
                len: 2,
            },
            TraceEvent::None,
        ),
        (
            OrderState::Cancelled {
                code: 500,
                reason: "timeout".into(),
            },
            Some("retry"),
            TraceEvent::StructVariantStart {
                name: "OrderState",
                variant_index: 3,
                variant: "Cancelled",
                len: 2,
            },
            TraceEvent::Some,
        ),
    ];

    for (state, note, expected_variant, expected_option) in cases {
        let order = sample_order(state, note);
        let trace = TraceSerializer::record(&order).unwrap();
        assert_eq!(
            trace[0],
            TraceEvent::StructStart {
                name: "Order",
                len: 6
            }
        );
        assert!(trace.contains(&TraceEvent::NewtypeStruct("OrderId")));
        assert!(trace.contains(&TraceEvent::TupleStructStart {
            name: "GeoPoint",
            len: 2
        }));
        assert!(trace.contains(&expected_variant));
        assert!(trace.contains(&expected_option));
        assert_eq!(*trace.last().unwrap(), TraceEvent::StructEnd);
    }
}

#[test]
fn self_describing_and_length_prefix_round_trip() {
    let order = sample_order(
        OrderState::Cancelled {
            code: 409,
            reason: "conflict".into(),
        },
        Some("note"),
    );

    let json = serde_json::to_string(&order).unwrap();
    let binary = LengthPrefixSerializer::to_bytes(&order).unwrap();

    // 非自描述二进制格式省去字段名与变体名，体积应明显小于 JSON。
    assert!(binary.len() < json.len());
    assert_eq!(serde_json::from_str::<Order>(&json).unwrap(), order);
    assert_eq!(
        LengthPrefixDeserializer::from_bytes::<Order>(&binary).unwrap(),
        order
    );
}

#[test]
fn length_prefix_rejects_deserialize_any_and_trailing_bytes() {
    let order = sample_order(OrderState::Pending, None);
    let mut binary = LengthPrefixSerializer::to_bytes(&order).unwrap();

    let err = LengthPrefixDeserializer::from_bytes::<serde_json::Value>(&binary).unwrap_err();
    assert_eq!(err, LpError::NonSelfDescribing);

    binary.push(0xAA);
    let trailing = LengthPrefixDeserializer::from_bytes::<Order>(&binary).unwrap_err();
    assert_eq!(trailing, LpError::TrailingBytes(1));
}
