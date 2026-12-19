use std::marker::PhantomData;
use w01_day003_derive_serialize::trace::StructTraceRecorder;
use w01_day003_derive_serialize::types::{
    AutoBounded, CustomBounded, DerivedConfig, Envelope, ManualConfig, NotSerializable,
    PhantomFixed,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for token in [Some("tok-123".to_string()), None] {
        let derived = DerivedConfig {
            name: "gateway".into(),
            retries: 3,
            token: token.clone(),
            internal_secret: "never-leak".into(),
        };
        let manual = ManualConfig {
            name: "gateway".into(),
            retries: 3,
            token,
            internal_secret: "never-leak".into(),
        };

        let d_calls = StructTraceRecorder::record(&derived)?;
        let m_calls = StructTraceRecorder::record(&manual)?;
        assert_eq!(d_calls, m_calls);

        println!("=== token={:?} ===", derived.token);
        for call in &d_calls {
            println!("  {call:?}");
        }
        println!("  json: {}", serde_json::to_string(&derived)?);
    }

    // `AutoBounded<u32>` 可以通过编译；但 `AutoBounded<NotSerializable>` 不能满足 Serialize。
    let auto_ok = AutoBounded::<u32> {
        value: 7,
        marker: PhantomData,
    };
    let phantom_fixed = PhantomFixed::<NotSerializable> {
        value: 9,
        marker: PhantomData,
    };
    let custom_bound = CustomBounded {
        id: 1,
        payload: NotSerializable,
    };
    let env = Envelope {
        version: 2,
        body: &phantom_fixed,
    };

    println!("AutoBounded<u32>   : {}", serde_json::to_string(&auto_ok)?);
    println!(
        "PhantomFixed<NotSer>: {}",
        serde_json::to_string(&phantom_fixed)?
    );
    println!(
        "CustomBounded       : {}",
        serde_json::to_string(&custom_bound)?
    );
    println!("Envelope            : {}", serde_json::to_string(&env)?);
    Ok(())
}
