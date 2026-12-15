# 第 44 课 · PhantomData、类型状态与零大小类型

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`44_phantomdata_typestate.rs`

## 一、底层原理

### 44.1 零大小类型（ZST）

编译期就知道"不占空间"的类型：

| 类型 | `size_of` | 说明 |
|---|---|---|
| `()` | 0 | unit |
| `struct Marker;` | 0 | 单元结构体 |
| `PhantomData<T>` | 0 | 标记类型 |
| `struct WithMarker { value: u32, _m: PhantomData<u64> }` | 4 | ZST 字段不影响布局 |
| `[(); 1024]` | 0 | ZST 数组 |

- ZST 字段不占空间，也不影响对齐（`PhantomData` 的 align 是 1）
- `Vec<()>` 不为人元素分配内存（长度仍可增长）
- ZST 仍然有"地址"概念：引用/指针仍要满足非空、对齐等规则
- 零大小不等于"零成本"：泛型单态化、代码生成仍可能膨胀

### 44.2 `PhantomData<T>` 的四种作用

`PhantomData<T>` 是一个零大小标记，告诉编译器"这个类型在逻辑上拥有/涉及 T"：

| 形式 | 语义 |
|---|---|
| `PhantomData<T>` | 逻辑上拥有 `T`：影响 dropck、auto traits、variance |
| `PhantomData<&'a T>` | 借用 `'a` 的 `T`：影响生命周期 variance、`Sync` |
| `PhantomData<&'a mut T>` | 可变借用：`'a` 协变、`T` 不变 |
| `PhantomData<*const T>` | 裸指针：`!Send`/`!Sync`，协变 |
| `PhantomData<*mut T>` | 裸指针：`!Send`/`!Sync`，不变 |
| `PhantomData<fn() -> T>` | 函数指针：始终 `Send + Sync`，协变 |
| `PhantomData<fn(T)>` | 函数指针：始终 `Send + Sync`，逆变 |
| `PhantomData<Cell<T>>` | 内部可变性：不变，`!Sync` |

用途：

1. **占位未使用的泛型/生命周期**：`struct Iter<'a, T> { ptr: *const T, _marker: PhantomData<&'a T> }`
2. **表达所有权/dropck**：告诉编译器"我可能 drop T"
3. **控制 auto traits**：`PhantomData<Rc<()>>` 让类型不 `Send`/`Sync`
4. **控制 variance**：选择协变/逆变/不变

### 44.3 类型状态（typestate）

把**状态编码进类型参数**，让非法状态转换在编译期失败：

```rust
struct Closed;
struct Open;

struct File<State> {
    name: &'static str,
    _state: PhantomData<State>,
}

impl File<Closed> {
    fn open(self) -> File<Open> { ... }
}

impl File<Open> {
    fn read(&self) -> String { ... }
    fn close(self) -> File<Closed> { ... }
}
```

- 状态是 ZST，运行时零开销
- 转移方法消费 `self`，返回新状态类型；旧句柄不能再用
- 方法只定义在对应状态的 `impl` 上；错误状态调用直接编译失败
- 适合协议、连接、文件、构建器、状态机

### 44.4 variance 与 dropck（进阶）

- **协变**：`PhantomData<T>`、`fn() -> T`；子类型可以替换
- **逆变**：`fn(T)`；参数位置反向
- **不变**：`Cell<T>`、`&mut T` 中的 `T`；不能替换
- **dropck**：`PhantomData<T>` 让编译器认为该类型可能 drop `T`，
  从而在 `Drop` 时检查 `T` 的生命周期是否仍然有效

自写 unsafe 集合（`Vec`/`Box` 的替代）时，`PhantomData<T>` 是声明"我拥有 T"
的标准方式；漏掉可能导致 drop 检查漏洞。

### 44.5 类型状态的设计要点

