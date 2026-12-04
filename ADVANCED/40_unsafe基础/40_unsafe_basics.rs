// 第 40 课示例：unsafe Rust 基础——裸指针、unsafe fn 与安全抽象
//
// 结构：① 原理验证 —— 裸指针读写、unsafe fn + 安全包装
//       ② 语法演示 —— NonNull、MaybeUninit、union、unsafe trait
//       ③ 应用实战 —— 用 UnsafeCell 封装一个安全的 CellLike，以及原子 static
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 40_unsafe_basics.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！
//
// 注意：本文件的 unsafe 块都附 SAFETY 说明；示例只做有明确前置条件的操作。

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};

/// # Safety
///
/// `ptr` 必须非空、对齐，并指向一个已初始化的 `i32`。
unsafe fn read_raw(ptr: *const i32) -> i32 {
    // SAFETY: 调用者保证指针有效
    unsafe { *ptr }
}

/// 安全包装：先检查空指针，再调用 unsafe fn。
fn read_checked(ptr: *const i32) -> Option<i32> {
    if ptr.is_null() {
        None
    } else {
        // SAFETY: 非空；调用方传入的是有效引用
        Some(unsafe { read_raw(ptr) })
    }
}

// 用 UnsafeCell 实现一个最小的 Cell<T>（仅 T: Copy，单线程）
struct CellLike<T> {
    value: UnsafeCell<T>,
}

impl<T: Copy> CellLike<T> {
    fn new(value: T) -> Self {
        CellLike {
            value: UnsafeCell::new(value),
        }
    }

    fn get(&self) -> T {
        // SAFETY: T: Copy，读取不会产生别名引用；类型不实现 Sync，不能跨线程共享
        unsafe { *self.value.get() }
    }

    fn set(&self, value: T) {
        // SAFETY: 同上，单线程内独占访问
        unsafe { *self.value.get() = value; }
    }
}

union Bits {
    integer: u32,
    float: f32,
}

unsafe trait Trusted {}

struct Marker;

unsafe impl Trusted for Marker {}

fn require_trusted<T: Trusted>(_: T) {}

static REQUESTS: AtomicUsize = AtomicUsize::new(0);

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 裸指针读取：从引用创建，解引用需要 unsafe
    let value = 42;
    let ptr = &value as *const i32;
    // SAFETY: ptr 指向仍然存活的 value
    let read = unsafe { *ptr };
    println!("raw_read={}", read);
    // 预测：raw_read=42

    // 1.2 裸指针写入：通过 *mut 修改栈上的值
    let mut value = 42;
    let ptr = &mut value as *mut i32;
    // SAFETY: ptr 指向仍然存活的 value，且没有其他引用同时使用
    unsafe { *ptr += 1; }
    println!("raw_write={}", value);
    // 预测：raw_write=43

    println!("===== 2. SYNTAX =====");

    // 2.1 unsafe fn + 安全包装：空指针返回 None
    let value = 42;
    let ptr = &value as *const i32;
    println!("safe_wrapper={:?}", read_checked(ptr));
    // 预测：safe_wrapper=Some(42)

    // 2.2 NonNull：非空指针包装
    let mut value = 7;
    let ptr = NonNull::from(&mut value);
    // SAFETY: ptr 由有效引用创建，仍然有效
    let read = unsafe { ptr.as_ref() };
    println!("non_null={}", *read);
    // 预测：non_null=7

    // 2.3 MaybeUninit：先写入，再 assume_init
    let mut slot = MaybeUninit::<i32>::uninit();
    slot.write(99);
    // SAFETY: 上面已经写入，i32 不需要 Drop
    let value = unsafe { slot.assume_init() };
    println!("maybe_uninit={}", value);
    // 预测：maybe_uninit=99

    // 2.4 union：读取非活跃字段需要 unsafe，位模式必须有效
    let bits = Bits { integer: 0x3f80_0000 };
    // SAFETY: 0x3f800000 是合法 f32（1.0）
    let float = unsafe { bits.float };
    println!("union={}", float);
    // 预测：union=1

    // 2.5 unsafe trait：手写实现承担安全契约（这里只演示语法）
    require_trusted(Marker);
    println!("marker=true");
    // 预测：marker=true

    println!("===== 3. APPLICATION =====");

    // 3.1 安全抽象：对外只暴露 safe 的 get/set
    let cell = CellLike::new(10);
    cell.set(cell.get() + 1);
    println!("cell_like={}", cell.get());
    // 预测：cell_like=11

    // 3.2 用原子 static 代替 static mut
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    println!("atomic={}", REQUESTS.load(Ordering::Relaxed));
    // 预测：atomic=1
}
