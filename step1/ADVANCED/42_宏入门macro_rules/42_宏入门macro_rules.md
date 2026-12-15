# 第 42 课 · 宏入门：macro_rules!

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`42_macro_rules.rs`

## 一、底层原理

### 42.1 宏是什么

宏是**编译期的语法扩展**：在类型检查之前，把一段 token/AST 展开成另一段代码。

| 类型 | 声明方式 | 用途 |
|---|---|---|
| 声明式宏 | `macro_rules!` | 语法模式匹配、变参、代码生成 |
| derive 宏 | `#[derive(...)]` | 自动实现 trait |
| 属性宏 | `#[attr]` | 修改 item |
| 函数式过程宏 | `proc_macro` | 自定义语法解析 |

本课只讲 `macro_rules!`；过程宏在第 43 课。

宏 vs 函数：

| | 宏 | 函数 |
|---|---|---|
| 接受 | token/AST | 值/类型 |
| 变参 | 支持 | 不支持（需 slice/元组） |
| 展开时机 | 编译期 | 运行时 |
| 类型检查 | 展开后 | 调用时 |
| 调试 | 难（看展开） | 容易 |
| 代码体积 | 可能膨胀 | 共享 |

宏适合：语法糖、DSL、变参、生成重复代码（`impl`、测试表、结构体）。
普通逻辑优先用函数/泛型。

### 42.2 `macro_rules!` 的结构

```rust
macro_rules! name {
    (pattern) => { expansion };
    (pattern2) => { expansion2 };
}
```

- **matcher**：匹配调用处的 token
- **transcriber**：展开成新代码
- 多个规则按顺序尝试，第一个匹配的生效
- 匹配失败会报错，不会"回退到函数"

片段说明符（fragment specifier）：

| 说明符 | 匹配 |
|---|---|
| `$x:expr` | 表达式 |
| `$x:ty` | 类型 |
| `$x:ident` | 标识符 |
| `$x:path` | 路径 |
| `$x:pat` | 模式 |
| `$x:stmt` | 语句 |
| `$x:block` | 块 |
| `$x:item` | item |
| `$x:meta` | 属性内容 |
| `$x:vis` | 可见性 |
| `$x:lifetime` | 生命周期 |
| `$x:literal` | 字面量 |
| `$x:tt` | 单个 token tree |

### 42.3 重复

```rust
macro_rules! sum_all {
    () => { 0 };
    ($($value:expr),* $(,)?) => {
        0 $(+ $value)*
    };
}
```

- `$(...)*`：0 次或多次；`+`：1 次或多次；`?`：0 或 1 次
- 分隔符写在重复后面：`$(...),*`
- `$(,)?` 允许尾逗号
- 转写里的 `$(...)*` 必须与 matcher 的重复变量对应
- 嵌套重复可以生成二维结构

### 42.4 展开与作用域

`macro_rules!` 是**文本作用域**：

- 宏必须在**定义之后**使用（同一文件/模块的文本顺序）
- `#[macro_use] mod macros;` 可以把子模块的宏引入父作用域
- `#[macro_export]` 把宏导出到 crate 根，下游可用
- 2018+ 也可以 `pub use crate::macro_name;` 做模块化导出
- 宏展开可以递归；编译器有递归/展开上限

### 42.5 卫生性（hygiene）

宏引入的标识符默认是**定义处上下文**，不会意外捕获调用处的同名变量：

```rust
macro_rules! shadow_value {
    () => {{
        let value = 100;
        value
    }};
}

let value = 1;
let macro_value = shadow_value!();   // 100
```

- 宏内部的 `value` 与调用处的 `value` 是不同绑定
- 通过 `$x:ident` 传入的标识符保留**调用处**上下文
- `$crate` 用于在导出宏里引用定义它的 crate，避免路径错位
- 卫生性不是万能的：类型/路径/宏名仍可能冲突

### 42.6 常见模式

