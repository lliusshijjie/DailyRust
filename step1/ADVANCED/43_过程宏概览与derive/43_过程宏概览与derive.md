# 第 43 课 · 过程宏概览与 derive

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`43_proc_macro_overview.rs`

## 一、底层原理

### 43.1 过程宏是什么

过程宏是**在编译期运行 Rust 代码**的编译器插件：

```text
TokenStream（输入） ──▶ 你的 Rust 函数 ──▶ TokenStream（输出）
```

- 输入/输出都是 `proc_macro::TokenStream`（token 序列）
- 在**编译期**执行，运行在编译器进程里（宿主平台）
- 必须定义在独立的 **proc-macro crate** 中：

```toml
[lib]
proc-macro = true
```

- 这类 crate 只能导出过程宏，不能当普通库使用
- 与 `macro_rules!` 的区别：

| | `macro_rules!` | 过程宏 |
|---|---|---|
| 实现 | 模式匹配 token | 任意 Rust 代码 |
| 解析能力 | 片段说明符 | 完整 AST（syn） |
| 代码生成 | 模板替换 | 任意构造 token |
| 调试 | `cargo expand` | `cargo expand` + 日志 |
| 成本 | 低 | 编译期较慢 |
| 场景 | 语法糖/变参 | derive、属性、DSL |

### 43.2 三种过程宏

| 类型 | 声明 | 调用形式 |
|---|---|---|
| derive 宏 | `#[proc_macro_derive(Name)]` | `#[derive(Name)]` |
| 属性宏 | `#[proc_macro_attribute]` | `#[attr(...)]` |
| 函数式宏 | `#[proc_macro]` | `name!(...)` |

derive 宏的输入是**被 derive 的 item**，输出会**追加**到原 item 后面；
它不能修改原 item。

属性宏接收属性参数 + item，可以**替换**整个 item。

函数式宏接收任意 token，输出任意 token（表达式/语句/item）。

### 43.3 derive 宏的入口

```rust
use proc_macro::TokenStream;

#[proc_macro_derive(Describe)]
pub fn derive_describe(input: TokenStream) -> TokenStream {
    // 解析 input，生成 impl，返回 TokenStream
}
```

- 函数名任意，`proc_macro_derive(Describe)` 里的 `Describe` 是调用名
- 返回的 token 必须能作为 item 解析
- 输入是 `struct`/`enum`/`union` 的完整定义
- 失败时返回 `compile_error!` token，而不是 panic（panic 会变成难读的编译器错误）

### 43.4 `TokenStream` 与解析

`proc_macro::TokenTree` 有四种：

| 变体 | 含义 |
|---|---|
| `Ident` | 标识符/关键字 |
| `Punct` | 标点 |
| `Literal` | 字面量 |
| `Group` | 括号/花括号/方括号包住的子树 |

手写解析很繁琐，工程里用：

- **`syn`**：把 TokenStream 解析成 AST（`DeriveInput`、`ItemStruct`...）
- **`quote`**：用 `quote! { ... }` 生成 TokenStream，支持 `#var` 插值
- **`proc-macro2`**：`proc_macro` 的可测试版本，可在普通测试里用

```rust
use syn::{parse_macro_input, DeriveInput};

let input = parse_macro_input!(input as DeriveInput);
let name = input.ident;
```

### 43.5 derive 宏的生成逻辑

典型 derive 宏：

1. 解析 `DeriveInput`
2. 匹配 `Data::Struct`/`Data::Enum`/`Data::Union`
3. 遍历字段/变体
4. 用 `quote!` 生成 `impl Trait for Name { ... }`
5. 处理泛型：`split_for_impl()` 得到 `impl_generics`/`ty_generics`/`where_clause`
6. 返回 `TokenStream`

难点：

- 泛型/生命周期/const 泛型
- 字段的 trait bound（是否给每个字段加 `T: Trait`）
- 辅助属性（helper attributes）
- 错误位置（span）与可读错误
- 与 `#[derive]` 的顺序/重复实现

### 43.6 辅助属性

```rust
#[proc_macro_derive(Builder, attributes(builder))]
pub fn derive_builder(input: TokenStream) -> TokenStream { ... }
```

调用方：

```rust
#[derive(Builder)]
struct Config {
    #[builder(default = "8080")]
    port: u16,
}
```

