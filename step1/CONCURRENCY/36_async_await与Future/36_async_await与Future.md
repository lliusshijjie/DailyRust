# 第 36 课 · async/await 与 Future 的本质

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`36_async_await_future.rs`

## 一、底层原理

### 36.1 `async` 是状态机语法糖

```rust
async fn add(left: i32, right: i32) -> i32 {
    left + right
}
```

编译器大致生成：

```rust
fn add(left: i32, right: i32) -> impl Future<Output = i32> {
    async move { left + right }
}
```

- 调用 `add(1, 2)` **不会执行函数体**，只创建一个 Future
- Future 内部是一个**状态机**：每个 `.await` 是一个状态/暂停点
- 状态机保存跨 `.await` 的局部变量，所以 Future 的大小在编译期确定
- `async` 本身不创建线程、不需要运行时；它只描述"可暂停的计算"

### 36.2 `Future` / `Poll` / `Context` / `Waker`

```rust
pub trait Future {
    type Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output>;
}

pub enum Poll<T> {
    Ready(T),
    Pending,
}
```

- `poll` 被调用一次，Future 就"推进"一次
- `Ready(value)`：完成，返回结果
- `Pending`：暂时没完成，**必须保证之后会调用 waker**，否则执行器永远不知道要重试
- `Pin<&mut Self>`：保证 Future 在内存中的地址不移动（见 36.4）
- `Context` 提供 `Waker`，`waker.wake()`/`wake_by_ref()` 通知执行器"可以再 poll 了"

执行器（executor）的核心循环：

```text
loop {
    match poll(future, cx) {
        Ready(value) => return value,
        Pending => park/等待 waker,
    }
}
```

标准库**只有 trait，没有执行器**；实际项目用：

- `futures::executor::block_on`
- `tokio` 运行时（`#[tokio::main]`、`tokio::spawn`）
- `async-std`/`smol`/`pollster`
- 嵌入式：`embassy` 等

### 36.3 `.await` 的展开

```rust
let value = double(10).await;
```

大致等价于：

```rust
let mut future = double(10);
loop {
    match future.poll(cx) {
        Ready(value) => break value,
        Pending => return Pending,   // 把控制权交回执行器
    }
}
```

- `.await` 只能出现在 `async` 上下文（`async fn`/`async` 块）
- 遇到 `Pending`，当前任务让出线程；执行器可以跑别的任务
- 恢复时从暂停点继续，局部变量由状态机保存
- 跨 `.await` 的借用要满足生命周期；`async move` 常用于把所有权移入 Future

### 36.4 `Pin` 与 `Unpin`（下一课展开）

`async` 生成的 Future 可能**自引用**（状态机字段指向自己的其他字段）。
如果 Future 在内存中移动，自引用指针会悬垂，所以 `poll` 接收 `Pin<&mut Self>`：

- `Pin<P>` 保证被指向的值在 pin 期间不能移动
- `Unpin` 是"可以安全移动"的标记 trait；大多数普通类型是 `Unpin`
- `async` 块/Future 通常 **不是** `Unpin`
- 两种固定方式：
  - `std::pin::pin!(future)`：固定在栈上
  - `Box::pin(future)`：固定在堆上，也能变成 `Pin<Box<dyn Future>>`

### 36.5 async vs 线程

| | 线程 | async |
|---|---|---|
| 调度 | OS 抢占式 | 执行器协作式 |
| 切换成本 | 较高（内核） | 较低（用户态状态机） |
| 并行 | 真并行 | 单执行器内并发；多执行器可并行 |
| 阻塞调用 | 只阻塞该线程 | 会阻塞整个执行器线程 |
| 适用 | CPU 密集/阻塞 IO | 大量并发 IO |

**不要在 async 里做阻塞操作**（`thread::sleep`、阻塞 IO、长时间 CPU 计算）：

- 它会卡住执行器线程，其他任务无法推进
- CPU 密集用 `spawn_blocking`/专用线程池
- 异步 IO 用运行时提供的 async API（tokio 的 `AsyncRead` 等）

### 36.6 取消

- 丢弃 Future 就是取消：它不会再被 poll
- 取消只发生在 **`.await` 暂停点**；两次 await 之间的同步代码会跑完
- `async fn` 没有 async `Drop`；清理逻辑放在 `Drop` 实现里
- `select!` 取消未完成分支时，要注意"取消安全"（下一课/第 39 课）

### 36.7 `Send` 与 `async`

