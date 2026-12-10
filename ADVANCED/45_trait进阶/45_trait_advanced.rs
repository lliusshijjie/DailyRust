// 第 45 课示例：trait 进阶——默认方法、sealed trait 与 blanket impl
//
// 结构：① 原理验证 —— 默认方法、override、supertrait、泛型边界
//       ② 语法演示 —— sealed trait、blanket impl、扩展 trait
//       ③ 应用实战 —— 插件 API、dyn 对象、Self: Sized 方法
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 45_trait_advanced.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

use std::fmt;

trait Named {
    fn name(&self) -> &str;
}

// 默认方法：调用 required 方法 name
trait Greet: Named {
    fn greet(&self) -> String {
        format!("hello {}", self.name())
    }
}

struct Alice;

impl Named for Alice {
    fn name(&self) -> &str {
        "alice"
    }
}

impl Greet for Alice {}

struct Bob;

impl Named for Bob {
    fn name(&self) -> &str {
        "bob"
    }
}

impl Greet for Bob {
    // 覆盖默认实现
    fn greet(&self) -> String {
        format!("hi {}", self.name())
    }
}

struct Carol;

impl Named for Carol {
    fn name(&self) -> &str {
        "carol"
    }
}

impl Greet for Carol {}

fn greet_all<T: Greet>(value: &T) -> String {
    value.greet()
}

// sealed trait：私有模块里的 supertrait，外部无法实现
mod sealed {
    pub trait Sealed {}
}

trait Api: sealed::Sealed {
    fn value(&self) -> u32;
}

struct Local;

impl sealed::Sealed for Local {}

impl Api for Local {
    fn value(&self) -> u32 {
        7
    }
}

// blanket impl：为所有 Display 类型提供 Show
trait Show {
    fn show(&self) -> String;
}

impl<T: fmt::Display> Show for T {
    fn show(&self) -> String {
        format!("{}", self)
    }
}

// 扩展 trait：为外部类型 i32 增加方法
trait Double {
    fn double(&self) -> i32;
}

impl Double for i32 {
    fn double(&self) -> i32 {
        *self * 2
    }
}

// Self: Sized 的方法不进入 vtable，保持 trait 对象安全
trait Finish: Named {
    fn finish(self) -> String
    where
        Self: Sized,
    {
        format!("finish {}", self.name())
    }
}

impl Finish for Alice {}

// 插件 API：sealed + 对象安全
trait Plugin: sealed::Sealed {
    fn run(&self) -> String;
}

struct Alpha;

impl sealed::Sealed for Alpha {}

impl Plugin for Alpha {
    fn run(&self) -> String {
        String::from("plugin:alpha")
    }
}

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 默认方法
    println!("greet={}", Alice.greet());
    // 预测：greet=hello alice

    // 1.2 覆盖默认方法
    println!("override={}", Bob.greet());
    // 预测：override=hi bob

    // 1.3 supertrait + 泛型边界
    println!("generic={}", greet_all(&Carol));
    // 预测：generic=hello carol

    println!("===== 2. SYNTAX =====");

    // 2.1 sealed trait：外部 crate 无法实现 Sealed
    println!("sealed={}", Local.value());
    // 预测：sealed=7

    // 2.2 blanket impl：i32 自动获得 show()
    println!("blanket={}", (42).show());
    // 预测：blanket=42

    // 2.3 扩展 trait：给 i32 增加 double()
    println!("extension={}", (42).double());
    // 预测：extension=84

    println!("===== 3. APPLICATION =====");

    // 3.1 插件 API
    println!("plugin={}", Alpha.run());
    // 预测：plugin=plugin:alpha

    // 3.2 dyn 对象：默认方法与覆盖方法都能调用
    let items: Vec<Box<dyn Greet>> = vec![Box::new(Alice), Box::new(Bob)];
    let greetings: Vec<String> = items.iter().map(|item| item.greet()).collect();
    println!("dyn={:?}", greetings);
    // 预测：dyn=["hello alice", "hi bob"]

    // 3.3 Self: Sized 方法只在具体类型上可调用
    println!("sized={}", Alice.finish());
    // 预测：sized=finish alice
}
