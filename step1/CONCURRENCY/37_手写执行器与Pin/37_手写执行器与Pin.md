# 第 37 课 · 手写执行器与 Pin

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`37_executor_and_pin.rs`

## 一、底层原理

### 37.1 执行器的职责

Future 是惰性的状态机，必须有人反复 `poll` 它。执行器（executor）负责：

1. 保存所有待运行的任务（task）
2. 从队列取出任务，调用 `poll`
3. `Pending` 时注册 waker；waker 被调用后把任务重新入队
4. `Ready` 时完成任务

两种形态：

| 形态 | 例子 | 特点 |
|---|---|---|
| 单 future 阻塞驱动 | `block_on` | 简单；一次只跑一个 |
| 多任务执行器 | tokio、async-std | 任务队列 + waker + IO reactor |

### 37.2 `Waker` 与 `Wake`

`Waker` 是执行器给 Future 的"回电号码"：

```rust
pub struct Waker { /* data + vtable */ }
```

- `wake()` 消耗 waker，`wake_by_ref()` 借用
- waker 必须可以在**任意线程**调用（`Send + Sync`）
- 底层是 `RawWaker` + `RawWakerVTable`（`clone`/`wake`/`wake_by_ref`/`drop`），
  手写需要 unsafe
- 标准库提供安全的 `Wake` trait：实现 `wake(self: Arc<Self>)` 即可

```rust
struct Task { /* ... */ }

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        self.queue.lock().unwrap().push_back(self);
    }
}
```

`Waker::from(Arc<Task>)` 会生成一个调用 `Task::wake` 的 waker。

### 37.3 任务队列执行器

最小多任务执行器：

```rust
type Queue = Arc<Mutex<VecDeque<Arc<Task>>>>;

struct Task {
    future: Mutex<Pin<Box<dyn Future<Output = ()> + Send>>>,
    queue: Queue,
}
```

- `spawn`：把 future 装箱、`Box::pin`、包成 `Arc<Task>`，入队
- `run`：循环 `pop_front`，调用 `task.poll()`
- `poll`：构造 waker，`future.as_mut().poll(&mut cx)`
- `wake`：把 `Arc<Task>` 重新入队

细节：

- `Task::poll` 持有 future 的 `Mutex`；`wake` 只锁队列，不会死锁
- `run` 弹出任务后立即释放队列锁，避免 poll 期间持锁
- 任务完成后再次被 wake 会重复入队；生产执行器要加 `completed` 状态防止重复 poll
- 这个执行器没有 IO/timer/reactor，只能跑"自己会醒"的 Future

### 37.4 `Pin` 为什么存在

`async` 生成的状态机可能**自引用**：

```
struct FutureState {
    buffer: [u8; 1024],
    read_future: ReadFuture,   // 内部指针指向 buffer
}
```

如果 `FutureState` 在内存中移动，内部指针就悬垂。`Pin<&mut T>` 的契约是：

> 从 pin 开始到 drop 为止，`T` 的地址不会改变（除非 `T: Unpin`）。

所以 `Future::poll` 接收 `Pin<&mut Self>`，而不是 `&mut Self`。

`Pin` 的关键 API：

| API | 要求 | 用途 |
|---|---|---|
| `Pin::new(&mut T)` | `T: Unpin` | 安全地 pin 一个可移动类型 |
| `Pin::new_unchecked` | unsafe | 承诺之后不再移动 |
| `Box::pin(value)` | 无 | 堆上固定 |
| `pin!(value)` | 无 | 栈上固定 |
| `pin.get_ref()` | 无 | 读取 `&T` |
| `pin.get_mut()` | `T: Unpin` | 拿到 `&mut T` |
| `pin.as_mut()` | 无 | 重新借用 `Pin<&mut T>` |

### 37.5 `Unpin` 与 `PhantomPinned`

- `Unpin` 是 auto trait：表示"即使被 pin，也可以安全移动"
- 绝大多数普通类型（`i32`、`String`、`Vec`）都是 `Unpin`
- `async` 块/Future 通常**不是** `Unpin`
- `PhantomPinned` 是零大小标记，用来让类型**不实现** `Unpin`：

```rust
struct Pinned {
    value: i32,
    _pin: PhantomPinned,
}
```

`Pin::new(&mut Pinned { ... })` 会编译失败（E0277），必须用 `Box::pin` 或 `pin!`。

### 37.6 结构化 pin（structural pinning）

如果结构体某个字段需要被 pin，必须保证：