`async` 生成的 Future 是否 `Send`，取决于**跨 `.await` 持有的值**：

```rust
async {
    let guard = mutex.lock().unwrap();
    something().await;      // guard 跨 await -> Future 不是 Send
}
```

- `tokio::spawn` 要求 `Future + Send + 'static`
- `MutexGuard` 不是 `Send`，跨 await 会导致编译失败
- 解决：缩小 guard 作用域、用 `tokio::sync::Mutex`、或用 `LocalSet`

### 36.8 生态

| 需求 | crate |
|---|---|
| 组合子（`join!`/`select!`/`Stream`） | `futures` |
| 运行时、IO、定时器 | `tokio` / `async-std` / `smol` |
| 最小 `block_on` | `pollster` |
| trait 中的 async（旧编译器） | `async-trait` |
| 并发数据结构 | `tokio::sync`、`dashmap` |

Rust 1.75 起支持 trait 中的 `async fn`（AFIT），但 `dyn Trait` 的 async 方法仍有限制。

## 二、具体语法

### 37.1 手写 `Future`

```rust
struct Countdown {
    remaining: u32,
    polls: Arc<AtomicUsize>,
}

impl Future for Countdown {
    type Output = usize;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<usize> {
        let this = self.get_mut();
        this.polls.fetch_add(1, Ordering::Relaxed);

        if this.remaining == 0 {
            return Poll::Ready(this.polls.load(Ordering::Relaxed));
        }
        this.remaining -= 1;
        if this.remaining == 0 {
            Poll::Ready(this.polls.load(Ordering::Relaxed))
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}
```

- 每次 `poll` 推进一次状态
- 返回 `Pending` 前必须安排唤醒（这里是 `wake_by_ref`）
- `get_mut` 需要 `Self: Unpin`；自引用 Future 要用 `Pin` 投影（进阶）

### 37.2 `async fn` 与 `async` 块

```rust
async fn double(value: i32) -> i32 {
    value * 2
}

let future = async {
    let value = 1;
    value + 2
};
```

- `async fn` 返回匿名 Future
- `async` 块可以捕获环境；`async move` 移动捕获
- 两者都是惰性的

### 37.3 `.await`

```rust
async fn pipeline(value: i32) -> i32 {
    let doubled = double(value).await;
    doubled + 1
}
```

- 顺序等待：`double` 完成后才继续
- 需要在同一 future 内并发，用 `join!`/`try_join!`（下一课）

### 37.4 最小 `block_on`

```rust
struct ThreadWaker(thread::Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);

    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}
```

- `poll` 返回 `Pending` 时 `park`，waker 调 `unpark` 唤醒
- `unpark` 有"令牌"语义：先 unpark 后 park 也会立即返回，避免丢失唤醒
- 生产环境用成熟执行器，不要手写

### 37.5 `poll_fn` 与 `ready!`

```rust
let value = block_on(poll_fn(|cx| {
    // ...
    Poll::Ready(11)
}));
```

- `poll_fn` 把 `FnMut(&mut Context) -> Poll<T>` 变成 Future
- `ready!(future.poll(cx))` 在 Pending 时直接返回，Ready 时取值
- 适合写底层适配器

### 37.6 `Box::pin`

```rust
let boxed: Pin<Box<dyn Future<Output = i32>>> = Box::pin(async { 9 });
let value = block_on(boxed);
```

- 堆上固定，适合 trait 对象/递归/返回类型不统一
- 有分配成本；能静态分发就静态分发

### 37.7 `async move`

```rust
let text = String::from("hello");
let future = async move { text.len() };
```

- 把捕获值移动进 Future
- 之后原变量不可用
- 适合 `'static` 任务（如 `tokio::spawn`）

### 37.8 trait 中的 async

```rust
trait Repository {
    async fn load(&self, id: u64) -> Result<String, String>;
}
```

- Rust 1.75+ 支持 AFIT
- `dyn Repository` 不能直接调用 async 方法；需要 `async-trait` 或返回 `Pin<Box<dyn Future>>`

## 三、实际应用与最佳实践

### 38.1 顺序异步管道

```rust
async fn process(id: u32) -> Result<u32, String> {
    let raw = fetch(id).await;
    parse(raw).await
}
```

- `.await` 是顺序的；每一步依赖上一步
- 需要并发时用 `join!`/`try_join!`，而不是依次 await
- 错误用 `Result` + `?` 传播

### 38.2 惰性与取消

