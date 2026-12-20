# Step 2 · 56 天 Rust 开源仓库源码路线图

每天 19:00（Asia/Shanghai）推进一个单元。每周一个仓库，先读 `00-primer.md`，最后一天用综合实验复盘。`✅` 表示课文和实验已交付并验证，`—` 表示待交付。

源码版本核对日期：**2026-12-15**。所有源码引用以表中固定 tag/提交为准；日更不追上游最新版，升级固定版本另做一次明确修订。表中的“主题路径”对应 `day-NNN-<主题路径>/`，完成前不预建空目录。当周首课连同 `00-primer.md` 一起交付。每次任务结束前必须清理构建目录和二进制产物；`step2/` 内最终不得留下这类文件或目录。

| 周 | 项目 | 固定版本 | 周目录 | 核心问题 |
|---|---|---|---|---|
| 01 | [Serde](https://github.com/serde-rs/serde) | [v1.0.230](https://github.com/serde-rs/serde/releases/tag/v1.0.230) · MSRV 1.71 | `week-01-serde` | 同一类型如何适配多种格式，而派生宏不把格式知识写死？ |
| 02 | [Tokio](https://github.com/tokio-rs/tokio) | [tokio-1.54.2](https://github.com/tokio-rs/tokio/releases/tag/tokio-1.54.2) · MSRV 1.85 | `week-02-tokio` | Future 如何被调度、唤醒，并在 IO、定时器与取消之间正确推进？ |
| 03 | [Rayon](https://github.com/rayon-rs/rayon) | [v1.12.0](https://github.com/rayon-rs/rayon/releases/tag/v1.12.0) · MSRV 1.80 | `week-03-rayon` | 安全的 Rust 如何拆分顺序迭代，并让空闲线程窃取工作而不破坏结果？ |
| 04 | [Tower](https://github.com/tower-rs/tower) | [tower-0.5.3](https://github.com/tower-rs/tower/releases/tag/tower-0.5.3) · MSRV 1.64 | `week-04-tower` | 请求穿过任意组合的中间件时，就绪与背压如何沿链路传播？ |
| 05 | [redb](https://github.com/cberner/redb) | [v5.0.1](https://github.com/cberner/redb/releases/tag/v5.0.1) · MSRV 1.90 | `week-05-redb` | 纯 Rust 的嵌入式数据库如何把事务、页布局与崩溃一致性变成可验证的边界？ |
| 06 | [rustls](https://github.com/rustls/rustls) | v0.23.49 · MSRV 1.71 | `week-06-rustls` | 如何把不可信的字节流变成受认证的明文，并让每步握手失败都可定位？ |
| 07 | [Wasmtime](https://github.com/bytecodealliance/wasmtime) | [v48.0.11](https://github.com/bytecodealliance/wasmtime/releases/tag/v48.0.11) · MSRV 1.95 | `week-07-wasmtime` | 宿主如何把不可信的 WebAssembly 限制在可验证、可中断、可计量的边界内？ |
| 08 | [rust-analyzer](https://github.com/rust-lang/rust-analyzer) | [2026-12-14](https://github.com/rust-lang/rust-analyzer/releases/tag/2026-12-14) · MSRV 1.98 | `week-08-rust-analyzer` | 编辑器每次只改一个字符，IDE 如何只重算必要部分却给出正确语义？ |

---

## W1 · Serde

> 源码基线：v1.0.230 · 提交 [`0233d4172335`](https://github.com/serde-rs/serde/tree/0233d417233589e5429d6235cacdb93d738d543a) · MSRV 1.71。traits 与数据模型位于 `serde_core`，派生宏位于 `serde_derive`。

**本周问题**：一个类型如何同时兼容多种数据格式，而派生宏又不把格式知识写死？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 01 | Serde 数据模型与格式契约 | `data-model` | 用轨迹 serializer 记录结构体、枚举和 Option 的调用序列，对照自描述与长度前缀格式 | — |
| 02 | Visitor、Seed 与借用生命周期 | `visitor-and-borrowing` | 把同一输入读成 `&str`、`String`、`Cow`，观察 Visitor 分支、错误和借用失败 | — |
| 03 | derive(Serialize) 展开与泛型边界 | `derive-serialize` | 对照手写 `Serialize` 与 derive，检查字段跳过、泛型包装和 bound 推断 | — |
| 04 | derive(Deserialize) 与四种枚举表示 | `derive-enums` | 覆盖外部/内部/相邻/无标签四种枚举表示，记录 `rename`、`default`、`skip`、`flatten` 的成功与报错 | — |
| 05 | 泛型约束、远程派生与 no_std | `bounds-and-no-std` | 构造泛型 newtype、远程派生和 `serde(transparent)`，解释编译错误；验证 `serde_core` 的 no_std 构建 | — |
| 06 | 自描述、flatten 与不可信输入 | `format-boundaries` | 比较直接字段与 `flatten` 的缓冲/分配，喂入坏输入并说明格式层与数据模型层各负责什么 | — |
| 07 | **周复盘**：最小格式适配器 | `format-adapter-lab` | 实现最小自定义格式，序列化含枚举、Option 和借用的结构；用轨迹与往返测试定位一处失败 | — |

## W2 · Tokio

> 源码基线：tokio-1.54.2 · 提交 [`6eb667dfcfb2`](https://github.com/tokio-rs/tokio/tree/6eb667dfcfb290b906e40949bb2eccf27a6212fc) · MSRV 1.85。

**本周问题**：`Future` 如何变成被调度的任务，IO 与定时器如何唤醒它，取消和关闭又如何在边界上收尾？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 08 | Future、任务与 Waker | `future-task-waker` | 记录 spawn、waker、JoinHandle drop 的 poll/wake/drop 顺序，对照手写 Future | — |
| 09 | 多线程调度与工作窃取 | `multi-thread-scheduler` | 2 个 worker 下混合长任务与短任务，观察本地队列、注入队列和任务被窃取的时点 | — |
| 10 | IO driver 与就绪唤醒 | `io-driver-readiness` | 本地 TCP 读/写就绪，追 registration 到 scheduled_io 的注册、唤醒和注销 | — |
| 11 | 时间轮、Sleep 与 Interval | `timers` | 暂停时间比较 Sleep、Interval 的 missed-tick 策略，验证取消和截止时间 | — |
| 12 | Blocking pool 与 spawn_blocking | `blocking-pool` | 用 2 个 blocking 线程压满队列，证明异步 worker 仍能推进并观察关闭等待 | — |
| 13 | 取消、abort 与运行时关闭 | `cancellation-and-shutdown` | 在 await 点 drop/abort 任务，记录析构、资源释放、`select` 取消安全和 `Runtime::shutdown_timeout` | — |
| 14 | **周复盘**：任务与定时器最小运行时 | `mini-runtime-lab` | 实现最小单线程运行时（任务/waker、定时器、JoinHandle 取消），与 Tokio 行为对照并验证不丢唤醒 | — |

## W3 · Rayon

> 源码基线：v1.12.0 · 提交 [`c9ced185ae35`](https://github.com/rayon-rs/rayon/tree/c9ced185ae3508246a9eb70c8407a1199bb1b77f) · MSRV 1.80。`rayon-core` 管线程池与工作窃取，根 crate 管并行迭代器。

**本周问题**：顺序迭代怎样被切成任务，空闲线程怎样窃取工作，而借用、顺序和 panic 语义仍保持正确？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 15 | ParallelIterator 与 Producer/Consumer | `parallel-iterator-plumbing` | 打印 split 轨迹，改变长度与阈值，解释 IndexedParallelIterator 与 unindexed 的差别 | — |
| 16 | Registry、Job 与工作窃取 | `work-stealing-registry` | 2–4 线程池混合长短任务，记录本地队列、窃取、睡眠和唤醒 | — |
| 17 | join、scope 与借用边界 | `join-and-scope` | 用 `scope` 修改不相交切片，对照 scoped thread；验证 panic 传播与借用检查 | — |
| 18 | 桥接、收集与并行开销 | `bridge-and-overhead` | 扫描数据规模与线程数，找串行/并行收益交叉点；比较 `collect` 的顺序、复制和内存 | — |
| 19 | panic、取消与线程池生命周期 | `panic-and-lifecycle` | 组合任务 panic、latch 完成和线程池 drop，确认其他任务与清理的语义 | — |
| 20 | 嵌套并行、共享写与热点 | `parallel-patterns` | 对比嵌套并行、共享写、过度切分；比较自定义池与全局池的争用 | — |
| 21 | **周复盘**：可复现的并行 map/reduce | `parallel-pipeline-lab` | 组合切分、scope、窃取与 panic 语义，实现确定性 map/reduce，测 1/2/4 线程加速比和阈值 | — |

## W4 · Tower

> 源码基线：tower-0.5.3 · 提交 [`4b0a6b0e688b`](https://github.com/tower-rs/tower/tree/4b0a6b0e688bd177eb2c9c97f5268dd9703c66fc) · MSRV 1.64。核心 trait 在 `tower-service`，中间件在 `tower`。

**本周问题**：一个请求穿过任意组合的中间件时，就绪、并发、重试和背压怎样沿链路传播？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 22 | Service 契约与就绪背压 | `service-and-readiness` | 构造延迟就绪服务，验证 `poll_ready` → `call` 契约、错误传播与 `oneshot` | — |
| 23 | Layer、Stack 与中间件顺序 | `layer-composition` | 用 `ServiceBuilder` 叠加多个 Layer，核对构造顺序、请求/响应顺序和 Clone/类型边界 | — |
| 24 | Buffer 与队列边界 | `buffer-backpressure` | 容量 1 的 Buffer + 慢服务，记录 `poll_ready` 等待、排队上限和 worker 退出 | — |
| 25 | 并发/速率限制、超时与拒绝 | `limits-and-timeouts` | 2 个并发槽 + 超时 + rate limit，对比排队与 load shed，验证取消释放许可 | — |
| 26 | 重试预算与对冲 | `retry-and-hedge` | 注入瞬时错误，记录请求克隆成本、重试放大、预算耗尽与 hedge 的额外成本 | — |
| 27 | 负载均衡、发现与 ready cache | `load-balancing-discovery` | 两个端点延迟/错误不同，观察 P2C 选择、端点上下线与未就绪端点的隔离 | — |
| 28 | **周复盘**：可组合的韧性服务栈 | `resilient-service-lab` | 组合 Buffer、并发/速率限制、超时、重试或拒绝、P2C；注入慢请求、错误和端点摘除，输出可解释指标 | — |

## W5 · redb

> 源码基线：v5.0.1 · 提交 [`5b78ec8227d4`](https://github.com/cberner/redb/tree/5b78ec8227d473b9db7cc85e91befc460df82c98) · MSRV 1.90。文件格式与提交策略见 `docs/design.md`，实现重点在 `src/tree_store/` 与 `src/transactions.rs`。

**本周问题**：纯 Rust 的嵌入式数据库如何把事务、页布局、回收和崩溃恢复做成可验证的边界？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 29 | 事务生命周期与 MVCC 可见性 | `transactions-mvcc` | 并发读事务与写事务，验证旧快照可见、提交可见、abort 不可见和长读者的钉住效果 | — |
| 30 | COW B+ 树与页分配 | `cow-btree` | 顺序/随机插入、覆盖、删除，记录根页与文件大小变化，解释 B+ 树分裂和 COW 分配 | — |
| 31 | 页布局、提交槽与校验和 | `page-layout` | 解析 `.redb` 文件头 512 字节：页大小、god byte、两个提交槽、根页号、校验和 | — |
| 32 | 提交协议与崩溃状态 | `commit-crash-safety` | 在写页、翻主槽、fsync 之间保存文件快照，逐个打开并判断旧/新状态与校验结果 | — |
| 33 | 读者钉住、空间回收与 savepoint | `readers-and-savepoints` | 长读事务下文件增长与回收；persistent savepoint 跨重启保留并可回滚 | — |
| 34 | 范围扫描、类型与损坏检测 | `ranges-and-corruption` | 对照 BTreeMap 的范围扫描与键排序；自定义键类型和损坏数据上的错误路径 | — |
| 35 | **周复盘**：崩溃快照矩阵 | `crash-snapshot-lab` | 实现提交切点快照矩阵，证明每个切点只能恢复旧或新的一致状态；组合回收与 savepoint 实验 | — |

## W6 · rustls

> 源码基线：v0.23.49 · 提交 [`b2228364e2f5`](https://github.com/rustls/rustls/tree/b2228364e2f5165f81be82d9d1e8f871a22cf190) · MSRV 1.71。协议状态机在 `rustls/src/conn.rs`，握手在 `client/hs.rs` 与 `server/hs.rs`，记录层在 `record_layer.rs` 与 `msgs/deframer/`。

**本周问题**：TLS 如何把不可信的字节流变成受认证的明文，并把每步握手失败定位到可处理的错误？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 36 | Connection 状态机与显式 IO | `connection-state-machine` | 用内存管道驱动客户端/服务端，手工 `read_tls`/`process_new_packets`/`write_tls`，记录状态迁移 | — |
| 37 | 握手消息、转录哈希与 Finished | `handshake-transcript` | 记录 TLS 1.3 握手消息和转录哈希；篡改 Finished，定位第一个被拒绝的点 | — |
| 38 | 分帧、记录层与碎片 | `record-deframing` | 逐字节、跨记录喂入握手与数据，验证分帧、缓冲、长度限制和错误位置 | — |
| 39 | 套件协商与 CryptoProvider 边界 | `crypto-provider-boundary` | 切换 ring/aws-lc-rs provider 与套件/版本配置，记录协商成功与失败及密钥阶段 | — |
| 40 | 证书校验与信任边界 | `certificate-verification` | 注入过期、错名、未知 CA 和 SNI/ALPN 情况，把证书错误映射到 alert | — |
| 41 | Stream 与 unbuffered 缓冲边界 | `buffered-and-unbuffered` | 比较 `StreamOwned` 与 unbuffered 路径在部分读写中的缓冲、所有权和拷贝 | — |
| 42 | **周复盘**：有界 TLS 记录泵 | `tls-record-pump-lab` | 实现有界内存 TLS 记录泵，注入分段、坏证书、超长记录和 close_notify，输出失败到 alert 映射与缓冲上限 | — |

## W7 · Wasmtime

> 源码基线：v48.0.11 · 提交 [`4a166e807614`](https://github.com/bytecodealliance/wasmtime/tree/4a166e807614dfd4fd21a7deff9b53983e1b7651) · MSRV 1.95。核心运行时在 `crates/wasmtime/src/runtime/`，编译后端在 `cranelift/` 与 `winch/`，WASI 在 `crates/wasi/`。

**本周问题**：宿主如何把不受信任的 WebAssembly 限制在可验证、可中断、可计量的边界内？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 43 | Engine、Module、Store 与 Instance | `engine-store-instance` | 同一 Module 在两个 Store 中实例化；记录编译/实例化成本、所有权与 Send 约束 | — |
| 44 | 校验、编译与函数入口 | `validation-and-compilation` | 对照 WAT 语法错误、类型错误和非法指令的拒绝阶段；追踪 `Module::new` 到编译函数入口 | — |
| 45 | 线性内存、增长与越界 | `linear-memory-bounds` | 越界读写触发 trap，`memory.grow` 后访问新页；核对宿主 Memory 视图与边界 | — |
| 46 | 宿主调用、trap 与 Store 复用 | `host-calls-and-traps` | 导出函数调用 Rust 函数再回调 Wasm；比较 typed/untyped API，trap 后继续使用 Store | — |
| 47 | Fuel、Epoch 与中断预算 | `fuel-and-epoch` | 死循环分别由 fuel 耗尽和 epoch 中断终止；记录消耗、唤醒延迟与错误类型 | — |
| 48 | WASI 能力与宿主边界 | `wasi-capabilities` | 同一 guest 在有无 preopen、环境变量和网络授权下访问宿主资源，验证能力边界 | — |
| 49 | **周复盘**：沙箱插件运行器 | `sandboxed-runner-lab` | 组合模块加载、宿主函数、内存/燃料/epoch 限制与 WASI preopen，注入死循环、越界与越权访问 | — |

## W8 · rust-analyzer

> 源码基线：2026-12-14 · 提交 [`ff273878e461`](https://github.com/rust-lang/rust-analyzer/tree/ff273878e4617eb21b16406673b1fa4faa5b6632) · MSRV 1.98。分层架构说明见 `docs/book/src/contributing/architecture.md`；语法树、HIR、IDE 与 LSP 分别在 `crates/syntax`、`crates/hir-*`、`crates/ide`、`crates/rust-analyzer`。

**本周问题**：编辑器每次只改一个字符，IDE 如何在不重算全世界的条件下给出正确的语义结果？

| Day | 专题 | 主题路径 | 验收问题 | 状态 |
|---|---|---|---|---|
| 50 | 分层架构与无损语法树 | `syntax-tree-layers` | 解析带语法错误的 Rust 片段，遍历无损 CST，定位错误节点；说明 parser、syntax、HIR 的边界 | — |
| 51 | 输入、文件变更与快照 | `inputs-and-snapshots` | 模拟编辑、增删文件，应用 Change 到快照；验证旧快照不变和范围/偏移映射 | — |
| 52 | HIR、名称解析与宏展开 | `hir-and-name-resolution` | 对含 use、模块和宏的小 crate 追一次路径解析，标出 ItemTree、DefMap、Body 和宏展开边界 | — |
| 53 | Salsa 查询、依赖追踪与失效 | `incremental-queries` | 统计改函数体、改签名、改无关文件后各查询的重算集合，验证函数体编辑不使全局数据失效 | — |
| 54 | 类型推断、诊断与源范围 | `type-inference-diagnostics` | 对泛型调用、方法解析和错误表达式追类型推断；解释未知类型诊断如何回映到源码范围 | — |
| 55 | IDE 功能与 LSP 请求生命周期 | `ide-lsp-request-lifecycle` | 从 hover/goto_definition 请求追到 main loop、快照、ide 查询和取消路径 | — |
| 56 | **周复盘**：最小增量分析后端 | `incremental-ide-lab` | 实现最小增量分析后端（快照、查询、失效、跳转/诊断），用编辑矩阵证明正确性与局部重算 | — |

---

## 使用说明

- **状态**：`✅` 表示课文和实验已验证交付；`—` 表示待交付。取表中第一个 `—` 单元继续。
- **每周顺序**：先读该周 `00-primer.md`，再读前六天机制，最后一天做组合复盘。没有导读不进入该周第一课。
- **源码坐标**：课文链接使用固定提交、文件路径和符号名，例如 `crates/.../worker.rs: Worker::run`；不把“最新 main”当证据。
- **实验依赖**：默认是独立 Cargo 项目，精确版本依赖，`Cargo.lock` 随课文提交。复现上游机制不要求克隆整个仓库。
- **文件预算**：单个代码文件不超过 600 行；超过按职责拆分，`main` 只保留入口和场景。
- **验证**：用仓库外的 `CARGO_TARGET_DIR` 构建，记录 `rustc --version`、测试命令、实际输出和未覆盖范围；完成后更新本表与根 README 的进度。
- **目录清洁（硬性）**：每次任务结束时，`step2/` 内不能留下 `target/`、临时上游克隆、下载缓存或任何二进制产物；构建目录放在仓库外并在结束前删除，构建失败也清理。未通过清洁检查不把状态改成 `✅`。检查命令见 [README.md](README.md#目录清洁硬性)。
- **W7/W8 工具链**：Wasmtime 周至少 Rust 1.95，rust-analyzer 周至少 Rust 1.98。开始前执行 `rustup update stable`，以周导读记录的实测版本为准。

## 当前进度

**总进度：0 / 56（核心 0 / 48，周复盘 0 / 8）**

| 阶段 | 周 | 核心单元 | 核心完成 | 周复盘完成 | 最大收获（一句话） |
|---|---|---|---|---|---|
| 1 | W1–W2（Serde、Tokio） | 12 + 2 复盘 | 0 / 12 | 0 / 2 | |
| 2 | W3–W4（Rayon、Tower） | 12 + 2 复盘 | 0 / 12 | 0 / 2 | |
| 3 | W5–W6（redb、rustls） | 12 + 2 复盘 | 0 / 12 | 0 / 2 | |
| 4 | W7–W8（Wasmtime、rust-analyzer） | 12 + 2 复盘 | 0 / 12 | 0 / 2 | |
