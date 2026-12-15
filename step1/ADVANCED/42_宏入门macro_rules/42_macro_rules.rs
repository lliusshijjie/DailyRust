// 第 42 课示例：宏入门——macro_rules!
//
// 结构：① 原理验证 —— 基本匹配、可变参数求和、vec 风格列表
//       ② 语法演示 —— 递归宏、ident/ty 生成结构体、literal 生成 impl、内建宏
//       ③ 应用实战 —— 卫生性、$crate 路径
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 42_macro_rules.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

// 基本匹配：两个 expr
macro_rules! make_pair {
    ($left:expr, $right:expr) => {
        ($left, $right)
    };
}

// 可变参数：0 个或多个 expr，允许尾逗号
macro_rules! sum_all {
    () => {
        0
    };
    ($($value:expr),* $(,)?) => {
        0 $(+ $value)*
    };
}

// vec 风格：重复 + 可选尾逗号
macro_rules! list {
    ($($value:expr),* $(,)?) => {
        vec![$($value),*]
    };
}

// 递归：每次吃掉一个 expr，剩下的继续展开
macro_rules! recursive_sum {
    () => {
        0
    };
    ($head:expr $(, $tail:expr)*) => {
        $head + recursive_sum!($($tail),*)
    };
}

// 用 ident/ty 生成一个结构体
macro_rules! make_struct {
    ($name:ident, $field:ident: $ty:ty) => {
        struct $name {
            $field: $ty,
        }
    };
}

// 用 literal 生成 Display 实现（format 字符串必须是字面量）
macro_rules! impl_display {
    ($type:ty, $template:literal) => {
        impl std::fmt::Display for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, $template, self.0)
            }
        }
    };
}

// macro 内定义的 value 与调用处的 value 互不干扰（卫生性）
macro_rules! shadow_value {
    () => {{
        let value = 100;
        value
    }};
}

// $crate 保证导出后路径仍然正确
macro_rules! call_helper {
    () => {
        $crate::helper()
    };
}

fn helper() -> i32 {
    7
}

make_struct!(Point, x: i32);

struct Meters(i32);

impl_display!(Meters, "{}m");

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 基本匹配：expr 片段
    println!("pair={:?}", make_pair!(1, 2));
    // 预测：pair=(1, 2)

    // 1.2 可变参数：0 个和多个
    println!("sum={} empty={}", sum_all!(1, 2, 3, 4), sum_all!());
    // 预测：sum=10 empty=0

    // 1.3 重复展开成 vec
    println!("list={:?}", list![1, 2, 3]);
    // 预测：list=[1, 2, 3]

    println!("===== 2. SYNTAX =====");

    // 2.1 递归宏：每次吃掉一个参数
    println!("recursive_sum={}", recursive_sum!(1, 2, 3));
    // 预测：recursive_sum=6

    // 2.2 ident/ty 生成结构体
    let point = Point { x: 5 };
    println!("point={}", point.x);
    // 预测：point=5

    // 2.3 literal 生成 impl Display
    println!("display={}", Meters(5));
    // 预测：display=5m

    // 2.4 内建宏：stringify! 与 matches!
    println!("stringify={}", stringify!(a + b));
    // 预测：stringify=a + b

    let matched = matches!(Some(3), Some(value) if value > 2);
    println!("matches={}", matched);
    // 预测：matches=true

    println!("===== 3. APPLICATION =====");

    // 3.1 卫生性：宏内 value 不影响调用处 value
    let value = 1;
    let macro_value = shadow_value!();
    println!("hygiene={} macro={}", value, macro_value);
    // 预测：hygiene=1 macro=100

    // 3.2 $crate：宏导出后仍指向定义它的 crate
    println!("crate_path={}", call_helper!());
    // 预测：crate_path=7
}