```rust
let future = async {
    touched.set(true);
    1
};
drop(future);   // 不会执行，touched 仍为 false
```

- 创建 Future 不等于执行
- drop 即取消；清理放 `Drop`
- 取消安全：被取消时资源是否处于一致状态

### 38.3 执行器边界

- 在 `main`/命令处理的最外层调用 `block_on` 或 `#[tokio::main]`
- 不要在 async 内部再 `block_on`（可能死锁/panic）
- 库代码返回 Future，不自己驱动
- 阻塞/CPU 密集用 `spawn_blocking`

### 38.4 最佳实践清单

1. **async 是惰性的**，创建后必须 poll/await
2. **不要在 async 里阻塞**
3. **用成熟执行器**，不要手写 `block_on` 上生产
4. **`Pending` 必须安排唤醒**
5. **跨 await 不要持非 `Send` guard**
6. **需要并发用 `join!`/`select!`，不是顺序 await**
7. **取消只在 await 点发生**
8. **递归 async 要 `Box::pin`**
9. **库返回 Future，边界层驱动**
10. **用 `Pin` 理解自引用 Future**

## 常见陷阱

1. **调用 async fn 不 await**：Future 被丢弃，什么也不发生（`must_use` 警告）
2. **在 async 里 `thread::sleep`/阻塞 IO**：卡住整个执行器
3. **以为 std 有执行器**：没有；需要 tokio/futures/smol
4. **在 async 里 `block_on`**：嵌套运行时可能 panic/死锁
5. **`Pending` 后不唤醒**：任务永远挂起
6. **丢失唤醒**：先检查条件再注册 waker 的竞态
7. **非 `Send` 值跨 `.await`**：`tokio::spawn` 编译失败
8. **`MutexGuard` 跨 await**：Future 不是 `Send`
9. **递归 async fn 不 boxing**：编译错误（无限大小）
10. **以为 drop 会执行 async 清理**：没有 async Drop
11. **取消发生在同步代码中间**：不会；只在 await 点
12. **顺序 await 当并发**：总耗时是累加
13. **`select!` 分支不取消安全**：可能丢数据/半状态
14. **poll 已 Ready 的 Future**：行为未定义/panic，不要重复 poll
15. **忘记 `Pin`**：自引用 Future 移动导致 UB（安全代码通常由编译器阻止）
16. **async trait 对象直接 dyn**：需要 `async-trait`/boxed future
17. **async 里用 `?` 但返回类型不匹配**：Future 的 Output 必须是 Result
18. **block_on 嵌套**：自定义执行器可能死锁
19. **定时器精度/公平性**：依赖运行时
20. **CPU 密集任务占满执行器**：用线程池/`spawn_blocking`

## 完整示例

见 `36_async_await_future.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/CONCURRENCY/36_async_await与Future/36_async_await_future.rs" -o run.exe
./run.exe
```

示例共 13 行输出，覆盖：手写 `Countdown` Future 与 poll 次数、`block_on`
执行器（`Wake` + `park/unpark`）、async 惰性、`async fn`、`.await` 管道、
`async move`、`Pin<Box<dyn Future>>`、`poll_fn`、顺序异步管道与 drop 取消。

## 练习

1. 手写一个 `Countdown` Future，实现 `Future` 并在 `block_on` 中驱动。
2. 用 `Wake` + `park/unpark` 实现最小 `block_on`。
3. 写一个 `async fn` 管道：读取 ID → 查询 → 解析，用 `?` 传播错误。
4. 用 `poll_fn` 实现一个"重试 3 次后成功"的 Future。
5. 验证 async 惰性：创建 Future 后不 poll，副作用不执行。
6. 用 `async move` 把 `String` 移入 Future，返回长度。
7. 用 `Box::pin` 返回 `Pin<Box<dyn Future<Output = i32>>>`。
8. 解释为什么 `MutexGuard` 跨 `.await` 会让 Future 不是 `Send`。

## 参考

- [Asynchronous Programming in Rust](https://rust-lang.github.io/async-book/)
- std 文档：[`std::future`](https://doc.rust-lang.org/std/future/index.html)、
  [`std::task`](https://doc.rust-lang.org/std/task/index.html)
- [Tokio Tutorial](https://tokio.rs/tokio/tutorial)
- crate：`futures`、`tokio`、`async-std`、`smol`、`pollster`、`async-trait`
- 错误索引：[E0277](https://doc.rust-lang.org/error_codes/E0277.html)
