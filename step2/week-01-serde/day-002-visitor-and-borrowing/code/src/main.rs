use serde::de::DeserializeSeed;
use std::borrow::Cow;
use w01_day002_visitor_and_borrowing::errors::{probe_from_reader, probe_from_str};
use w01_day002_visitor_and_borrowing::visitors::{
    AnyToStrSeed, BorrowedCow, DefaultCow, PrefixSeed,
};

fn main() {
    let inputs = [
        ("plain unescaped", r#""hello serde""#),
        ("escaped newline", r#""hello\nserde""#),
        ("wrong type (u64)", "12345"),
    ];

    for (title, input) in inputs {
        println!("=== {title}: {input} ===");
        for outcome in probe_from_str(title, input) {
            println!(
                "  {:<14} calls={:?} -> {}",
                outcome.label, outcome.calls, outcome.result
            );
        }
    }

    println!("=== from_reader (plain unescaped) ===");
    let (str_res, cow_is_borrowed) = probe_from_reader(br#""hello serde""#);
    println!("  &str result       : {str_res:?}");
    println!("  Cow is_borrowed?  : {cow_is_borrowed:?}");

    let raw = r#"{"text":"zero-copy"}"#;
    let default_cow: DefaultCow<'_> = serde_json::from_str(raw).unwrap();
    let borrowed_cow: BorrowedCow<'_> = serde_json::from_str(raw).unwrap();
    println!(
        "DefaultCow borrowed? {} | BorrowedCow borrowed? {}",
        matches!(default_cow.text, Cow::Borrowed(_)),
        matches!(borrowed_cow.text, Cow::Borrowed(_))
    );

    let mut de = serde_json::Deserializer::from_str(r#""orders""#);
    let prefixed = PrefixSeed { prefix: "svc:" }.deserialize(&mut de).unwrap();
    println!("PrefixSeed output: {prefixed}");

    let mut any_log = Vec::new();
    let mut de_any = serde_json::Deserializer::from_str("42");
    let any_res = AnyToStrSeed { log: &mut any_log }.deserialize(&mut de_any);
    println!("AnyToStrSeed(42) : calls={any_log:?} -> {any_res:?}");
}