- 状态类型通常是空结构体或 enum（ZST）
- 转移方法签名：`fn next(self) -> NextState`
- 只读方法：`&self`；消费方法：`self`
- 失败转移返回 `Result<NextState, Error>`，失败时保留/丢弃原状态要明确
- 状态爆炸：状态多时用组合/泛型约束，而不是笛卡尔积式 enum
- 动态状态（运行时才知道）不能编码成类型状态；用 enum + 运行时检查

### 44.6 零成本布局

`Connection<Authenticated>` 的字段是 `String + PhantomData<Authenticated>`，
其大小与 `String` 相同：状态标记完全被编译器消除。这正是 typestate 的价值：
**编译期安全 + 运行时零成本**。

## 二、具体语法

### 45.1 `PhantomData` 基础

```rust
use std::marker::PhantomData;

struct Tagged<T> {
    value: u32,
    _marker: PhantomData<T>,
}

size_of::<Tagged<u64>>() == 4
```

- 构造：`PhantomData`、`PhantomData::<T>`
- 字段名常用 `_marker`/`_state` 避免未使用警告
- 它不拥有实际值；drop 时不会 drop `T` 的值

### 45.2 状态标记

```rust
struct Closed;
struct Open;
```

- 空结构体是 ZST；也可以 `enum State { ... }`（但会有判别值大小）
- 只为类型系统服务，不需要字段
- 如果从不构造，注意 `dead_code` 警告（构造一次或 `#[allow(dead_code)]`）

### 45.3 typestate 文件句柄

```rust
let file = File::new("data.txt");   // File<Closed>
let file = file.open();             // File<Open>
let text = file.read();
let closed = file.close();          // File<Closed>
```

- `read` 只在 `File<Open>` 上存在
- `close` 消费 `file`，之后不能再用
- 运行时没有任何状态字段/分支

### 45.4 typestate 校验

```rust
let request = Request::new("alice:30");   // Request<Unvalidated>
let request = request.validate()?;        // Request<Validated>
request.send();
```

- 校验失败返回 `Err`，不产生 `Validated`
- 只有 `Validated` 才能 `send`
- 避免"忘记校验"的运行时 bug

### 45.5 auto trait 控制

```rust
struct LocalOnly {
    _marker: PhantomData<Rc<()>>,   // !Send + !Sync
}

struct AlwaysSendSync {
    _marker: PhantomData<fn() -> Rc<()>>,  // Send + Sync
}
```

- `PhantomData<Rc<()>>` 把 `!Send`/`!Sync` 传染给外层
- `PhantomData<fn() -> T>` 是函数指针，始终 `Send + Sync`
- 选择哪种形式取决于你想表达的所有权/线程语义

### 45.6 variance 选择

```rust
PhantomData<T>          // 协变，拥有 T
PhantomData<&'a T>      // 协变，借用 T
PhantomData<&'a mut T>  // 'a 协变，T 不变
PhantomData<fn(T)>      // 逆变
PhantomData<Cell<T>>    // 不变
```

- 生命周期 API 设计要选对 variance
- 不确定时用不变形式更保守
- 这部分主要影响子类型/生命周期推导，普通业务很少直接感知

## 三、实际应用与最佳实践

### 46.1 连接状态机

```text
Disconnected --connect--> Connected --authenticate(token)--> Authenticated
```

- 每个状态一个 ZST
- `connect`/`authenticate` 消费 self
- `authenticated` 才有 `state()` 等方法
- 错误 token 返回 `Err`，不产生 `Authenticated`

### 46.2 零成本布局

```rust
size_of::<Connection<Authenticated>>() == size_of::<String>()
```

- 状态标记不占空间
- 没有运行时状态字段、没有分支判断
- 安全由编译器保证

### 46.3 最佳实践清单

