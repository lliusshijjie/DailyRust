// 第 43 课示例：过程宏概览与 derive
//
// 结构：① 原理验证 —— 内建 derive（Debug/Clone/PartialEq）与手写 Describe impl
//       ② 语法演示 —— 用 macro_rules! 模拟 derive 的代码生成；derive(Default)/enum Debug
//       ③ 应用实战 —— trait 对象与泛型边界
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 43_proc_macro_overview.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！
//
// 说明：过程宏必须定义在独立的 proc-macro crate 中，不能写在普通 .rs 里。
// 本文件演示 derive 的"消费端"与生成代码的形状；真实的 #[derive(Describe)]
// 在临时 Cargo 工程中验证（见课件）。

use std::fmt;

trait Describe {
    fn describe(&self) -> String;
}

#[derive(Debug, Clone, PartialEq)]
struct User {
    name: String,
    age: u32,
}

// 手写一个 derive 宏通常会生成的 impl
impl Describe for User {
    fn describe(&self) -> String {
        format!("{}:{}", self.name, self.age)
    }
}

// 用 macro_rules! 模拟 derive 的代码生成
macro_rules! impl_describe {
    ($type:ty, $name:ident, $age:ident) => {
        impl Describe for $type {
            fn describe(&self) -> String {
                format!("{}:{}", self.$name, self.$age)
            }
        }
    };
}

struct Admin {
    name: String,
    age: u32,
}

impl_describe!(Admin, name, age);

#[derive(Debug)]
enum Role {
    Admin,
    User,
}

#[derive(Default)]
struct Settings {
    retries: u32,
    verbose: bool,
}

fn render<T: Describe + fmt::Debug>(value: &T) -> String {
    value.describe()
}

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 内建 derive：Debug 生成格式化实现
    let user = User {
        name: String::from("alice"),
        age: 30,
    };
    println!("user={:?}", user);
    // 预测：user=User { name: "alice", age: 30 }

    // 1.2 Clone + PartialEq
    let cloned = user.clone();
    println!("equal={}", cloned == user);
    // 预测：equal=true

    // 1.3 手写 impl：derive 生成的就是这种代码
    println!("described={}", user.describe());
    // 预测：described=alice:30

    // 1.4 泛型边界使用 Describe + Debug
    println!("render={}", render(&user));
    // 预测：render=alice:30

    println!("===== 2. SYNTAX =====");

    // 2.1 macro_rules! 模拟 derive 生成 impl
    let admin = Admin {
        name: String::from("admin"),
        age: 40,
    };
    println!("admin={}", admin.describe());
    // 预测：admin=admin:40

    // 2.2 enum 也可以用 derive(Debug)
    let _user_role = Role::User;
    println!("role={:?}", Role::Admin);
    // 预测：role=Admin

    // 2.3 derive(Default)：字段全部实现 Default
    let settings = Settings::default();
    println!("default={} {}", settings.retries, settings.verbose);
    // 预测：default=0 false

    println!("===== 3. APPLICATION =====");

    // 3.1 trait 对象：不同类型统一按 Describe 使用
    let boxed: Box<dyn Describe> = Box::new(User {
        name: String::from("alice"),
        age: 30,
    });
    println!("boxed={}", boxed.describe());
    // 预测：boxed=alice:30

    let list: Vec<Box<dyn Describe>> = vec![
        Box::new(User {
            name: String::from("alice"),
            age: 30,
        }),
        Box::new(Admin {
            name: String::from("admin"),
            age: 40,
        }),
    ];
    let described: Vec<String> = list.iter().map(|value| value.describe()).collect();
    println!("list={:?}", described);
    // 预测：list=["alice:30", "admin:40"]
}
