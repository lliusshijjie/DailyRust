# 第 40 课 · unsafe Rust 基础：裸指针、unsafe fn 与安全抽象

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`40_unsafe_basics.rs`

## 一、底层原理

### 40.1 `unsafe` 解锁的五种能力

`unsafe` 不是"关闭安全检查"，它只解锁五类操作：

| 能力 | 例子 |
|---|---|
| 解引用裸指针 | `*const T` / `*mut T` |
| 调用 `unsafe fn`/方法 | `ptr::read`、`slice::get_unchecked` |
| 访问/修改 `static mut` | 全局可变状态 |
| 实现 `unsafe trait` | `Send`/`Sync`、自定义契约 |
| 访问 `union` 字段 | 读取非活跃字段 |

edition 2024 还要求：

- `unsafe extern "C" { ... }`（外部函数声明）
- `#[unsafe(no_mangle)]` 等 unsafe attribute

**`unsafe` 块不会关闭借用检查、类型检查、生命周期检查**。它只把"这几条
编译器无法验证的规则"交给你来保证。

### 40.2 安全边界与契约

Rust 的核心承诺：**安全代码不会产生未定义行为（UB）**。

- 安全函数：任何安全调用都不会 UB
- `unsafe fn`：调用者必须满足文档里的 `# Safety` 前置条件
- `unsafe` 块：作者必须证明块内操作满足安全前提
- 安全抽象：用 `unsafe` 实现，但对外暴露安全 API，并维持不变量

写 unsafe 代码的黄金规则：

1. 每个 `unsafe` 块配 `// SAFETY:` 注释，说明为什么满足前提
2. `unsafe fn` 必须有 `# Safety` 文档
3. 尽量缩小 unsafe 块，只包住真正危险的操作
4. 用安全抽象封装，不让不变量泄漏给调用方
5. 用 Miri/clippy/审查验证

### 40.3 裸指针

```rust
let value = 42;
let ptr: *const i32 = &value;
let read = unsafe { *ptr };
```

- `*const T`/`*mut T` 没有生命周期、没有别名保证，可以是 null/悬垂/未对齐
- 从引用/`Box` 创建时，指针带有 **provenance**（来源信息）
- 解引用要求：非空、对齐、指向已初始化且存活的 `T`、遵守别名规则
- 指针算术（`ptr.add(n)`）只在同一分配内有效
- `ptr::addr_of!`/`addr_of_mut!` 可以在不创建引用的情况下取字段地址，
  对未初始化/`static mut` 很重要
- 把指针转成整数再转回来可能丢失 provenance；用 `addr`/`with_addr` 等 API

`NonNull<T>` 是"非空裸指针"的包装：

- 保证非空，`Option<NonNull<T>>` 与指针同大小（niche）
- 仍然不是 `Send`/`Sync`；解引用仍是 unsafe
- 常用于 `Box`/`Vec` 的内部实现

### 40.4 未定义行为（UB）清单

常见 UB：

| 类别 | 例子 |
|---|---|
| 悬垂指针 | 指向已释放的 `Box` |
| 双重释放 | 两个 `Box` 拥有同一指针 |
| 数据竞争 | 多线程无同步读写同一内存 |
| 非法值 | `bool` 不是 0/1、`char` 非法、引用为 null |
| 未初始化 | 读取未写入的 `MaybeUninit` |
| 别名违规 | `&mut` 与 `&` 同时存在并交叉使用 |
| 越界 | 指针算术/`get_unchecked` 越界 |
| 未对齐 | 用错误对齐的指针读取 `u64` |
| 错误 union 字段 | 读到无效位模式（如 `bool`） |
| FFI 展开 | 让 panic 穿过 `extern "C"` 边界 |

"能编译、能运行"不等于"没有 UB"；UB 可能被优化器放大成任意行为。

### 40.5 `static mut` 与替代方案

```rust
static mut COUNTER: u32 = 0;

unsafe {
    COUNTER += 1;   // 需要 unsafe，且容易数据竞争
}
```

- `static mut` 的引用（`&COUNTER`）会产生别名问题；`static_mut_refs` lint 会警告
- edition 2024 更严格；优先避免
- 替代：
  - 只读：`static`/`const`
  - 原子：`AtomicUsize` 等
  - 一次性初始化：`OnceLock`/`LazyLock`
  - 需要锁：`Mutex`/`RwLock`
  - 线程本地：`thread_local!`

### 40.6 `unsafe fn` 与安全抽象

```rust
/// # Safety
///
/// `ptr` 必须非空、对齐，并指向一个已初始化的 `i32`。
unsafe fn read_raw(ptr: *const i32) -> i32 {
    // SAFETY: 调用者保证指针有效
    unsafe { *ptr }
}
```

- `unsafe fn` 的函数体在 edition 2024 仍需要 `unsafe` 块（`unsafe_op_in_unsafe_fn`）
- 安全包装负责检查前置条件，把 `unsafe` 关在里面：

```rust
fn read_checked(ptr: *const i32) -> Option<i32> {
    if ptr.is_null() { None } else { Some(unsafe { read_raw(ptr) }) }
}
```

