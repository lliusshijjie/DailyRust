use w01_day006_format_boundaries::boundaries::{BoundaryLayer, run_bad_input_suite};
use w01_day006_format_boundaries::models::{DirectRecord, FlattenedRecord};
use w01_day006_format_boundaries::probe::count_de_calls;

#[test]
fn flatten_switches_from_struct_to_map_and_deserialize_any() {
    let json = r#"{"id":1,"service":"edge","region":"cn","retries":2,"note":"payload"}"#;

    let (direct, d_stats) = count_de_calls::<DirectRecord>(json).unwrap();
    let (flat, f_stats) = count_de_calls::<FlattenedRecord>(json).unwrap();
    assert_eq!(direct.region, flat.extra.region);

    // 直接字段走 deserialize_struct + deserialize_identifier，不触发 deserialize_any。
    assert_eq!(d_stats.deserialize_struct, 1);
    assert_eq!(d_stats.deserialize_map, 0);
    assert_eq!(d_stats.deserialize_any, 0);
    assert_eq!(d_stats.deserialize_identifier, 5);

    // flatten 必须退回 deserialize_map，并对缓冲字段调用 deserialize_any。
    assert_eq!(f_stats.deserialize_struct, 0);
    assert_eq!(f_stats.deserialize_map, 1);
    assert!(f_stats.deserialize_any >= 1);
}

#[test]
fn direct_ignores_unknown_fields_without_buffering_values() {
    let json = r#"{"id":1,"service":"edge","region":"cn","retries":2,"note":"ok","unknown":{"nested":[1,2,3]}}"#;
    let (_, d_stats) = count_de_calls::<DirectRecord>(json).unwrap();
    assert_eq!(d_stats.deserialize_ignored_any, 1);
    assert_eq!(d_stats.deserialize_any, 0);
}

#[test]
fn bad_inputs_map_to_expected_format_or_data_layers() {
    let suite = run_bad_input_suite();
    let find = |name: &str| suite.iter().find(|c| c.name == name).unwrap();

    assert_eq!(find("trailing comma").layer, BoundaryLayer::FormatSyntax);
    assert_eq!(find("truncated EOF").layer, BoundaryLayer::FormatEof);
    assert_eq!(
        find("wrong type (string for u64)").layer,
        BoundaryLayer::DataModel
    );
    assert_eq!(
        find("unknown field (deny_unknown_fields)").layer,
        BoundaryLayer::DataModel
    );
    assert_eq!(
        find("duplicate key in flattened struct").layer,
        BoundaryLayer::DataModel
    );
    assert_eq!(
        find("deep nesting (200 levels)").layer,
        BoundaryLayer::FormatRecursionLimit
    );
}
