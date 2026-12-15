# 第 45 课 · trait 进阶：默认方法、sealed trait 与 blanket impl

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`45_trait_advanced.rs`

## 一、底层原理

### 45.1 默认方法

trait 可以给方法提供默认实现：

```rust
trait Named {
    fn name(&self) -> &str;
}

trait Greet: Named {
    fn greet(&self) -> String {
        format!("hello {}", self.name())
    }
}
```

- 默认方法可以调用 required 方法、其他默认方法
- 实现者只需实现 required 方法；也可以**覆盖**默认方法
- 默认实现是**静态分发**的一部分；通过 `dyn` 调用时走 vtable
- 默认方法可以加 `where Self: Sized`，把它从 vtable 中排除（保持对象安全）
- 默认方法不能是 `const`；不能依赖 specialization（稳定版）

### 45.2 supertrait

```rust
trait Greet: Named { ... }
```

- 实现 `Greet` 必须先实现 `Named`
- `T: Greet` 隐含 `T: Named`
- `dyn Greet` 也满足 `Named` 的约束
- 多个 supertrait 用 `+` 连接

### 45.3 sealed trait

目标：**公开 trait 可用，但外部 crate 不能实现**。

```rust
mod private {
    pub trait Sealed {}
}

pub trait Api: private::Sealed {
    fn value(&self) -> u32;
}
```

- `private` 模块是私有的；外部 crate 无法命名 `private::Sealed`
- 因此外部无法满足 `Api: private::Sealed`，也就无法实现 `Api`
- 本 crate 内可以做"内部实现"，同时对外只暴露 API
- 常用于：封闭的扩展点、稳定 API、避免下游破坏不变量
- `Sealed` 通常 `#[doc(hidden)]`，避免出现在文档里

### 45.4 blanket impl

```rust
impl<T: fmt::Display> Show for T {
    fn show(&self) -> String {
        format!("{}", self)
    }
}
```

- 为**所有满足约束的类型**实现 trait
- `ToString` 就是 `impl<T: Display> ToString for T`
- 好处：零样板、自动覆盖
- 代价：**coherence/overlap** 限制；下游不能再为具体类型实现同一个 trait
  （如果该类型满足 blanket 的 bound）
- 与具体 impl 冲突时 E0119：

```rust
impl<T: Display> Show for T { ... }
impl Show for Local { ... }   // 若 Local: Display，冲突
```

- specialization（特化）仍不稳定；稳定版不能" blanket + 特例"

### 45.5 扩展 trait

```rust
trait Double {
    fn double(&self) -> i32;
}

impl Double for i32 {
    fn double(&self) -> i32 { *self * 2 }
}
```

- 为外部类型（`i32`）增加方法，但 trait 必须定义在本 crate（orphan rule 允许）
- 调用方需要 `use` 该 trait
- 比 newtype 更轻量；但方法名可能与未来标准库冲突

### 45.6 对象安全（dyn 兼容）

`dyn Trait` 要求 trait 满足：

- 方法不能有泛型参数
- 方法不能返回 `Self`（按值）
- 不能有 `Self: Sized` 之外的限制导致无法建 vtable
- 关联常量/关联类型有额外规则
- `where Self: Sized` 的方法会被排除，不算破坏对象安全

```rust
trait Finish: Named {
    fn finish(self) -> String
    where
        Self: Sized,
    {
        format!("finish {}", self.name())
    }
}
```

- `Alice.finish()` 可以调用
- `dyn Finish` 上不能调用 `finish`
- 默认方法 `greet(&self)` 是对象安全的，可以放进 `Box<dyn Greet>`

### 45.7 其他进阶

- **RPITIT**：trait 方法返回 `impl Trait`（Rust 1.75+）
- **AFIT**：trait 中的 `async fn`（1.75+），但不是 dyn 兼容；异步 trait 对象需要 boxed future/`async-trait`
- **GAT**：关联类型带泛型参数（第 15 课）
- **marker trait**：无方法，表达约束（`Send`/`Sync`/自定义）
- **auto trait**：编译器自动推导（第 34 课）

## 二、具体语法

### 46.1 默认方法与覆盖

```rust
trait Greet {
    fn name(&self) -> &str;
    fn greet(&self) -> String {
        format!("hello {}", self.name())
    }
}

impl Greet for Alice {
    fn name(&self) -> &str { "alice" }
}
```

覆盖：

```rust
impl Greet for Bob {
    fn name(&self) -> &str { "bob" }
    fn greet(&self) -> String { format!("hi {}", self.name()) }
}
```

### 46.2 supertrait

```rust
trait Named {
    fn name(&self) -> &str;
}

trait Greet: Named {
    fn greet(&self) -> String { format!("hello {}", self.name()) }
}
```

- `impl Greet for X` 需要 `X: Named`
- 泛型 `fn f<T: Greet>(...)` 可直接调用 `name()`

### 46.3 sealed trait

```rust
mod private {
    pub trait Sealed {}
}

pub trait Api: private::Sealed {
    fn value(&self) -> u32;
}

struct Local;

impl private::Sealed for Local {}
impl Api for Local {
    fn value(&self) -> u32 { 7 }
}
```

- `private` 不能是 `pub mod`
- `Sealed` 不需要方法
- 外部可以 `use Api`、调用方法，但不能 `impl Api`

### 46.4 blanket impl

```rust
trait Show {
    fn show(&self) -> String;
}

impl<T: std::fmt::Display> Show for T {
    fn show(&self) -> String { format!("{}", self) }
}
```

