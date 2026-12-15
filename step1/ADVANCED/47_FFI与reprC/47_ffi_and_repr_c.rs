// 第 47 课示例：FFI 与 #[repr(C)]
//
// 结构：① 原理验证 —— repr(C) 布局/offset、repr(transparent)、enum repr
//       ② 语法演示 —— extern "C" 回调、#[unsafe(no_mangle)] 导出、CString/CStr
//       ③ 应用实战 —— Box 裸指针所有权往返、可空函数指针
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 47_ffi_and_repr_c.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！
//
// 说明：示例不链接外部 C 库，只定义/调用 Rust 侧的 extern "C" 函数；
// 真实 C 互操作见课件（extern 块、bindgen/cbindgen、link）。

use std::ffi::{CStr, CString};
use std::mem::{offset_of, size_of};

// C 布局：字段顺序/偏移固定
#[repr(C)]
struct PointC {
    x: u8,
    y: u64,
    z: u8,
}

// transparent：ABI 与内部 u64 相同
#[repr(transparent)]
struct Handle(u64);

// 枚举的 repr 决定大小
#[repr(u8)]
enum SmallEnum {
    A = 0,
    B = 1,
}

#[repr(C)]
enum CEnum {
    A,
    B,
}

// 函数指针必须写清 ABI
type Callback = extern "C" fn(i32) -> i32;

extern "C" fn double(value: i32) -> i32 {
    value * 2
}

// edition 2024：no_mangle 是 unsafe attribute
#[unsafe(no_mangle)]
pub extern "C" fn rust_add(left: i32, right: i32) -> i32 {
    left + right
}

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 repr(C)：字段偏移与 padding
    let point = PointC {
        x: 1,
        y: 2,
        z: 3,
    };
    println!(
        "repr_c={} offsets={},{},{}",
        size_of::<PointC>(),
        offset_of!(PointC, x),
        offset_of!(PointC, y),
        offset_of!(PointC, z)
    );
    // 预测：repr_c=24 offsets=0,8,16

    // 1.2 repr(transparent)：与内部字段同布局
    let handle = Handle(9);
    println!("transparent={}", size_of::<Handle>());
    // 预测：transparent=8
    let _ = (point.x, point.y, point.z, handle.0);

    // 1.3 enum repr：u8 是 1 字节，C enum 是 int（4 字节）
    let _enums = (SmallEnum::A, SmallEnum::B, CEnum::A, CEnum::B);
    println!(
        "enum_u8={} enum_c={}",
        size_of::<SmallEnum>(),
        size_of::<CEnum>()
    );
    // 预测：enum_u8=1 enum_c=4

    println!("===== 2. SYNTAX =====");

    // 2.1 extern "C" 函数指针
    let callback: Callback = double;
    println!("callback={}", callback(21));
    // 预测：callback=42

    // 2.2 导出 C ABI 符号（Rust 内部直接调用同样可行）
    println!("no_mangle={}", rust_add(20, 22));
    // 预测：no_mangle=42

    // 2.3 CString / CStr：NUL 结尾字符串
    let c_string = CString::new("hello").expect("no interior NUL");
    let pointer = c_string.as_ptr();
    // SAFETY: pointer 来自存活的 CString，NUL 结尾且未被修改
    let borrowed = unsafe { CStr::from_ptr(pointer) };
    println!("cstring={}", borrowed.to_str().unwrap());
    // 预测：cstring=hello

    println!("===== 3. APPLICATION =====");

    // 3.1 Box 所有权跨边界往返：into_raw -> from_raw
    let boxed = Box::new(7);
    let raw = Box::into_raw(boxed);
    // SAFETY: raw 来自 Box::into_raw，且只 from_raw 一次
    let recovered = unsafe { Box::from_raw(raw) };
    println!("box_roundtrip={}", *recovered);
    // 预测：box_roundtrip=7

    // 3.2 可空函数指针：Option<extern "C" fn> 利用 niche，不额外占空间
    println!(
        "nullable_fn={}",
        size_of::<Option<Callback>>() == size_of::<Callback>()
    );
    // 预测：nullable_fn=true
}