- 字段只在 pin 状态下被访问
- `Drop` 不移动该字段
- 不提供会移动字段的 `&mut` 访问

手写投影需要 `unsafe { self.map_unchecked_mut(|s| &mut s.field) }`；
更安全的做法是用 `pin-project` crate 的 `#[pin_project]`。

### 37.7 生产执行器

| 特性 | 手写示例 | tokio |
|---|---|---|
| 任务队列 | ✅ | ✅ |
| 多线程 work-stealing | ❌ | ✅ |
| IO reactor（epoll/IOCP） | ❌ | ✅ |
| 定时器 | ❌ | ✅ |
| 取消/超时 | ❌ | ✅ |
| 公平性/预算 | ❌ | ✅ |
| `spawn_blocking` | ❌ | ✅ |

手写执行器适合理解原理；生产直接用 tokio/async-std/smol。

## 二、具体语法

### 38.1 `Pin` 基础

```rust
let mut value = 5;
let pinned = Pin::new(&mut value);   // i32: Unpin
println!("{}", *pinned);
```

- `Pin::new` 只接受 `Unpin` 类型
- `Pin<&mut T>` 实现 `Deref`（读取）
- `Pin<Box<T>>` 拥有堆上的固定值

### 38.2 `pin!` 与 `Box::pin`

```rust
let mut future = std::pin::pin!(async { 1 });
let pinned = Box::pin(async { 2 });
```

- `pin!` 固定在栈上，零分配
- `Box::pin` 固定在堆上，可返回/存进结构体
- 两者都返回 `Pin<...>`

### 38.3 `PhantomPinned`

```rust
struct Pinned {
    value: i32,
    _pin: PhantomPinned,
}

let pinned = Box::pin(Pinned { value: 7, _pin: PhantomPinned });
let value = pinned.as_ref().get_ref().value;
```

- `PhantomPinned` 零大小
- 让 `Pinned` 不实现 `Unpin`
- `get_ref()` 可以读取，`get_mut()` 不行

### 38.4 `Task` 与 `Waker`

```rust
impl Wake for Task {
    fn wake(self: Arc<Self>) {
        let queue = Arc::clone(&self.queue);
        queue.lock().unwrap().push_back(self);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let queue = Arc::clone(&self.queue);
        queue.lock().unwrap().push_back(Arc::clone(self));
    }
}
```

- 先克隆 queue，避免"移动 self 时仍借用 self.queue"
- `wake` 消耗 `Arc<Self>`；`wake_by_ref` 克隆
- waker 可能被任意线程调用，队列必须线程安全

### 38.5 `Task::poll`

```rust
fn poll(self: &Arc<Self>) {
    let waker = Waker::from(Arc::clone(self));
    let mut context = Context::from_waker(&waker);
    let mut future = self.future.lock().unwrap();
    let _ = future.as_mut().poll(&mut context);
}
```

- 每次 poll 创建 waker（也可以缓存）
- `future` 是 `Pin<Box<dyn Future>>`，`as_mut()` 得到 `Pin<&mut dyn Future>`
- poll 结果 `Ready` 后应标记任务完成，避免再次 poll

### 38.6 执行器

```rust
struct Executor { queue: Queue }

impl Executor {
    fn spawn<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let boxed: Pin<Box<dyn Future<Output = ()> + Send>> = Box::pin(future);
        let task = Arc::new(Task {
            future: Mutex::new(boxed),
            queue: Arc::clone(&self.queue),
        });
        self.queue.lock().unwrap().push_back(task);
    }

    fn run(&self) {
        while let Some(task) = self.queue.lock().unwrap().pop_front() {
            task.poll();
        }
    }
}
```

- 需要 `Send + 'static`，因为 `Task` 要作为 `Waker` 跨线程
- `run` 会一直跑到队列为空
- 没有公平性/预算，长任务会饿死其他任务

### 38.7 `unsafe` pin 投影（进阶）

```rust
struct Wrapper<T> {
    field: T,
}

impl<T> Wrapper<T> {
    fn field(self: Pin<&mut Self>) -> Pin<&mut T> {
        // SAFETY: field 不会被移动；Wrapper 的 Drop 不移动 field
        unsafe { self.map_unchecked_mut(|this| &mut this.field) }
    }
}
```

- 必须满足结构化 pin 的规则
- 优先用 `pin-project` 宏生成
- 错误使用会导致 UB

## 三、实际应用与最佳实践

### 39.1 多任务执行器

