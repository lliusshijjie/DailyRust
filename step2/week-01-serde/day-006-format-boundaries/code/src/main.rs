use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use w01_day006_format_boundaries::boundaries::run_bad_input_suite;
use w01_day006_format_boundaries::models::{DirectRecord, FlattenedRecord};
use w01_day006_format_boundaries::probe::count_de_calls;

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn measure_allocs<T>(f: impl FnOnce() -> T) -> (T, usize, usize) {
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    ALLOC_BYTES.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);
    let value = f();
    TRACKING.store(false, Ordering::SeqCst);
    let count = ALLOC_COUNT.load(Ordering::SeqCst);
    let bytes = ALLOC_BYTES.load(Ordering::SeqCst);
    (value, count, bytes)
}

fn main() {
    let json = r#"{"id":42,"service":"gateway","region":"sh-east","retries":3,"note":"hot path"}"#;

    let (direct, d_stats) = count_de_calls::<DirectRecord>(json).unwrap();
    let (flat, f_stats) = count_de_calls::<FlattenedRecord>(json).unwrap();
    let (_, d_allocs, d_bytes) = measure_allocs(|| serde_json::from_str::<DirectRecord>(json).unwrap());
    let (_, f_allocs, f_bytes) = measure_allocs(|| serde_json::from_str::<FlattenedRecord>(json).unwrap());

    println!("=== direct vs flatten (same JSON input) ===");
    println!("DirectRecord   : stats={d_stats:?}");
    println!("                 allocs={d_allocs}, bytes={d_bytes}");
    println!("FlattenedRecord: stats={f_stats:?}");
    println!("                 allocs={f_allocs}, bytes={f_bytes}");
    assert_eq!(direct.id, flat.id);
    assert_eq!(direct.note, flat.extra.note);

    println!("\n=== untrusted input boundary suite ===");
    for case in run_bad_input_suite() {
        println!(
            "  {:<36} | {:?} ({:?}) -> {}",
            case.name, case.layer, case.category, case.message
        );
    }
}