- `(42).show()`、`"x".show()` 自动可用
- 下游想为具体类型定制 `Show` 会被 blanket 挡住
- 需要定制时用 newtype 或专门的 trait

### 46.5 扩展 trait

```rust
trait Double {
    fn double(&self) -> i32;
}

impl Double for i32 {
    fn double(&self) -> i32 { *self * 2 }
}

(42).double();   // 84
```

- trait 必须在当前 crate 定义
- 调用方要 `use` 该 trait
- 适合给标准库类型加便利方法

### 46.6 `Self: Sized` 方法

```rust
trait Finish: Named {
    fn finish(self) -> String
    where
        Self: Sized,
    {
        format!("finish {}", self.name())
    }
}
```

- 不会进入 `dyn` 的 vtable
- 保持 trait 对象安全
- 只能在具体类型上调用

### 46.7 dyn 对象

```rust
let items: Vec<Box<dyn Greet>> = vec![Box::new(Alice), Box::new(Bob)];
```

- 默认方法/覆盖方法都通过 vtable 调用
- 泛型方法、返回 `Self` 的方法不能放进 `dyn`
- 需要向下转型时用 `Any`

## 三、实际应用与最佳实践

### 47.1 插件 API

```rust
trait Plugin: sealed::Sealed {
    fn run(&self) -> String;
}
```

- 外部只能使用插件，不能随意实现
- 新增方法可加默认实现，保持兼容
- 内部实现可控，不变量不被破坏

### 47.2 扩展 trait

- 给 `i32`/`&str` 等外部类型加方法
- 方法名尽量具体，避免与未来标准库冲突
- 文档写清 trait 需要 `use`

### 47.3 sealed 的边界

- sealed 不是安全边界（不能防恶意代码），而是**API 设计工具**
- 防止下游实现导致的不变量破坏/破坏性变更
- 需要下游扩展时不要 sealed；用开放 trait + 文档约定

### 47.4 最佳实践清单

1. **默认方法只依赖 required 方法/自身约束**
2. **对象安全的方法不要泛型/返回 Self**
3. **需要 dyn 时用 `where Self: Sized` 排除特殊方法**
4. **sealed 的 supertrait 模块必须私有**
5. **sealed 用于封闭扩展点，不是安全机制**
6. **blanket impl 要谨慎，避免堵死下游定制**
7. **扩展 trait 方法名加前缀/具体化**
8. **trait 变更遵循 semver：加默认方法通常兼容**
9. **用 `#[doc(hidden)]` 隐藏 Sealed**
10. **测试对象安全（`Box<dyn Trait>` 编译）**

## 常见陷阱

1. **sealed 模块写成 `pub mod`**：外部可以绕过
2. **`pub trait Sealed` 放在公开模块**：等于没封
3. **默认方法递归调用自己**：无限递归
4. **默认方法要求 `Self: Sized` 却想 dyn 调用**：不可用
5. **泛型方法破坏对象安全（E0038）**：不能进 `dyn`
6. **返回 `Self` 的方法破坏对象安全**
7. **blanket impl 与具体 impl 冲突（E0119）**
8. **blanket impl 堵死下游定制**：下游无法为满足 bound 的类型实现
9. **扩展 trait 未导入**：方法找不到
10. **扩展 trait 方法名与标准库冲突**
11. **supertrait 未实现**：编译错误
12. **`dyn Trait` 调关联函数**：不支持
13. **`dyn Trait` 上调 `where Self: Sized` 方法**：编译错误
14. **期望 specialization**：稳定版不支持
15. **trait 新增 required 方法**：破坏所有实现者
16. **sealed trait 新增方法**：可控，但仍要 semver 评估
17. **blanket impl 覆盖 `?Sized`**：注意对象/切片
18. **方法解析歧义**：inherent 方法优先于 trait 方法
19. **trait 对象向上转型限制**：需要显式设计
20. **async fn in trait 直接 dyn**：不兼容，需要 boxed future

## 完整示例

见 `45_trait_advanced.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/ADVANCED/45_trait进阶/45_trait_advanced.rs" -o run.exe
./run.exe
```

示例共 12 行输出，覆盖：默认方法/覆盖、supertrait + 泛型边界、sealed trait、
blanket impl、扩展 trait、插件 API、`Box<dyn Greet>` 对象安全与
`where Self: Sized` 方法。

## 练习

1. 写一个带默认方法的 trait，并覆盖其中一个实现。
2. 用 supertrait 组合 `Named` 与 `Greet`，写泛型函数调用。
3. 用私有 `Sealed` 模块实现 sealed trait，并解释外部为什么不能实现。
4. 写 `impl<T: Display> Show for T`，再尝试为具体类型实现，观察 E0119。
5. 给 `i32` 写扩展 trait，添加 `double()`/`is_even()`。
6. 在 trait 里加 `fn finish(self) where Self: Sized`，验证 `dyn` 仍可用。
7. 写一个含泛型方法的 trait，验证它不能作为 `dyn Trait`（E0038）。
8. 解释 blanket impl 对下游定制的影响，并给出 newtype 替代方案。

## 参考

- The Rust Programming Language: 第 10.2 节「trait」、第 19.2 节「高级 trait」
- The Rust Reference: [Traits](https://doc.rust-lang.org/reference/items/traits.html)
- Rust API Guidelines: [Future proofing](https://rust-lang.github.io/api-guidelines/future-proofing.html)
- 错误索引：[E0038](https://doc.rust-lang.org/error_codes/E0038.html)、
  [E0119](https://doc.rust-lang.org/error_codes/E0119.html)