- `attributes(builder)` 声明允许的辅助属性
- derive 宏在输入 token 里能看到这些属性
- 未声明的辅助属性会报错

### 43.7 工程实践

- proc-macro crate 单独一个包，常与 facade crate 配合（`serde`/`serde_derive`）
- derive 宏通过 `pub use` 从 facade 重导出
- 用 `syn::Error::new_spanned(...).to_compile_error()` 给出带 span 的错误
- 用 `trybuild` 做编译失败测试
- 用 `cargo expand` 检查展开
- 过程宏会执行任意代码（包括 IO），注意供应链安全与编译时间
- 过程宏输出是**不卫生的**：用 `::core::...`/`::std::...` 绝对路径，避免调用方作用域影响

### 43.8 单文件示例怎么演示

过程宏不能写在普通 `.rs` 里。本课示例演示：

- 内建 derive（`Debug`/`Clone`/`PartialEq`/`Default`）
- 手写 `impl Describe`（derive 生成代码的形状）
- 用 `macro_rules!` 模拟 derive 的代码生成
- trait 对象与泛型边界

真实的 `#[derive(Describe)]` 在一个临时 Cargo workspace 中验证：
`describe_derive`（proc-macro）+ `lesson43_app`（使用方），输出
`proc_macro=alice:30`。

## 二、具体语法

### 44.1 proc-macro crate

```toml
[package]
name = "describe_derive"
version = "0.1.0"
edition = "2024"

[lib]
proc-macro = true
```

- 只能导出过程宏
- 依赖 `syn`/`quote`/`proc-macro2` 时注意编译时间

### 44.2 derive 入口

```rust
use proc_macro::TokenStream;

#[proc_macro_derive(Describe)]
pub fn derive_describe(input: TokenStream) -> TokenStream {
    let input = input.to_string();
    // 解析/生成...
    "".parse().unwrap()
}
```

- 返回空 TokenStream 也可以（不生成任何代码）
- 生成代码必须语法正确、类型正确

### 44.3 用 `syn` + `quote`

```rust
use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Fields};

#[proc_macro_derive(Describe)]
pub fn derive_describe(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = input.ident;

    let fields = match input.data {
        Data::Struct(data) => match data.fields {
            Fields::Named(fields) => fields.named,
            _ => return quote! { compile_error!("only named structs"); }.into(),
        },
        _ => return quote! { compile_error!("only structs"); }.into(),
    };

    let field_names: Vec<_> = fields.iter().map(|f| f.ident.as_ref().unwrap()).collect();
    let format = vec!["{}"; field_names.len()].join(":");
    let values = field_names.iter().map(|f| quote! { self.#f });

    quote! {
        impl Describe for #name {
            fn describe(&self) -> String {
                format!(#format, #(#values),*)
            }
        }
    }
    .into()
}
```

- `#var` 插值；`#(#values),*` 重复
- `parse_macro_input!` 自动把解析错误变成编译错误
- `quote!` 生成的代码需要 trait 在作用域内

### 44.4 属性宏

```rust
#[proc_macro_attribute]
pub fn route(attr: TokenStream, item: TokenStream) -> TokenStream {
    // attr 是属性参数，item 是被标注的 item
}
```

- 可以返回修改后的 item，或完全替换
- 常用于 Web 路由、测试框架、instrumentation

### 44.5 函数式宏

```rust
#[proc_macro]
pub fn make_answer(input: TokenStream) -> TokenStream {
    "fn answer() -> u32 { 42 }".parse().unwrap()
}
```

- 调用：`make_answer!();`
- 输出可以是 item/表达式/语句（取决于调用位置）

### 44.6 错误与 span

```rust
use syn::Error;

let error = Error::new_spanned(&field, "field must be named");
return error.to_compile_error().into();
```

- 用 `new_spanned` 把错误定位到具体 token
- 不要 `panic!`/`unwrap`（错误信息会指向宏内部）
- 多个错误可以合并

### 44.7 测试

- 单元测试：用 `proc-macro2` 构造 token，调用内部函数
- 集成测试：`trybuild` 编译通过/失败用例
- `cargo expand` 查看真实展开
- CI 里跑 `cargo test` + `cargo expand` 抽查

## 三、实际应用与最佳实践

### 45.1 Describe derive

临时工程结构：

