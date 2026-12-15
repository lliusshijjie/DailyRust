# 第 38 课 · 异步组合：join 与 select

> 所需工具链：rustc 1.85+（edition 2024） ｜ 讲解：本文件 ｜ 独立代码：`38_async_join_select.rs`

## 一、底层原理

### 38.1 并发 = 同时 poll 多个 Future

`.await` 是顺序的：一个 Future 完成，才轮到下一个。

```rust
let a = first.await;    // 先等 first
let b = second.await;   // 再等 second
```

如果两个 Future 互不依赖，顺序 await 会浪费等待时间。**并发组合**的核心是
在一个 Future 里同时轮询多个子 Future：

| 组合 | 语义 | 结果 |
|---|---|---|
| `join` | 等**所有**完成 | 元组/集合 |
| `try_join` | 等所有成功，任一失败立即返回 | `Result` |
| `select` | 等**第一个**完成 | 带 index 的枚举/分支 |
| `race` | 同 select（语义化命名） | 第一个结果 |

它们都是**普通 Future**，仍然跑在同一个执行器线程上；没有创建线程，
只是把多个子 Future 的 poll 调度到同一个任务里。

### 38.2 join 的实现

手写 `join2`：

```rust
fn join2<A, B>(first: A, second: B) -> impl Future<Output = (A::Output, B::Output)>
where A: Future, B: Future,
{
    let mut first = Box::pin(first);
    let mut second = Box::pin(second);
    let mut first_output = None;
    let mut second_output = None;

    poll_fn(move |cx| {
        if first_output.is_none() {
            if let Poll::Ready(value) = first.as_mut().poll(cx) {
                first_output = Some(value);
            }
        }
        if second_output.is_none() {
            if let Poll::Ready(value) = second.as_mut().poll(cx) {
                second_output = Some(value);
            }
        }
        // 两个都完成才返回 Ready
        ...
    })
}
```

关键点：

- 每次外层 poll，把**所有未完成**的子 Future 都 poll 一遍
- 每个子 Future 把自己的 waker 注册到同一个上下文；任一子 Future 唤醒都会
  唤醒外层任务
- 某个子 Future 完成后不再 poll 它（已完成的 Future 不应重复 poll）
- 全部完成后返回组合结果

`try_join` 额外规则：任一子 Future 返回 `Err`，立即返回 `Err`，并 **drop 其余
Future**（取消它们）。

### 38.3 select 的实现

手写 `select2`：

```rust
poll_fn(move |cx| {
    if let Poll::Ready(value) = first.as_mut().poll(cx) {
        return Poll::Ready(Either::First(value));
    }
    if let Poll::Ready(value) = second.as_mut().poll(cx) {
        return Poll::Ready(Either::Second(value));
    }
    Poll::Pending
})
```

关键点：

- 按顺序 poll，先完成的胜出
- 如果两个都 Ready，**排在前面的赢**（bias）
- 返回后，未完成的 Future 被 drop → **取消**
- 想公平，需要随机化起始顺序（`tokio::select!` 默认随机；`biased;` 关闭随机）
- 如果所有分支都 Pending，外层任务挂起，等待任一 waker

### 38.4 取消与取消安全

`select` 的输家会被 drop，而 drop 发生在**任意 `.await` 暂停点**。
这就是"取消安全"问题：

- **取消安全**：Future 在任意 await 点被 drop，不会丢数据/留下半状态
- **不安全**：读了一半的数据、写到一半的协议帧、已消费但未确认的消息

例子：

- `tokio::sync::mpsc::Receiver::recv`：取消安全（没收到就不消费）
- `AsyncReadExt::read`：**不**取消安全（可能已经读走字节）
- 数据库事务：drop 可能回滚，也可能已提交

写 `select!` 时，输家分支最好是幂等/可重试的操作；否则要加保护
（缓冲、事务、确认机制）。

### 38.5 过度并发

`join!` 同时 poll 所有 Future，没有并发上限：