```rust
for (id, remaining) in [(1, 1), (2, 2), (3, 3)] {
    executor.spawn(TaskFuture { ... });
}
executor.run();
// completed = [(1,1), (2,2), (3,3)], polls = 6
```

- 任务按 FIFO 轮转；Pending 的任务被 waker 重新入队
- 每个任务实际 poll 次数等于它的"剩余步数"
- 执行器本身不产生时间片，任务必须自己让出

### 39.2 在自写执行器上跑 async 管道

```rust
executor.spawn(async move {
    *slot.lock().unwrap() = Some(process(4).await);
});
executor.run();
```

- async 块被装箱成 future
- 管道内部的 `.await` 都通过同一个 waker 唤醒
- 适合验证执行器/唤醒逻辑的正确性

### 39.3 最佳实践清单

1. **理解 `Pin` 契约**：pin 后不移动（除非 `Unpin`）
2. **优先 `pin!`/`Box::pin`**，少用 `new_unchecked`
3. **`PhantomPinned` 表达"不可移动"**
4. **结构化 pin 用 `pin-project`**
5. **waker 必须线程安全且可重复调用**
6. **`Pending` 后一定安排唤醒**
7. **poll 期间不要持有队列锁**
8. **任务完成后防止重复 poll**
9. **生产用 tokio/async-std**，手写只用于学习
10. **执行器任务不要阻塞**

## 常见陷阱

1. **pin 后移动 `!Unpin` 值**：UB；安全代码由编译器阻止
2. **`Pin::new` 用在 `!Unpin` 类型（E0277）**：用 `Box::pin`/`pin!`
3. **`Pin::get_mut` 用在 `!Unpin`**：编译失败
4. **`pin!` 后移动变量**：编译错误/借用冲突
5. **`Pending` 后不 wake**：任务永久挂起
6. **waker 在任务完成后仍入队**：重复 poll，可能 panic
7. **poll 时持有队列锁**：wake 需要队列锁 → 死锁
8. **手动 `RawWaker` vtable 写错**：泄漏/双重释放/UB
9. **任务 future 不是 `Send`**：`Arc<Task>` 不能作为 `Waker`；需 LocalSet/RawWaker
10. **执行器无公平性**：一个任务占满 CPU
11. **任务内阻塞**：整个执行器停摆
12. **任务 panic 杀死执行器线程**：生产要 catch_unwind/隔离
13. **`Box::pin` 分配开销**：热路径可考虑 `pin!`
14. **`Unpin` bound 过强**：拒绝合法的 async future
15. **错误的 pin 投影**：字段被移动 → UB
16. **`Drop` 移动 pinned 字段**：破坏契约
17. **`wake_by_ref` 与 `wake` 混用错误**：多克隆/少克隆
18. **`Waker::will_wake` 用于优化**：比较的是底层任务身份
19. **执行器关闭时丢弃任务**：Future drop 即取消，注意清理
20. **以为执行器会并行**：单线程执行器只是并发，不是并行

## 完整示例

见 `37_executor_and_pin.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/CONCURRENCY/37_手写执行器与Pin/37_executor_and_pin.rs" -o run.exe
./run.exe
```

示例共 9 行输出，覆盖：`Pin::new`、`pin!` 栈上固定、`PhantomPinned`、
任务队列执行器（3 个任务、6 次 poll）、自定义 `Wake` waker，以及在执行器上
跑 async 管道。

## 练习

1. 用 `Pin::new` 固定一个 `i32`，读取并修改它。
2. 用 `pin!` 固定一个 async 块并手动 poll。
3. 定义 `PhantomPinned` 结构体，验证它不能 `Pin::new`。
4. 扩展示例执行器：任务完成后不再重复入队。
5. 给执行器加 `spawn` 返回值/完成通知。
6. 写一个 `TaskFuture`，模拟需要 N 次 poll 的 IO 操作。
7. 用 `Box::pin` 返回 `Pin<Box<dyn Future<Output = i32> + Send>>`。
8. 解释 `Pin` 的 drop 保证，以及为什么 `!Unpin` 类型不能 `get_mut`。

## 参考

- [Asynchronous Programming in Rust](https://rust-lang.github.io/async-book/)
  （Task Wakeups、Pin）
- std 文档：[`std::pin`](https://doc.rust-lang.org/std/pin/index.html)、
  [`std::task`](https://doc.rust-lang.org/std/task/index.html)
- [Tokio Tutorial](https://tokio.rs/tokio/tutorial)
- crate：`pin-project`、`futures`、`tokio`
- 错误索引：[E0277](https://doc.rust-lang.org/error_codes/E0277.html)
