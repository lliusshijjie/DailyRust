use w02_day010_io_driver_readiness::tcp_readiness::{
    run_multi_chunk_roundtrip, run_readiness_lifecycle,
};

fn main() -> std::io::Result<()> {
    let report = run_readiness_lifecycle()?;
    println!("=== 1. TCP readiness lifecycle (payload={:?}) ===", report.payload);
    for (idx, event) in report.events.iter().enumerate() {
        println!("  {idx:02}: {event:?}");
    }

    let (raw_len, ext_len) = run_multi_chunk_roundtrip()?;
    println!("\n=== 2. 64 KiB loopback echo comparison ===");
    println!("  explicit ready()/try_read/try_write: {raw_len} bytes");
    println!("  AsyncReadExt/AsyncWriteExt         : {ext_len} bytes");
    Ok(())
}