```
lesson43_proc/
├── Cargo.toml          # [workspace]
├── derive/
│   ├── Cargo.toml      # proc-macro = true
│   └── src/lib.rs      # #[proc_macro_derive(Describe)]
└── app/
    ├── Cargo.toml      # 依赖 derive
    └── src/main.rs     # #[derive(Describe)]
```

- derive 输出 `impl Describe for User`
- app 里定义 trait `Describe`，derive 生成的 impl 能解析到它
- 运行输出：`proc_macro=alice:30`

### 45.2 工程结构建议

- 一个 crate 只做过程宏，避免和业务代码混在一起
- facade crate 重导出宏，调用方只依赖 facade
- derive 宏的 trait 定义放在 facade/公共 crate
- 给宏写文档、`trybuild` 用例、`cargo expand` 示例
- 版本升级视为 API 变更

### 45.3 最佳实践清单

1. **过程宏单独 proc-macro crate**
2. **用 `syn`/`quote`，不要手撕 token**
3. **错误用 `syn::Error` + span**
4. **不要 panic/unwrap**
5. **处理泛型/where/生命周期**
6. **输出用绝对路径 `::core`/`::std`**
7. **辅助属性要在 `attributes(...)` 声明**
8. **`trybuild` 测试编译失败**
9. **`cargo expand` 审查展开**
10. **控制编译时间与供应链风险**

## 常见陷阱

1. **在普通 crate 里写 `#[proc_macro_derive]`**：编译失败，必须 `proc-macro = true`
2. **proc-macro crate 想导出普通函数/类型**：不允许
3. **derive 宏想修改原 item**：derive 只能追加，不能改
4. **辅助属性没声明**：调用方报 unknown attribute
5. **`proc_macro` 类型用在普通测试**：用 `proc-macro2`
6. **`syn` 1 与 2 API 混用**：版本不兼容
7. **`quote!` 生成相对路径**：调用方作用域可能没有该名字；用绝对路径
8. **错误 `unwrap`/panic**：编译器错误指向宏内部，难读
9. **重复 impl**：derive 与手写 impl 冲突
10. **忽略泛型**：生成的 impl 缺少 bound/where
11. **字段名假设**：tuple struct/枚举字段处理不当
12. **span 丢失**：`to_string()` 再 parse 会丢位置
13. **编译时间暴涨**：宏依赖多、展开大
14. **供应链风险**：过程宏在构建时执行任意代码
15. **`TokenStream` 输出语法错误**：错误信息出现在调用处，难定位
16. **derive 顺序依赖**：不同 derive 之间不应互相依赖
17. **`#[derive]` 与属性宏顺序**：属性宏可能先/后执行，注意语义
18. **测试只覆盖成功路径**：缺少 compile-fail 测试
19. **在宏里做 IO/网络**：构建不可复现、安全风险
20. **忘记 `cargo expand`**：生成代码与预期不符

## 完整示例

见 `43_proc_macro_overview.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/ADVANCED/43_过程宏概览与derive/43_proc_macro_overview.rs" -o run.exe
./run.exe
```

示例共 12 行输出，覆盖：内建 `Debug`/`Clone`/`PartialEq`/`Default`、手写
`Describe` impl、`macro_rules!` 模拟 derive、trait 对象与泛型边界。

真实过程宏验证（临时 Cargo workspace）：

```text
derive/  (proc-macro = true, #[proc_macro_derive(Describe)])
app/     (#[derive(Describe)] struct User)
运行输出：proc_macro=alice:30
```

## 练习

1. 建一个 proc-macro crate，实现 `#[derive(Describe)]`。
2. 给 derive 加辅助属性 `#[describe(rename = "...")]`。
3. 用 `syn::Error` 给"只支持命名结构体"加 span 错误。
4. 用 `trybuild` 写一个 compile-fail 用例。
5. 实现属性宏 `#[timed]`，在函数前后打印耗时（编译期生成代码）。
6. 实现函数式宏 `make_answer!()`，展开成函数。
7. 用 `cargo expand` 查看 derive 展开结果。
8. 解释 facade crate（`serde`/`serde_derive`）为什么要拆分。

## 参考

- std 文档：[`proc_macro`](https://doc.rust-lang.org/proc_macro/index.html)
- The Rust Programming Language: 第 19.5 节「宏」中的 procedural macros
- crate：`syn`、`quote`、`proc-macro2`、`trybuild`
- [dtolnay/proc-macro-workshop](https://github.com/dtolnay/proc-macro-workshop)
- 工具：`cargo expand`