1. **ZST 用于标记/状态，不用于存数据**
2. **`PhantomData` 表达所有权/借用/线程语义**
3. **typestate 转移消费 self**
4. **错误状态调用应在编译期失败**
5. **状态多时避免笛卡尔积爆炸**
6. **动态状态用 enum + 运行时检查**
7. **typestate 类型实现 `Drop` 时注意不能移出字段**
8. **公开 API 文档写清状态转移**
9. **测试覆盖合法/非法转移（非法用 compile-fail）**
10. **用 `size_of` 验证零成本**

## 常见陷阱

1. **`PhantomData<T>` 意外让类型 `!Send`**：`T = Rc` 时会传染
2. **`PhantomData<fn() -> T>` 过于宽松**：它始终 `Send + Sync`，可能不符合语义
3. **`PhantomData<*const T>` 让类型 `!Send`/`!Sync`**：若本意是线程安全，别用它
4. **variance 选错**：生命周期子类型推导出错，甚至不安全
5. **unsafe 集合漏掉 `PhantomData<T>`**：dropck 漏洞
6. **错误状态调用方法（E0599）**：这是 typestate 的预期行为，不是 bug
7. **转移后继续用旧变量（E0382）**：`self` 已被消费
8. **typestate 类型实现 `Drop`**：转移时不能移动字段，需要 `Option`/`ManuallyDrop`
9. **状态爆炸**：N 个维度组合成 N×M 个类型
10. **运行时状态硬套 typestate**：状态在运行时才确定时无法用类型表达
11. **状态标记从不构造**：`dead_code` 警告
12. **以为 ZST 没有地址**：引用/指针仍要满足有效性
13. **`PhantomData` 字段不用下划线**：未使用字段警告
14. **`PhantomData<&'a T>` 表达所有权**：它只表达借用，不表达 drop 所有权
15. **FFI 结构体里放 ZST**：C 布局没有 ZST 概念，注意 `repr(C)`
16. **typestate 错误信息离调用点远**：文档/类型别名可改善
17. **builder typestate 过度设计**：简单场景用 `Option` + 校验即可
18. **忘记 `PhantomData` 的 auto trait 影响**：跨线程编译失败/意外通过
19. **`PhantomData` 当运行时标记**：它没有值，不能存状态
20. **ZST 集合的容量语义**：`Vec<()>` 的 capacity 不是普通含义

## 完整示例

见 `44_phantomdata_typestate.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/ADVANCED/44_PhantomData类型状态/44_phantomdata_typestate.rs" -o run.exe
./run.exe
```

示例共 10 行输出，覆盖：ZST/`PhantomData` 尺寸、泛型标记布局、
`PhantomData<fn() -> Rc<()>>` 的 `Send + Sync`、文件句柄 typestate、
请求校验 typestate、连接状态机与零成本布局。

## 练习

1. 用 `size_of` 验证 `()`、`PhantomData<T>`、单元结构体都是 0。
2. 给一个带未使用泛型 `T` 的结构体加 `PhantomData<T>`。
3. 用 `PhantomData<Rc<()>>` 让类型 `!Send`，并写编译失败用例。
4. 用 `PhantomData<fn() -> T>` 让类型始终 `Send + Sync`，解释差异。
5. 实现文件句柄 typestate：`Closed -> Open -> Closed`。
6. 实现请求校验 typestate：`Unvalidated -> Validated`。
7. 实现连接状态机：`Disconnected -> Connected -> Authenticated`。
8. 解释 typestate 类型实现 `Drop` 时为什么不能直接移动字段。

## 参考

- std 文档：[`PhantomData`](https://doc.rust-lang.org/std/marker/struct.PhantomData.html)
- The Rustonomicon: [PhantomData](https://doc.rust-lang.org/nomicon/phantom-data.html)
- Rust API Guidelines: [Type safety](https://rust-lang.github.io/api-guidelines/type-safety.html)
- crate：`typed-builder`（typestate builder）
- 错误索引：[E0599](https://doc.rust-lang.org/error_codes/E0599.html)、
  [E0382](https://doc.rust-lang.org/error_codes/E0382.html)