- 变参：`sum_all!`、`vec!`
- 递归/TT munching：逐个吃掉 token
- 生成 item：`make_struct!`、`impl_display!`
- 测试表：`test_case!(name, input, expected)`
- DSL：`html!`/`sql!`（复杂 DSL 通常用过程宏）
- 断言宏：`assert_eq!` 本身就是宏

### 42.7 局限

- 不能做类型级判断（"如果是 String 就这样"）；需要 trait/过程宏
- `expr` 片段是不透明的，匹配后不能再拆内部结构；需要 `tt` 递归
- 错误信息指向展开处，调试困难
- 展开可能造成代码膨胀
- 宏的 API 兼容性难保证（匹配规则变化会破坏调用方）

## 二、具体语法

### 43.1 基本宏

```rust
macro_rules! make_pair {
    ($left:expr, $right:expr) => {
        ($left, $right)
    };
}

make_pair!(1, 2);   // (1, 2)
```

- 圆括号/方括号/花括号都可以作为调用分隔符
- 规则末尾的 `;` 分隔多条规则
- 转写块可以是表达式/语句/item

### 43.2 可变参数

```rust
macro_rules! sum_all {
    () => { 0 };
    ($($value:expr),* $(,)?) => {
        0 $(+ $value)*
    };
}
```

- 空调用匹配第一条规则
- 非空匹配第二条，`$(+ $value)*` 展开成 `+ 1 + 2 + ...`
- 尾逗号用 `$(,)?` 兼容

### 43.3 递归宏

```rust
macro_rules! recursive_sum {
    () => { 0 };
    ($head:expr $(, $tail:expr)*) => {
        $head + recursive_sum!($($tail),*)
    };
}
```

- 每次吃掉一个参数，剩下的递归展开
- 必须有不消耗参数的基础规则，否则无限递归
- 适合 TT munching/解析简单列表

### 43.4 生成代码：`ident`/`ty`

```rust
macro_rules! make_struct {
    ($name:ident, $field:ident: $ty:ty) => {
        struct $name {
            $field: $ty,
        }
    };
}

make_struct!(Point, x: i32);
```

- `$name:ident`/`$field:ident` 生成标识符
- `$ty:ty` 生成类型
- 宏可以生成 struct/enum/fn/impl

### 43.5 生成 `impl`

```rust
macro_rules! impl_display {
    ($type:ty, $template:literal) => {
        impl std::fmt::Display for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, $template, self.0)
            }
        }
    };
}
```

- 格式字符串必须是字面量，所以用 `$template:literal`
- 用 `$type:ty` 指定目标类型
- 宏展开后就是普通 `impl`

### 43.6 卫生性与 `$crate`

```rust
macro_rules! shadow_value {
    () => {{
        let value = 100;
        value
    }};
}

macro_rules! call_helper {
    () => { $crate::helper() };
}
```

- 宏内 `let value` 不影响调用处
- `$crate` 在导出宏里指向定义 crate，避免调用方路径不同
- 导出宏里访问本 crate 的 item 一律用 `$crate::`

### 43.7 内建宏

```rust
vec![1, 2, 3];
println!("{}", 42);
assert_eq!(2 + 2, 4);
matches!(Some(3), Some(x) if x > 2);
stringify!(a + b);
concat!("a", "b");
```

- `vec!`/`println!`/`assert_eq!` 都是 `macro_rules!`/编译器内建宏
- `matches!` 返回 bool，避免写 `match`
- `stringify!` 把 token 变成字符串字面量
- `concat!` 编译期拼接字面量

### 43.8 导出宏

```rust
#[macro_export]
macro_rules! my_macro {
    () => { $crate::helper() };
}
```

- `#[macro_export]` 把宏放到 crate 根
- 下游 `use my_crate::my_macro;`
- 宏内部路径用 `$crate`
- 也可以用 `pub use` 做模块化重导出

## 三、实际应用与最佳实践

### 44.1 代码生成

```rust
make_struct!(Point, x: i32);
impl_display!(Meters, "{}m");
```

