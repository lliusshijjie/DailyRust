# 第 47 课 · FFI 与 #[repr(C)]

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`47_ffi_and_repr_c.rs`

## 一、底层原理

### 47.1 FFI 与 ABI

FFI（Foreign Function Interface）让 Rust 与其他语言（主要是 C）互相调用：

```rust
unsafe extern "C" {
    fn c_function(input: i32) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_function(input: i32) -> i32 {
    input + 1
}
```

- `extern "C"` 指定 **C ABI**（调用约定、参数传递、返回值）
- `#[no_mangle]` 禁止符号名被 mangle，让 C 能按名字链接
- edition 2024 要求 `unsafe extern` 块与 `#[unsafe(no_mangle)]`
- Rust 默认 ABI 是 `extern "Rust"`，**不稳定**；跨语言必须显式 `extern "C"`
- 其他 ABI：`extern "system"`（Windows API）、`extern "stdcall"`、`extern "fastcall"` 等

### 47.2 `#[repr(C)]` 布局

Rust 默认布局（`repr(Rust)`）允许编译器重排字段、优化大小，**不保证**字段顺序。
FFI 结构体必须用 `#[repr(C)]`：

```rust
#[repr(C)]
struct PointC {
    x: u8,
    y: u64,
    z: u8,
}
```

在 x86_64 上：

| 字段 | 偏移 |
|---|---|
| `x` | 0 |
| `y` | 8（x 后填充 7 字节） |
| `z` | 16 |
| 总大小 | 24（对齐 8） |

相关属性：

| 属性 | 作用 |
|---|---|
| `#[repr(C)]` | C 布局，字段顺序固定 |
| `#[repr(transparent)]` | 与唯一非 ZST 字段同布局/ABI |
| `#[repr(align(N))]` | 提高对齐（cache line/原子） |
| `#[repr(packed)]` | 紧凑但可能未对齐，慎用 |
| `#[repr(u8)]`/`#[repr(i32)]` | 枚举判别值类型 |
| `#[repr(C)]` enum | C enum（通常是 `int`，4 字节） |

`offset_of!` 可以在编译期/运行期检查偏移：

```rust
offset_of!(PointC, y);   // 8
```

### 47.3 类型映射

| C 类型 | Rust 类型 |
|---|---|
| `int` | `c_int`（`core::ffi`）或 `i32` |
| `unsigned int` | `c_uint`/`u32` |
| `char` | `c_char`（有符号性依赖平台） |
| `size_t` | `usize`/`c_size_t` |
| `void*` | `*mut c_void` |
| 函数指针 | `extern "C" fn(...) -> ...` |
| 字符串 | `*const c_char` + `CStr`/`CString` |

FFI 不安全（`improper_ctypes` 警告）的类型：

- `String`、`Vec<T>`、`&str`、`&[T]`、trait 对象、闭包
- 带析构的 Rust 类型（除非明确约定）
- `bool` 与 C `_Bool` 大小通常一致，但跨 C++ 要小心
- Rust `char` 是 4 字节 Unicode 标量，C `char` 是 1 字节

`Option<extern "C" fn>` 利用空指针 niche，与函数指针同大小：

```rust
size_of::<Option<Callback>>() == size_of::<Callback>()
```

### 47.4 字符串

C 字符串是 **NUL 结尾的字节序列**，不一定是 UTF-8：

```rust
let c_string = CString::new("hello").expect("no interior NUL");
let pointer = c_string.as_ptr();

// SAFETY: 指针来自存活的 CString，NUL 结尾
let borrowed = unsafe { CStr::from_ptr(pointer) };
let text = borrowed.to_str().unwrap();
```

- `CString::new` 拒绝内部 `\0`
- `CStr::from_ptr` 要求 NUL 结尾、指针有效、生命周期覆盖使用期
- `to_str` 做 UTF-8 校验；`to_bytes` 拿原始字节
- `CString::into_raw`/`from_raw` 用于所有权转移
- Windows 路径/宽字符用 `OsString`/`OsStr`，不是 `CString`

### 47.5 所有权与内存

FFI 边界必须明确：**谁分配、谁释放、用什么分配器**。

```rust
let boxed = Box::new(7);
let raw = Box::into_raw(boxed);

// SAFETY: raw 来自 Box::into_raw，只 from_raw 一次
let recovered = unsafe { Box::from_raw(raw) };
```

