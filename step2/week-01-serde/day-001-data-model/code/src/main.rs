use w01_day001_data_model::length_prefix::{LengthPrefixDeserializer, LengthPrefixSerializer};
use w01_day001_data_model::model::{Order, OrderState, sample_order};
use w01_day001_data_model::trace_ser::TraceSerializer;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cases = [
        ("Pending + None", OrderState::Pending, None),
        ("Paid + Some", OrderState::Paid(19900), Some("rush")),
        (
            "Routed(tuple)",
            OrderState::Routed("sh-east".into(), 3),
            Some("fragile"),
        ),
        (
            "Cancelled(struct)",
            OrderState::Cancelled {
                code: 409,
                reason: "out of stock".into(),
            },
            None,
        ),
    ];

    for (label, state, note) in cases {
        let order = sample_order(state, note);
        let trace = TraceSerializer::record(&order)?;
        let json = serde_json::to_string(&order)?;
        let binary = LengthPrefixSerializer::to_bytes(&order)?;
        let decoded_json: Order = serde_json::from_str(&json)?;
        let decoded_bin: Order = LengthPrefixDeserializer::from_bytes(&binary)?;
        assert_eq!(order, decoded_json);
        assert_eq!(order, decoded_bin);

        println!("=== {label} ===");
        println!("trace events: {}", trace.len());
        println!("json bytes  : {} -> {json}", json.len());
        println!("binary bytes: {}", binary.len());
        if label == "Cancelled(struct)" {
            println!("--- full trace for struct variant ---");
            for (idx, event) in trace.iter().enumerate() {
                println!("  {idx:02}: {event}");
            }
        }
    }

    let order = sample_order(OrderState::Pending, None);
    let binary = LengthPrefixSerializer::to_bytes(&order)?;
    let any_res = LengthPrefixDeserializer::from_bytes::<serde_json::Value>(&binary);
    println!("deserialize_any on length-prefix: {any_res:?}");

    Ok(())
}
