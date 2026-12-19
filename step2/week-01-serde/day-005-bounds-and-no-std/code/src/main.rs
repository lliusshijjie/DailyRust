use core::marker::PhantomData;
use w01_day005_bounds_and_no_std::no_std_core::{
    FixedBufSerializer, SensorSample, SliceDeserializer,
};
use w01_day005_bounds_and_no_std::remote_and_transparent::{
    ForeignDuration, GenericBox, JobTiming, MarkerBox, OpaqueMarker, TransparentTagged, UserId,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 1. 纯 no_std serde_core 定长缓冲往返
    let sample = SensorSample {
        sensor_id: 17,
        reading_mv: -245,
        ok: true,
    };
    let (buf, len) = FixedBufSerializer::<16>::encode(&sample)?;
    let decoded: SensorSample = SliceDeserializer::decode(&buf[..len])?;
    assert_eq!(sample, decoded);
    println!("no_std encoded bytes ({len}): {:02x?}", &buf[..len]);

    // 2. 远程派生 + Vec 适配器
    let timing = JobTiming {
        name: "backup".into(),
        timeout: ForeignDuration { secs: 30, nanos: 0 },
        splits: vec![
            ForeignDuration { secs: 5, nanos: 10 },
            ForeignDuration { secs: 12, nanos: 500 },
        ],
    };
    println!("remote derive json: {}", serde_json::to_string(&timing)?);

    // 3. transparent 与泛型 bound
    let uid = UserId(42);
    let tagged = TransparentTagged {
        local_tag: 9,
        inner: GenericBox("hello".to_string()),
    };
    let marker = MarkerBox::<OpaqueMarker> {
        id: 100,
        _marker: PhantomData,
    };
    println!("UserId JSON          : {}", serde_json::to_string(&uid)?);
    println!("TransparentTagged    : {}", serde_json::to_string(&tagged)?);
    println!("MarkerBox<Opaque>    : {}", serde_json::to_string(&marker)?);
    Ok(())
}