- 标准库的 `Vec`/`String`/`Mutex`/`Rc` 都是"内部 unsafe、外部安全"的典范
- 安全抽象必须维持不变量：只要调用方只用安全 API，就不会 UB

### 40.7 `unsafe trait`

```rust
unsafe trait Trusted {}

struct Marker;

unsafe impl Trusted for Marker {}
```

- `unsafe trait` 表示"实现者要满足安全契约"
- 最典型的是 `Send`/`Sync`：手写 `unsafe impl` 要证明线程安全
- 实现 `unsafe trait` 用 `unsafe impl`；调用方可以安全地依赖契约
- 不要为了"能编译"随手 `unsafe impl Send`

### 40.8 `MaybeUninit` / `UnsafeCell` / `union`

**`MaybeUninit<T>`**：表示可能未初始化的内存。

```rust
let mut slot = MaybeUninit::<i32>::uninit();
slot.write(99);
let value = unsafe { slot.assume_init() };
```

- `write` 是安全的；`assume_init` 是 unsafe，要求已经初始化
- `assume_init_read` 会移动值；`assume_init_drop` 负责 drop
- 不要用 `mem::zeroed()` 初始化"零不是合法值"的类型（如 `&T`、`NonZero`）

**`UnsafeCell<T>`**：内部可变性的唯一合法底层原语。

- `&UnsafeCell<T>` 允许修改 `T`（通过 `get()` 拿裸指针）
- `UnsafeCell<T>` 不是 `Sync`；`Cell`/`RefCell`/`Mutex` 都建立在它之上
- 自己封装时要保证别名规则与线程安全

**`union`**：

```rust
union Bits { integer: u32, float: f32 }

let bits = Bits { integer: 0x3f80_0000 };
let float = unsafe { bits.float };
```

- 字段必须是 `Copy` 或 `ManuallyDrop`
- 读取非活跃字段是 unsafe；位模式必须对目标类型有效
- 主要用于 FFI/底层布局；普通业务用 enum

### 40.9 工具链

| 工具 | 用途 |
|---|---|
| `cargo miri test` | 解释执行，检测 UB/别名/越界 |
| `cargo clippy` | `undocumented_unsafe_blocks` 等 lint |
| `cargo geiger` | 统计依赖里的 unsafe |
| ThreadSanitizer | 数据竞争检测（nightly） |
| `loom` | 并发模型检查 |
| 代码审查 | 最后一道防线 |

Miri 有局限：FFI、部分内联汇编、弱内存序并发、未支持的系统调用；不能替代审查。

## 二、具体语法

### 41.1 裸指针读写

```rust
let value = 42;
let ptr = &value as *const i32;
let read = unsafe { *ptr };

let mut value = 42;
let ptr = &mut value as *mut i32;
unsafe { *ptr += 1; }
```

- 创建指针本身是安全的；解引用才需要 unsafe
- 确保指针指向的对象在解引用时仍然存活
- 不要同时保留会违反别名的 `&mut`

### 41.2 `unsafe fn` + 安全包装

```rust
unsafe fn read_raw(ptr: *const i32) -> i32 {
    unsafe { *ptr }
}

fn read_checked(ptr: *const i32) -> Option<i32> {
    if ptr.is_null() { None } else { Some(unsafe { read_raw(ptr) }) }
}
```

- `# Safety` 写清调用者义务
- 安全包装做尽可能多的检查
- 无法完全检查的前提要在文档里写明

### 41.3 `NonNull`

```rust
let mut value = 7;
let ptr = NonNull::from(&mut value);
let read = unsafe { ptr.as_ref() };
```

- 非空保证；`Option<NonNull<T>>` 零额外空间
- `as_ref`/`as_mut` 是 unsafe
- 适合内部数据结构，不适合普通业务

### 41.4 `MaybeUninit`

```rust
let mut slot = MaybeUninit::<i32>::uninit();
slot.write(99);
let value = unsafe { slot.assume_init() };
```

- 先 `write` 再 `assume_init`
- 对需要 Drop 的类型，确保只 drop 一次
- 数组初始化用 `MaybeUninit::uninit_array`（不稳定）/`[const { MaybeUninit::uninit() }; N]`

### 41.5 `UnsafeCell` 安全封装

```rust
struct CellLike<T> {
    value: UnsafeCell<T>,
}

impl<T: Copy> CellLike<T> {
    fn get(&self) -> T {
        unsafe { *self.value.get() }
    }

    fn set(&self, value: T) {
        unsafe { *self.value.get() = value; }
    }
}
```

- `T: Copy` 避免返回引用导致别名
- 类型不实现 `Sync`，不能跨线程共享
- 对外只暴露安全方法，不变量由封装保证

### 41.6 `union`

```rust
union Bits {
    integer: u32,
    float: f32,
}

let bits = Bits { integer: 0x3f80_0000 };
let float = unsafe { bits.float };
```

- 读之前确认位模式合法
- 非 `Copy` 字段要 `ManuallyDrop`
- 普通场景优先 enum

### 41.7 `unsafe trait`