- 减少重复样板
- 生成后仍是普通代码，类型检查照常
- 生成 `impl`/`enum`/测试表很常见

### 44.2 宏设计规则

1. 规则从具体到通用排列
2. 给可选参数加默认规则
3. 用 `$(,)?` 容忍尾逗号
4. 用 `$crate` 保证导出路径
5. 卫生性别依赖"同名变量"
6. 错误信息尽量可读（用 `compile_error!`）
7. 复杂语法优先过程宏

### 44.3 最佳实践清单

1. **普通逻辑用函数/泛型，不用宏**
2. **宏只做语法层/代码生成**
3. **规则从具体到宽泛**
4. **重复变量必须成对**
5. **导出宏用 `$crate`**
6. **测试宏的展开结果**（`cargo expand`）
7. **控制展开规模**，避免代码膨胀
8. **宏名/规则变更视为破坏性变更**
9. **用 `compile_error!` 给出清晰错误**
10. **复杂 DSL 用过程宏**

## 常见陷阱

1. **宏定义在使用之后（E0433）**：`macro_rules!` 是文本作用域
2. **缺少 `$`/片段说明符**：`$x` 不合法，要 `$x:expr`
3. **follow-set 限制**：`$x:expr` 后不能跟 `+` 等 token
4. **重复变量数量不匹配**：matcher 与 transcriber 的 `$(...)` 要对应
5. **忘记基础规则**：递归宏无限展开
6. **尾逗号不兼容**：加 `$(,)?`
7. **卫生性误判**：宏内变量不会捕获调用处变量
8. **导出宏路径错误**：用 `$crate::`
9. **`#[macro_export]` 后找不到宏**：它在 crate 根，不在模块里
10. **`expr` 片段不能再拆**：需要 `tt` 递归
11. **`pat` 片段限制**：复杂模式用 `tt`
12. **宏错误信息难读**：用 `cargo expand` 看展开
13. **代码膨胀**：宏展开重复生成大量代码
14. **宏名冲突**：避免通用名字
15. **`macro_use` 顺序问题**：模块声明要在使用前
16. **`stringify!` 与 `concat!` 混淆**：前者保留 token，后者拼接字面量
17. **`matches!` 带 guard 的借用问题**：guard 里注意绑定方式
18. **宏里 `return`/`?` 的上下文**：展开后跟随调用函数
19. **测试宏只测结果不测展开**：用 `cargo expand` 审查
20. **把宏当类型级工具**：类型判断需要 trait/过程宏

## 完整示例

见 `42_macro_rules.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/ADVANCED/42_宏入门macro_rules/42_macro_rules.rs" -o run.exe
./run.exe
```

示例共 13 行输出，覆盖：基本匹配、可变参数求和、`vec` 风格重复、递归宏、
`ident`/`ty` 生成结构体、`literal` 生成 `Display`、`stringify!`/`matches!`、
卫生性与 `$crate`。

## 练习

1. 写 `make_pair!`，接受两个表达式返回元组。
2. 写 `sum_all!`，支持 0 个/多个参数与尾逗号。
3. 写 `list!`，展开成 `vec![...]`。
4. 写递归宏 `recursive_sum!`，并解释基础规则的作用。
5. 写 `make_struct!`，用 `ident`/`ty` 生成结构体。
6. 写 `impl_display!`，用 `literal` 生成 `Display`。
7. 写一个宏，在内部定义同名变量，验证卫生性。
8. 写一个导出宏，内部用 `$crate::helper` 访问本 crate（只写代码）。

## 参考

- The Rust Programming Language: 第 19.5 节「宏」
- The Rust Reference: [Macros By Example](https://doc.rust-lang.org/reference/macros-by-example.html)
- Rust by Example: [macro_rules](https://doc.rust-lang.org/rust-by-example/macros.html)
- 工具：`cargo expand`（查看展开）
- 错误索引：[E0433](https://doc.rust-lang.org/error_codes/E0433.html)