- 1000 个网络请求同时打出去 → 连接池/文件描述符/内存压力
- 用 `buffer_unordered(n)`/`Semaphore`/`JoinSet` 限制并发
- `select!` 适合"等最快的一个"，不适合"跑一批取前 N"

### 38.6 生态

| 需求 | std | futures | tokio |
|---|---|---|---|
| `join` | 手写/`poll_fn` | `join!`/`try_join!` | `tokio::join!`/`try_join!` |
| `select` | 手写 | `select!` | `tokio::select!` |
| 动态任务集合 | ❌ | `FuturesUnordered` | `JoinSet` |
| 超时 | ❌ | `future::timeout`（需 executor） | `tokio::time::timeout` |
| 并发限流 | ❌ | `buffer_unordered` | `Semaphore` |

标准库没有 `join!`/`select!` 宏，也没有定时器；示例用 `poll_fn` 手写等价逻辑。

## 二、具体语法

### 39.1 手写 `join2`

```rust
let (first_name, second_name) = block_on(join2(first, second));
```

- 返回 `(A::Output, B::Output)`
- 两个子 Future 都被 poll 到完成
- 子 Future 必须能安全地并存（通常 `'static` 或借用满足生命周期）

### 39.2 顺序 vs 并发

```rust
// 顺序：a 完成后才 poll b
let names = block_on(async move {
    let a = first.await;
    let b = second.await;
    (a, b)
});

// 并发：每轮同时 poll a、b
let (a, b) = block_on(join2(first, second));
```

示例里的 poll 日志：

```
sequential=["a", "a", "b", "b"]
joined=(a, b) polls=["a", "b", "a", "b"]
```

- 顺序：a 的两次 poll 连续出现，然后才是 b
- 并发：a、b 交替推进

### 39.3 手写 `select2`

```rust
match block_on(select2(async { 1 }, async { 2 })) {
    Either::First(value) => ...,
    Either::Second(value) => ...,
}
```

- 返回 `Either<A::Output, B::Output>`
- 两个都 Ready 时偏向第一个
- 输家被 drop

### 39.4 取消观察

```rust
struct CancelGuard { flag: Arc<AtomicBool> }

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.flag.store(true, Ordering::Relaxed);
    }
}
```

把 guard 放进输家 Future，select 返回后 guard drop，flag 变 true。
这验证了"select 会取消输家"。

### 39.5 `futures` / `tokio` 宏

```rust
use futures::join;
use futures::select;

let (a, b) = join!(first, second);

select! {
    value = first => ...,
    value = second => ...,
}
```

```rust
tokio::select! {
    biased;
    value = first => ...,
    value = second => ...,
    else => ...,
}
```

- `tokio::select!` 默认随机分支顺序；`biased;` 固定顺序
- 可加 `if` 前置条件；所有分支被禁用时需要 `else`
- 宏展开后同样是"poll 多个 future + drop 输家"

### 39.6 超时

```rust
let result = tokio::time::timeout(
    Duration::from_secs(3),
    fetch_data(),
).await;
```

- 超时是"select 一个未来 + 一个定时器"
- std 没有定时器；示例不演示真实时间
- 超时错误要区分"超时"与"业务错误"

## 三、实际应用与最佳实践

### 40.1 join 合并独立请求

```rust
let profile = block_on(async {
    let (name, age) = join2(fetch_name(), fetch_age()).await;
    Profile { name, age }
});
```

- 两个请求互不依赖 → 并发
- 合并后构造业务对象
- `try_join` 适合两个都可能失败的请求：任一失败立即返回，另一个被取消

### 40.2 select 抢最快结果

```rust
match block_on(select2(fetch_cache(), pending::<&'static str>())) {
    Either::First(value) => ...,
    Either::Second(value) => ...,
}
```

- 缓存与网络竞速：谁先返回用谁
- 输家取消，避免继续占用资源
- 缓存命中时网络请求应支持取消（否则浪费带宽）