```rust
unsafe trait Trusted {}

struct Marker;

unsafe impl Trusted for Marker {}
```

- 契约写在 trait 文档里
- 实现者承担安全责任
- `Send`/`Sync` 是最常见的 unsafe trait

### 41.8 原子 `static`

```rust
static REQUESTS: AtomicUsize = AtomicUsize::new(0);

REQUESTS.fetch_add(1, Ordering::Relaxed);
```

- 不可变 `static` + 内部可变性（原子）是安全全局状态
- 避免 `static mut`
- 需要复杂初始化用 `OnceLock`

## 三、实际应用与最佳实践

### 42.1 安全抽象：CellLike

```rust
let cell = CellLike::new(10);
cell.set(cell.get() + 1);
```

- 对外 API 完全是安全的
- unsafe 只出现在两个方法内部，且条件明确
- `T: Copy` + 不实现 `Sync`，保证别名/线程安全

### 42.2 FFI 边界

```rust
unsafe extern "C" {
    fn c_function(input: i32) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_function(input: i32) -> i32 { ... }
```

- edition 2024 的 `extern` 块与 `no_mangle` 需要 `unsafe`
- 不要在 FFI 边界 panic；用 `catch_unwind` 包住
- 指针参数要检查 null/对齐/生命周期
- 用 `#[repr(C)]` 保证布局

### 42.3 最佳实践清单

1. **unsafe 块尽量小**，只包危险操作
2. **每个 unsafe 块写 `// SAFETY:`**
3. **`unsafe fn` 写 `# Safety`**
4. **优先安全抽象**，不变量封装在内部
5. **用 Miri/clippy/审查**验证
6. **避免 `static mut`**，用原子/`OnceLock`/`Mutex`
7. **`MaybeUninit` 先写后读**
8. **`union` 只用于 FFI/底层**
9. **`unsafe impl Send/Sync` 必须有证明**
10. **FFI 边界不 panic、检查指针**

## 常见陷阱

1. **以为 unsafe 关闭借用检查**：它只解锁五类操作
2. **解引用 null/悬垂指针**：UB
3. **`&mut` 别名违规**：同时存在共享引用并交叉使用
4. **`static mut` 取引用**：`static_mut_refs` 警告，易数据竞争
5. **`MaybeUninit::assume_init` 前没写入**：UB
6. **`mem::zeroed()` 用于非零合法类型**：UB
7. **union 读错字段**：位模式无效
8. **`unsafe impl Send` 没证明**：跨线程数据竞争
9. **指针转整数再转回**：丢失 provenance
10. **越界指针算术**：UB
11. **未对齐读取**：UB
12. **double free / `ptr::read` 重复拥有**：UB
13. **`transmute` 大小/布局不匹配**：UB
14. **unsafe fn 体不加 unsafe 块**：edition 2024 lint
15. **安全包装漏检查**：把 UB 暴露给安全调用方
16. **忘记 `# Safety` 文档**：调用者不知道前提
17. **FFI 边界 panic**：未定义行为/进程终止
18. **Miri 没跑**：UB 潜伏
19. **`UnsafeCell` 封装成 `Sync` 却没同步**：数据竞争
20. **只靠"测试通过"判断 unsafe 正确**：UB 可能不触发

## 完整示例

见 `40_unsafe_basics.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/ADVANCED/40_unsafe基础/40_unsafe_basics.rs" -o run.exe
./run.exe
```

示例共 12 行输出，覆盖：裸指针读写、`unsafe fn` + 安全包装、`NonNull`、
`MaybeUninit`、`union`、`unsafe trait`、`UnsafeCell` 实现的 `CellLike`，
以及原子 `static`。

## 练习

1. 用裸指针读取并修改一个栈上的 `i32`，写 `SAFETY` 注释。
2. 写一个 `unsafe fn` + 安全包装，处理空指针。
3. 用 `NonNull` 包装一个 `Box<i32>`，读取值。
4. 用 `MaybeUninit` 初始化一个数组的前 3 个元素。
5. 用 `UnsafeCell` 实现 `CellLike<T>`，并解释为什么不能实现 `Sync`。
6. 用 `union` 查看 `f32` 的位模式。
7. 写一个 `unsafe trait` + `unsafe impl`，并在文档里写清契约。
8. 用 `cargo miri test` 跑一个 unsafe 示例（只写命令，不要求本机安装）。

## 参考

- The Rust Programming Language: 第 19.1 节「Unsafe Rust」
- The Rustonomicon：[Meet Safe and Unsafe](https://doc.rust-lang.org/nomicon/meet-safe-and-unsafe.html)
- std 文档：[`std::ptr`](https://doc.rust-lang.org/std/ptr/index.html)、
  [`MaybeUninit`](https://doc.rust-lang.org/std/mem/union.MaybeUninit.html)、
  [`UnsafeCell`](https://doc.rust-lang.org/std/cell/struct.UnsafeCell.html)
- 工具：`cargo miri`、`cargo geiger`、clippy `undocumented_unsafe_blocks`
- 错误索引：[E0133](https://doc.rust-lang.org/error_codes/E0133.html)