- `Box::into_raw` 放弃所有权；必须有人 `from_raw` 收回并释放
- `Vec::from_raw_parts(ptr, len, cap)` 的 `len`/`cap` 必须与分配时一致
- `String::from_raw_parts` 同理
- `CString::into_raw`/`from_raw` 配对
- C 分配的内存必须由 C 释放；Rust 分配的内存由 Rust 释放
- 不要用 `free` 释放 `Box`，也不要用 `Box::from_raw` 释放 `malloc`

### 47.6 panic、unwind 与 FFI

- 让 panic **穿过** `extern "C"` 边界是未定义行为（现代 Rust 会 abort）
- 在导出的 `extern "C"` 函数内部用 `catch_unwind` 捕获 panic，返回错误码
- `panic = "abort"` 下没有 unwind，直接终止
- C 侧抛异常穿过 Rust 栈同样危险；不要混用异常机制

```rust
#[unsafe(no_mangle)]
pub extern "C" fn safe_entry() -> i32 {
    match std::panic::catch_unwind(|| {
        // 可能 panic 的逻辑
    }) {
        Ok(_) => 0,
        Err(_) => -1,
    }
}
```

### 47.7 两个调用方向

**Rust 调用 C**：

```rust
#[link(name = "m")]
unsafe extern "C" {
    fn sqrt(value: f64) -> f64;
}
```

- 用 `build.rs`/`cc` crate 编译 C 代码
- 链接系统库用 `#[link]`
- 调用在 `unsafe` 块里，检查返回值/errno

**C 调用 Rust**：

```rust
#[unsafe(no_mangle)]
pub extern "C" fn rust_add(left: i32, right: i32) -> i32 {
    left + right
}
```

- 生成 C 头文件用 `cbindgen`
- 不要把 Rust 类型直接暴露给 C；用 `repr(C)` 结构体 + 原始指针
- panic 必须在边界内捕获

### 47.8 工具

| 工具 | 用途 |
|---|---|
| `bindgen` | C 头文件 → Rust FFI 声明 |
| `cbindgen` | Rust → C/C++ 头文件 |
| `cc` | build.rs 里编译 C |
| `libc` | 平台 C 类型/函数绑定 |
| `libloading` | 运行期动态加载 |
| sanitizers | 检测越界/UB（部分支持 FFI） |
| Miri | **不支持** FFI，不能用于验证 C 交互 |

## 二、具体语法

### 48.1 `repr(C)` 结构体

```rust
#[repr(C)]
struct PointC {
    x: u8,
    y: u64,
    z: u8,
}

size_of::<PointC>();          // 24
offset_of!(PointC, y);        // 8
```

- 字段顺序固定，padding 按 C 规则
- 不要假设 `repr(Rust)` 的布局

### 48.2 `extern "C"` 与导出

```rust
unsafe extern "C" {
    fn c_function(input: i32) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_add(left: i32, right: i32) -> i32 {
    left + right
}
```

- 声明外部函数用 `unsafe extern`（edition 2024）
- 导出函数用 `#[unsafe(no_mangle)]` + `extern "C"`
- 符号名冲突要避免；可用 `#[export_name = "..."]`

### 48.3 函数指针

```rust
type Callback = extern "C" fn(i32) -> i32;

extern "C" fn double(value: i32) -> i32 { value * 2 }

let callback: Callback = double;
callback(21);   // 42
```

- 类型必须写 `extern "C" fn`
- `Option<Callback>` 与 `Callback` 同大小
- C 侧传入的函数指针也要匹配 ABI

### 48.4 `CString` / `CStr`

```rust
let c_string = CString::new("hello")?;
let borrowed = unsafe { CStr::from_ptr(c_string.as_ptr()) };
let text = borrowed.to_str()?;
```

- `CString` 拥有 NUL 结尾缓冲区
- `CStr` 借用 C 字符串，不拥有
- `to_str` 做 UTF-8 校验；失败用 `to_string_lossy`/`to_bytes`

### 48.5 `Box` 裸指针往返

```rust
let raw = Box::into_raw(Box::new(7));
let recovered = unsafe { Box::from_raw(raw) };
```

- 必须只 `from_raw` 一次
- 释放必须用同一个分配器

### 48.6 链接外部库

```rust
#[link(name = "m")]
unsafe extern "C" {
    fn sqrt(value: f64) -> f64;
}
```

- `#[link]` 指定库名
- build.rs 用 `cc` 编译并 `cargo:rustc-link-lib`
- 交叉编译注意目标平台库

### 48.7 生成头文件

```bash
cbindgen --crate my_crate --output my_crate.h
```

- C 侧需要 `#include` 的头文件
- 结构体/枚举用 `repr(C)`，函数用 `extern "C"`

