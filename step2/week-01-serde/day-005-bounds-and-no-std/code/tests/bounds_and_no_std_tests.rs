use core::marker::PhantomData;
use w01_day005_bounds_and_no_std::no_std_core::{
    FixedBufSerializer, NoStdError, SensorSample, SliceDeserializer,
};

#[test]
fn no_std_fixed_buffer_round_trip_and_overflow() {
    let sample = SensorSample {
        sensor_id: 0x1234,
        reading_mv: -1200,
        ok: true,
    };
    let (buf, len) = FixedBufSerializer::<16>::encode(&sample).unwrap();
    assert_eq!(len, 7);
    let decoded: SensorSample = SliceDeserializer::decode(&buf[..len]).unwrap();
    assert_eq!(decoded, sample);

    // 容量不足时返回 BufferFull，绝不 panic。
    let err = FixedBufSerializer::<4>::encode(&sample).unwrap_err();
    assert_eq!(err, NoStdError::BufferFull);

    // 输入被截断时返回 UnexpectedEof。
    let eof = SliceDeserializer::decode::<SensorSample>(&buf[..3]).unwrap_err();
    assert_eq!(eof, NoStdError::UnexpectedEof);
}

#[cfg(feature = "std")]
#[test]
fn remote_derive_transparent_and_generic_bounds() {
    use w01_day005_bounds_and_no_std::remote_and_transparent::{
        ForeignDuration, GenericBox, JobTiming, MarkerBox, OpaqueMarker, TransparentTagged, UserId,
    };

    let timing = JobTiming {
        name: "sync".into(),
        timeout: ForeignDuration { secs: 10, nanos: 5 },
        splits: vec![ForeignDuration { secs: 1, nanos: 0 }],
    };
    let json = serde_json::to_string(&timing).unwrap();
    let parsed: JobTiming = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, timing);

    // transparent 与底层类型 JSON 完全一致。
    assert_eq!(serde_json::to_string(&UserId(7)).unwrap(), "7");
    let tagged: TransparentTagged<GenericBox<u32>> = serde_json::from_str("42").unwrap();
    assert_eq!(tagged.local_tag, 0);
    assert_eq!(tagged.inner, GenericBox(42));

    let m = MarkerBox::<OpaqueMarker> {
        id: 8,
        _marker: PhantomData,
    };
    let m_json = serde_json::to_string(&m).unwrap();
    assert_eq!(m_json, r#"{"id":8}"#);
    assert_eq!(serde_json::from_str::<MarkerBox<OpaqueMarker>>(&m_json).unwrap(), m);
}
