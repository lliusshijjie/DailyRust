# 每日 Rust 一课

从语言基础到真实开源仓库：先学会把 Rust 写对，再到真实项目里读懂所有权、任务和失败边界，做可验证的最小改动。

| 路线 | 内容 | 节奏 | 进度 | 入口 |
|---|---|---|---|---|
| Step 1 | Rust 语法原理、规则细节与工程习惯 | 已完成 | 47 / 47 课 | [课程说明与大纲](step1/README.md) |
| Step 2 | 8 个 Rust 开源仓库源码研读 | 每天 19:00（Asia/Shanghai） | 0 / 56 课 | [学习说明](step2/README.md) · [路线图](step2/ROADMAP.md) |

## 目录结构

```text
DaliyRust/
├── README.md            —— 两条路线的总入口（本文件）
├── step1/               —— 阶段一：Rust 语言基础（47 课，已完成）
│   ├── README.md        —— 学习方式、编译运行与 47 课大纲
│   ├── BASICS/          —— 第 1–11 课：语言地基与所有权
│   ├── ABSTRACTION/     —— 第 12–21 课：泛型、trait 与迭代器
│   ├── ERRORS/          —— 第 22–30 课：错误处理与工程化
│   ├── CONCURRENCY/     —— 第 31–39 课：线程、原子与异步
│   └── ADVANCED/        —— 第 40–47 课：unsafe、宏与性能
├── step2/               —— 阶段二：Rust 开源仓库源码研读（当前阶段）
│   ├── README.md        —— 交付标准、实验约定与工具链
│   └── ROADMAP.md       —— 56 天清单、固定版本与验收问题
├── templates/           —— Step 2 共用模板
├── notes/               —— 本地 B 站笔记（不纳入仓库）
└── tools/               —— 本地 B 站脚本与凭据（不纳入仓库）
```

## 路线说明

- **Step 1 · Rust 语言基础（已完成，47 / 47）**：47 节单文件示例课，覆盖所有权、trait、泛型、错误处理、并发、async、unsafe 与宏。每课包含一份 Markdown 讲解和一个可直接用 `rustc` 编译的 `.rs` 文件，保留为可独立复习的资料。从 [step1/README.md](step1/README.md) 进入。
- **Step 2 · Rust 开源仓库源码研读（当前，0 / 56）**：8 周研读 Serde → Tokio → Rayon → Tower → redb → rustls → Wasmtime → rust-analyzer，每周 6 个机制专题加 1 个周复盘。每天交付一篇课文和一个独立 Cargo 实验，源码固定到指定 tag/提交；构建产物全部放到仓库外，任务结束前清理二进制与构建目录。从 [学习说明](step2/README.md) 和 [路线图](step2/ROADMAP.md) 开始。

## 当前进度

- **Step 1**：47 / 47，已完成。
- **Step 2**：0 / 56。下一课是 **Day 01 · Serde 数据模型与格式契约**；它是 Week 01 的首课，需连同 `week-01-serde/00-primer.md` 一起交付。
- Step 2 的每日周期任务尚未创建；大纲确认后再按第一个待交付单元启动。

## 怎么继续

- 复习 Step 1：按 [step1/README.md](step1/README.md) 的课程大纲进入对应文件夹。
- 开始或继续 Step 2：阅读 [step2/README.md](step2/README.md)，或直接说“继续 Step 2 / 继续下一课”。