## 三、实际应用与最佳实践

### 49.1 C ABI 结构体

- 字段顺序、padding、对齐都要与 C 一致
- 用 `offset_of!`/`size_of` 写测试固定布局
- 枚举用 `repr(C)` 或 `repr(u32)`，不要用默认布局
- 位域/变长数组用原始指针 + 长度表达

### 49.2 所有权转移

- 明确"谁分配、谁释放"
- Rust 分配 → Rust 释放；C 分配 → C 释放
- 提供配对的 `create`/`destroy` 导出函数
- 失败路径也要释放，避免泄漏

### 49.3 最佳实践清单

1. **跨语言只用 `repr(C)`/`repr(transparent)`**
2. **字符串用 `CString`/`CStr`，不要传 `String`**
3. **切片传指针 + 长度**
4. **导出函数用 `extern "C"` + `#[unsafe(no_mangle)]`**
5. **边界内 `catch_unwind`，不让 panic 穿过**
6. **明确分配器与释放责任**
7. **检查空指针/长度/对齐/生命周期**
8. **用 `bindgen`/`cbindgen` 减少手写错误**
9. **为布局写 `size_of`/`offset_of` 测试**
10. **Miri 不覆盖 FFI，使用 sanitizer/集成测试**

## 常见陷阱

1. **传 `String`/`Vec`/`&str` 给 C**：不是 FFI-safe
2. **忘记 NUL 结尾**：`CStr::from_ptr` 越界读
3. **`CString` 内部有 `\0`**：`CString::new` 返回 Err
4. **`CStr::from_ptr` 生命周期错误**：指针悬垂
5. **双重释放/分配器不匹配**：堆损坏
6. **只转移不释放**：内存泄漏
7. **panic 穿过 `extern "C"`**：UB/abort
8. **假设 `repr(Rust)` 布局**：字段可能重排
9. **`repr(C)` 忘记 padding**：结构体大小/偏移错
10. **枚举 repr 不匹配**：C 侧按 `int` 读，Rust 按 `u8` 写
11. **`bool`/`char` 大小混淆**：C `char` 1 字节，Rust `char` 4 字节
12. **函数指针 ABI 不匹配**：C 调用 Rust 函数崩溃
13. **`#[no_mangle]` 符号冲突**：链接错误/覆盖
14. **edition 2024 忘记 `unsafe extern`/`#[unsafe(no_mangle)]`**
15. **空指针当有效指针**：解引用崩溃
16. **长度与缓冲区不匹配**：越界
17. **varargs 处理错误**：ABI 限制
18. **跨线程共享 C 指针**：线程安全未定义
19. **bindgen 生成的结构体未核对布局**
20. **用 Miri 验证 FFI**：不支持，得到假阴性

## 完整示例

见 `47_ffi_and_repr_c.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/ADVANCED/47_FFI与reprC/47_ffi_and_repr_c.rs" -o run.exe
./run.exe
```

示例共 11 行输出，覆盖：`repr(C)` 大小/偏移、`repr(transparent)`、`repr(u8)` 与
`repr(C)` enum、`extern "C"` 函数指针、`#[unsafe(no_mangle)]` 导出、
`CString`/`CStr`、`Box::into_raw`/`from_raw` 所有权往返、可空函数指针 niche。

## 练习

1. 定义 `#[repr(C)]` 结构体，用 `size_of`/`offset_of!` 验证布局。
2. 写一个 `extern "C" fn`，通过函数指针调用。
3. 用 `#[unsafe(no_mangle)]` 导出 `rust_add`，并用 `cbindgen` 生成头文件（写命令）。
4. 用 `CString`/`CStr` 完成 Rust → C 字符串传递的往返。
5. 用 `Box::into_raw`/`from_raw` 实现 `create`/`destroy` 配对。
6. 在导出的 `extern "C"` 函数里用 `catch_unwind` 兜住 panic。
7. 写一个 `#[repr(u8)]` 枚举和一个 `#[repr(C)]` 枚举，比较大小。
8. 解释为什么不能把 `Vec<T>` 直接传给 C，以及正确做法。

## 参考

- The Rustonomicon: [FFI](https://doc.rust-lang.org/nomicon/ffi.html)
- std 文档：[`std::ffi`](https://doc.rust-lang.org/std/ffi/index.html)
- Rust Reference: [External blocks](https://doc.rust-lang.org/reference/items/external-blocks.html)
- crate：`bindgen`、`cbindgen`、`cc`、`libc`、`libloading`
- 工具：ASan/TSan（部分支持 FFI）
