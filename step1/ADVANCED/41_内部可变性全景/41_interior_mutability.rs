// 第 41 课示例：内部可变性全景——Cell、RefCell、OnceCell
//
// 结构：① 原理验证 —— Cell 的 get/set/take、RefCell 运行期借用、OnceCell 一次性初始化、OnceLock
//       ② 语法演示 —— Cell 计数器、OnceCell 懒字段、LazyLock 全局懒值
//       ③ 应用实战 —— RefCell 记忆化 Fibonacci、Rc<RefCell> 共享日志
//
// 编译运行（edition 2024，需要 rustc 1.85+）：
//   rustc --edition 2024 -D warnings 41_interior_mutability.rs -o run.exe && .\run.exe
// 先预测每行输出，再运行对照！

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::{LazyLock, OnceLock};

struct Counter {
    value: Cell<u32>,
}

impl Counter {
    fn new() -> Self {
        Counter {
            value: Cell::new(0),
        }
    }

    fn increment(&self) {
        self.value.set(self.value.get() + 1);
    }

    fn get(&self) -> u32 {
        self.value.get()
    }
}

struct Config {
    value: OnceCell<String>,
}

impl Config {
    fn get(&self) -> &str {
        self.value.get_or_init(|| String::from("cached"))
    }
}

struct Fib {
    cache: RefCell<Vec<Option<u64>>>,
}

impl Fib {
    fn new() -> Self {
        Fib {
            cache: RefCell::new(vec![None; 16]),
        }
    }

    fn get(&self, n: usize) -> u64 {
        if let Some(value) = self.cache.borrow().get(n).copied().flatten() {
            return value;
        }

        let value = if n < 2 {
            n as u64
        } else {
            self.get(n - 1) + self.get(n - 2)
        };
        self.cache.borrow_mut()[n] = Some(value);
        value
    }
}

static LAZY: LazyLock<u32> = LazyLock::new(|| 7);

fn main() {
    println!("===== 1. PRINCIPLES =====");

    // 1.1 Cell：通过 &self 修改 Copy 值
    let cell = Cell::new(10);
    cell.set(cell.get() + 1);
    println!("cell={}", cell.get());
    // 预测：cell=11

    // 1.2 Cell<Option<T>>::take：取出值并留下 None
    let slot = Cell::new(Some(String::from("x")));
    let taken = slot.take();
    println!("cell_take={:?}", taken);
    // 预测：cell_take=Some("x")

    // 1.3 RefCell：运行期借用；已有共享借用时 borrow_mut 失败
    let values = RefCell::new(vec![1]);
    {
        let mut guard = values.borrow_mut();
        guard.push(2);
    }
    let borrow = values.borrow();
    let blocked = values.try_borrow_mut().is_err();
    println!("refcell={:?} borrow_err={}", *borrow, blocked);
    // 预测：refcell=[1, 2] borrow_err=true

    // 1.4 OnceCell：只能成功初始化一次
    let once = OnceCell::new();
    let first_ok = once.set(String::from("ready")).is_ok();
    let second_err = once.set(String::from("again")).is_err();
    println!(
        "once={:?} first_ok={} second_err={}",
        once.get(),
        first_ok,
        second_err
    );
    // 预测：once=Some("ready") first_ok=true second_err=true

    // 1.5 OnceLock：线程安全的懒初始化
    let lock = OnceLock::new();
    let value = lock.get_or_init(|| 42);
    println!("once_lock={}", value);
    // 预测：once_lock=42

    println!("===== 2. SYNTAX =====");

    // 2.1 Cell 适合在 &self 方法里更新计数器/标志
    let counter = Counter::new();
    counter.increment();
    counter.increment();
    println!("counter={}", counter.get());
    // 预测：counter=2

    // 2.2 OnceCell 作为结构体里的懒字段
    let config = Config {
        value: OnceCell::new(),
    };
    println!("config={}", config.get());
    // 预测：config=cached

    // 2.3 LazyLock：全局懒初始化，首次 Deref 时执行
    println!("lazy={}", *LAZY);
    // 预测：lazy=7

    println!("===== 3. APPLICATION =====");

    // 3.1 RefCell 记忆化：借用守卫在递归前释放
    let fib = Fib::new();
    println!("fib={}", fib.get(10));
    // 预测：fib=55

    // 3.2 Rc<RefCell<Vec>>：多个句柄共享可变日志（单线程）
    let log = Rc::new(RefCell::new(Vec::new()));
    let first = Rc::clone(&log);
    let second = Rc::clone(&log);
    first.borrow_mut().push("a");
    second.borrow_mut().push("b");
    log.borrow_mut().push("c");
    println!("log={:?}", log.borrow());
    // 预测：log=["a", "b", "c"]
}
