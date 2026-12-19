use serde::de::DeserializeSeed;
use std::borrow::Cow;
use w01_day002_visitor_and_borrowing::errors::{probe_from_reader, probe_from_str};
use w01_day002_visitor_and_borrowing::visitors::{
    AnyToStrSeed, BorrowedCow, BorrowedRef, DefaultCow, PrefixSeed, VisitorCall,
};

#[test]
fn unescaped_slice_borrows_for_str_and_cow() {
    let [o_str, o_string, o_cow] = probe_from_str("plain", r#""hello""#);
    assert!(o_str.is_ok && o_str.is_borrowed);
    assert_eq!(o_str.calls, vec![VisitorCall::VisitBorrowedStr("hello".into())]);

    assert!(o_string.is_ok && !o_string.is_borrowed);
    assert_eq!(
        o_string.calls,
        vec![VisitorCall::VisitBorrowedStr("hello".into())]
    );

    assert!(o_cow.is_ok && o_cow.is_borrowed);
    assert_eq!(o_cow.calls, vec![VisitorCall::VisitBorrowedStr("hello".into())]);
}

#[test]
fn escaped_json_rejects_borrowed_str_but_cow_falls_back_to_owned() {
    let [o_str, o_string, o_cow] = probe_from_str("escaped", r#""hello\nworld""#);
    assert!(!o_str.is_ok);
    assert_eq!(
        o_str.calls,
        vec![VisitorCall::VisitStr("hello\nworld".into())]
    );

    assert!(o_string.is_ok);
    assert_eq!(
        o_string.calls,
        vec![VisitorCall::VisitStr("hello\nworld".into())]
    );

    assert!(o_cow.is_ok && !o_cow.is_borrowed);
    assert_eq!(
        o_cow.calls,
        vec![VisitorCall::VisitStr("hello\nworld".into())]
    );
}

#[test]
fn wrong_type_behavior_differs_between_deserialize_str_and_deserialize_any() {
    // deserialize_str 在 serde_json 内看到数字首字节就会直接拒绝，不会调用 Visitor::visit_u64。
    let outcomes = probe_from_str("number", "42");
    for outcome in outcomes {
        assert!(!outcome.is_ok);
        assert!(outcome.calls.is_empty());
    }

    // deserialize_any 会按输入实际类型分派，因此确实命中 visit_u64(42)。
    let mut log = Vec::new();
    let mut de = serde_json::Deserializer::from_str("42");
    let res = serde::de::DeserializeSeed::deserialize(AnyToStrSeed { log: &mut log }, &mut de);
    assert!(res.is_err());
    assert_eq!(log, vec![VisitorCall::VisitU64(42)]);
}

#[test]
fn from_reader_prevents_borrowing_even_without_escapes() {
    let (str_res, cow_is_borrowed) = probe_from_reader(br#""plain""#);
    assert!(str_res.is_err());
    assert_eq!(cow_is_borrowed, Ok(false));
}

#[test]
fn default_cow_allocates_unless_serde_borrow_attribute_is_present() {
    let raw = r#"{"text":"zero-copy"}"#;
    let default_cow: DefaultCow<'_> = serde_json::from_str(raw).unwrap();
    let borrowed_cow: BorrowedCow<'_> = serde_json::from_str(raw).unwrap();
    let borrowed_ref: BorrowedRef<'_> = serde_json::from_str(raw).unwrap();

    assert!(matches!(default_cow.text, Cow::Owned(_)));
    assert!(matches!(borrowed_cow.text, Cow::Borrowed(_)));

    // 指针相等证明 `&str` 直接指向原始输入缓冲区。
    let raw_start = raw.as_ptr() as usize;
    let raw_end = raw_start + raw.len();
    let ref_ptr = borrowed_ref.text.as_ptr() as usize;
    assert!(ref_ptr >= raw_start && ref_ptr < raw_end);
}

#[test]
fn prefix_seed_injects_external_context() {
    let mut de = serde_json::Deserializer::from_str(r#""items""#);
    let out = PrefixSeed { prefix: "api/v1/" }.deserialize(&mut de).unwrap();
    assert_eq!(out, "api/v1/items");
}