### 40.3 最佳实践清单

1. **独立请求用 join，不要顺序 await**
2. **任一失败即返回用 try_join**，并确认输家可安全取消
3. **select 默认有偏**；需要公平用随机/`biased` 明确选择
4. **select 会 drop 输家**，分支必须取消安全
5. **限制并发**，不要一次 join 上千个请求
6. **给 select 加超时/else**，避免永久挂起
7. **宏需要 import**；std 没有 join!/select!
8. **动态任务集合用 FuturesUnordered/JoinSet**
9. **select 分支处理要短**，不要阻塞执行器
10. **取消后检查资源状态**（连接、文件、事务）

## 常见陷阱

1. **顺序 await 当并发**：总耗时累加
2. **join 一个永久 Pending 的 Future**：整体永不完成
3. **join 的子 Future panic**：panic 传播到外层任务
4. **try_join 忘记处理输家取消**：资源泄漏/半状态
5. **select 两个都 Ready 时以为随机**：手写实现有偏
6. **select 输家不安全取消**：丢数据/协议错乱
7. **select 没有 else**：分支全 disabled 时 panic（tokio）
8. **select 分支里持有跨 await 的借用**：宏借用规则复杂；尽量短
9. **无上限 join**：连接/内存耗尽
10. **join 里做阻塞操作**：执行器停摆
11. **std 没有 join!/select!**：需要 futures/tokio 或手写
12. **`FuturesUnordered` 忘记推进**：需要 `.next().await`
13. **`JoinSet` 不 join**：任务泄漏/结果丢失
14. **select 的超时分支没区分错误类型**
15. **取消后继续用已 drop 的资源**
16. **select 的 `if` 条件有副作用**：每次 poll 可能重复求值
17. **join 的输出顺序与 poll 顺序混淆**：结果按参数位置，不按完成顺序
18. **select 的返回值缺少分支标识**：需要 index/枚举区分
19. **嵌套 select/join 导致借用冲突**
20. **以为 join 会开线程**：仍是单线程并发

## 完整示例

见 `38_async_join_select.rs`，按 **① 原理验证 → ② 语法演示 → ③ 应用实战**
三段组织，先预测输出再运行（示例输出刻意只用 ASCII，规避 Windows 控制台编码问题）：

```bash
rustc --edition 2024 -D warnings "step1/CONCURRENCY/38_异步组合join与select/38_async_join_select.rs" -o run.exe
./run.exe
```

示例共 10 行输出，覆盖：顺序 await 与 join 的 poll 顺序对比、手写 `join2`/
`select2`、select 的 bias、pending 分支、drop 取消（`CancelGuard`）、
join 合并两个请求与 select 抢缓存结果。

## 练习

1. 手写 `join2`，用两个需要 2 次 poll 的 Future 验证交替轮询。
2. 手写 `select2`，验证两个都 Ready 时偏向第一个。
3. 实现 `try_join2`：任一 `Err` 立即返回并 drop 另一个。
4. 用 `CancelGuard` 验证 select 输家被 drop。
5. 用 `tokio::join!`/`tokio::select!` 改写示例（只写代码，不要求本机编译）。
6. 用 `tokio::time::timeout` 给请求加 3 秒超时。
7. 解释 `select!` 的取消安全，并给出一个不安全分支的例子。
8. 用 `JoinSet` 限制并发任务数（只写代码）。

## 参考

- [Asynchronous Programming in Rust](https://rust-lang.github.io/async-book/)
- crate `futures`：[`join!`](https://docs.rs/futures/latest/futures/macro.join.html)、
  [`select!`](https://docs.rs/futures/latest/futures/macro.select.html)
- Tokio：[`tokio::select!`](https://tokio.rs/tokio/tutorial/select)、
  [`JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html)
- Tokio：`time::timeout`、`sync::Semaphore`
- 错误索引：[E0277](https://doc.rust-lang.org/error_codes/E0277.html)
