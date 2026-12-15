// 第 46 课示例：零成本抽象与性能
//
// 结构：① 原理验证 —— 迭代器 vs 循环、Option niche、NonZero
//       ② 语法演示 —— 静态/动态分发、Vec 预分配、Cow、black_box
//       ③ 应用实战 —— repr(C)/transparent/align 布局、enum 大小
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 46_zero_cost.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！
//
// 说明：示例不打印耗时（受机器/负载影响），只展示"等价结果 + 布局证据"。
// 真实性能对比请用 release + criterion（见课件）。

use std::borrow::Cow;
use std::hint::black_box;
use std::mem::size_of;
use std::num::NonZeroU32;

trait Compute {
    fn compute(&self, value: i32) -> i32;
}

struct AddOne;
struct Double;

impl Compute for AddOne {
    fn compute(&self, value: i32) -> i32 {
        value + 1
    }
}

impl Compute for Double {
    fn compute(&self, value: i32) -> i32 {
        value * 2
    }
}

fn run_generic<C: Compute>(compute: &C, value: i32) -> i32 {
    compute.compute(value)
}

fn run_dynamic(compute: &dyn Compute, value: i32) -> i32 {
    compute.compute(value)
}

fn normalize(input: &str) -> Cow<'_, str> {
    if input.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(input.to_ascii_lowercase())
    } else {
        Cow::Borrowed(input)
    }
}

#[repr(C)]
struct PaddedC {
    a: u8,
    b: u64,
    c: u8,
}

#[repr(transparent)]
struct Transparent(u64);

#[repr(align(64))]
struct Aligned(u8);

enum Small {
    A,
    B,
    C,
}

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 迭代器链与手写循环：结果相同，抽象不引入额外语义
    let data: Vec<u64> = (1..=1000).collect();
    let iterator_sum: u64 = data
        .iter()
        .copied()
        .filter(|value| value % 2 == 0)
        .sum();
    let mut loop_sum = 0u64;
    for value in &data {
        if value % 2 == 0 {
            loop_sum += *value;
        }
    }
    println!("iterator_sum={} loop_sum={}", iterator_sum, loop_sum);
    // 预测：iterator_sum=250500 loop_sum=250500

    // 1.2 niche 优化：Option<&T> 与 NonZero 不额外占空间；Option<u32> 会变大
    println!(
        "niche_ref={} nonzero={} option_u32_bigger={}",
        size_of::<Option<&u8>>() == size_of::<&u8>(),
        size_of::<Option<NonZeroU32>>() == size_of::<NonZeroU32>(),
        size_of::<Option<u32>>() > size_of::<u32>()
    );
    // 预测：niche_ref=true nonzero=true option_u32_bigger=true

    println!("===== 2. SYNTAX =====");

    // 2.1 静态分发（泛型单态化）vs 动态分发（vtable）
    println!(
        "generic={} dynamic={}",
        run_generic(&AddOne, 41),
        run_dynamic(&Double, 21)
    );
    // 预测：generic=42 dynamic=42

    // 2.2 预分配避免 Vec 扩容
    let mut values = Vec::with_capacity(10);
    values.extend(0..10);
    println!("capacity_ok={}", values.capacity() >= 10);
    // 预测：capacity_ok=true

    // 2.3 Cow：不修改时借用，修改时才分配
    let borrowed = normalize("hello");
    let owned = normalize("Hello");
    println!(
        "cow_borrowed={} cow_owned={}",
        matches!(borrowed, Cow::Borrowed(_)),
        matches!(owned, Cow::Owned(_))
    );
    // 预测：cow_borrowed=true cow_owned=true

    // 2.4 black_box：阻止编译器把基准输入当常量折叠
    println!("black_box={}", black_box(42));
    // 预测：black_box=42

    println!("===== 3. APPLICATION =====");

    // 3.1 布局：repr(C) 保留 C 布局，repr(transparent) 等价内部类型，repr(align) 强制对齐
    let padded = PaddedC {
        a: 1,
        b: 2,
        c: 3,
    };
    let transparent = Transparent(4);
    let aligned = Aligned(5);
    println!(
        "repr_c={} transparent={} aligned={}",
        size_of::<PaddedC>(),
        size_of::<Transparent>(),
        size_of::<Aligned>()
    );
    // 预测：repr_c=24 transparent=8 aligned=64
    let _ = (padded.a, padded.b, padded.c, transparent.0, aligned.0);

    // 3.2 enum 大小：3 个无负载变体只占 1 字节
    let _small = (Small::A, Small::B, Small::C);
    println!("enum_size={}", size_of::<Small>());
    // 预测：enum_size=1
}
