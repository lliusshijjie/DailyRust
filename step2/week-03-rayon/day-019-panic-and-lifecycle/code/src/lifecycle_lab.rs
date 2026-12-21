use rayon::ThreadPoolBuilder;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Clone, Default)]
struct GuardLog {
    events: Arc<Mutex<Vec<String>>>,
}

impl GuardLog {
    fn record(&self, msg: impl Into<String>) {
        self.events.lock().unwrap().push(msg.into());
    }

    fn snapshot(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

struct DropGuard {
    name: String,
    log: GuardLog,
}

impl DropGuard {
    fn new(name: impl Into<String>, log: GuardLog) -> Self {
        let name = name.into();
        log.record(format!("enter:{name}"));
        Self { name, log }
    }
}

impl Drop for DropGuard {
    fn drop(&mut self) {
        self.log.record(format!("drop:{}", self.name));
    }
}

#[derive(Debug, Clone)]
pub struct ScopeLatchReport {
    pub panic_caught: bool,
    pub siblings_completed: usize,
    pub drop_count: usize,
    pub events: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PanicHandlerReport {
    pub handler_called: bool,
    pub panic_message: Option<String>,
    pub sibling_completed: bool,
}

#[derive(Debug, Clone)]
pub struct PoolDropReport {
    pub started_threads: usize,
    pub exited_threads: usize,
    pub active_jobs_finished: usize,
    pub drops_completed: usize,
}

/// 1. `ScopeLatch` 语义：当 `rayon::scope` 内某个子任务 panic 时，
///    scope 仍会等待所有兄弟任务完成并释放其 `DropGuard`，最后才把 panic 向调用方展开。
pub fn run_scope_panic_latch_experiment() -> ScopeLatchReport {
    let pool = ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("build 4-thread pool");
    let log = GuardLog::default();
    let siblings_completed = Arc::new(AtomicUsize::new(0));

    let res = catch_unwind(AssertUnwindSafe(|| {
        pool.install(|| {
            rayon::scope(|s| {
                for id in 0..3 {
                    let log_c = log.clone();
                    let sib_c = Arc::clone(&siblings_completed);
                    s.spawn(move |_| {
                        let _g = DropGuard::new(format!("sib-{id}"), log_c);
                        sib_c.fetch_add(1, Ordering::AcqRel);
                    });
                }
                let bad_log = log.clone();
                s.spawn(move |_| {
                    let _g = DropGuard::new("panicker", bad_log);
                    panic!("scope-latch-boom");
                });
            });
        });
    }));

    let events = log.snapshot();
    let drop_count = events.iter().filter(|e| e.starts_with("drop:")).count();
    ScopeLatchReport {
        panic_caught: res.is_err(),
        siblings_completed: siblings_completed.load(Ordering::Acquire),
        drop_count,
        events,
    }
}

/// 2. `pool.spawn` 无返回值：通过 `panic_handler` 捕获后台任务 panic，
///    避免进程直接 abort，同时兄弟任务不受影响继续完成。
pub fn run_spawn_panic_handler_experiment() -> PanicHandlerReport {
    let captured = Arc::new((Mutex::new(None::<String>), Condvar::new()));
    let captured_c = Arc::clone(&captured);

    let sibling_done = Arc::new((Mutex::new(false), Condvar::new()));
    let sibling_done_c = Arc::clone(&sibling_done);
    let sibling_ok = Arc::new(AtomicBool::new(false));
    let sibling_ok_c = Arc::clone(&sibling_ok);

    let pool = ThreadPoolBuilder::new()
        .num_threads(2)
        .panic_handler(move |payload| {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic".to_string()
            };
            let (lock, cv) = &*captured_c;
            *lock.lock().unwrap() = Some(msg);
            cv.notify_all();
        })
        .build()
        .expect("build pool");

    pool.spawn(|| {
        panic!("bg-boom");
    });

    pool.spawn(move || {
        sibling_ok_c.store(true, Ordering::Release);
        let (lock, cv) = &*sibling_done_c;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    });

    let panic_message = {
        let (lock, cv) = &*captured;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |m| m.is_none())
            .expect("wait panic handler");
        guard.clone()
    };

    {
        let (lock, cv) = &*sibling_done;
        let guard = lock.lock().unwrap();
        let (_g, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |d| !*d)
            .expect("wait sibling");
    }

    PanicHandlerReport {
        handler_called: panic_message.is_some(),
        panic_message,
        sibling_completed: sibling_ok.load(Ordering::Acquire),
    }
}

/// 3. 线程池 drop 生命周期：记录 `start_handler` / `exit_handler`，
///    确保 drop `ThreadPool` 后所有工作线程执行完在途任务并干净退出。
pub fn run_pool_drop_lifecycle_experiment() -> PoolDropReport {
    let started = Arc::new(AtomicUsize::new(0));
    let exited = Arc::new((Mutex::new(0usize), Condvar::new()));
    let active_finished = Arc::new(AtomicUsize::new(0));
    let log = GuardLog::default();

    let started_c = Arc::clone(&started);
    let exited_c = Arc::clone(&exited);
    let pool = ThreadPoolBuilder::new()
        .num_threads(3)
        .start_handler(move |_| {
            started_c.fetch_add(1, Ordering::AcqRel);
        })
        .exit_handler(move |_| {
            let (lock, cv) = &*exited_c;
            let mut count = lock.lock().unwrap();
            *count += 1;
            cv.notify_all();
        })
        .build()
        .expect("build 3-thread pool");

    let all_started = Arc::new((Mutex::new(0usize), Condvar::new()));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    for id in 0..3 {
        let log_c = log.clone();
        let fin_c = Arc::clone(&active_finished);
        let as_c = Arc::clone(&all_started);
        let rel_c = Arc::clone(&release);
        pool.spawn(move || {
            let _g = DropGuard::new(format!("job-{id}"), log_c);
            {
                let (lock, cv) = &*as_c;
                let mut c = lock.lock().unwrap();
                *c += 1;
                cv.notify_all();
            }
            let (lock, cv) = &*rel_c;
            let guard = lock.lock().unwrap();
            let (_g, _) = cv
                .wait_timeout_while(guard, Duration::from_secs(2), |r| !*r)
                .expect("wait release");
            fin_c.fetch_add(1, Ordering::AcqRel);
        });
    }

    {
        let (lock, cv) = &*all_started;
        let guard = lock.lock().unwrap();
        let (_g, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |c| *c < 3)
            .expect("wait jobs started");
    }

    // drop pool：通知工作线程在完成当前队列任务后退出。
    drop(pool);
    {
        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }

    let exited_threads = {
        let (lock, cv) = &*exited;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |c| *c < 3)
            .expect("wait workers exited");
        *guard
    };

    let events = log.snapshot();
    let drops_completed = events.iter().filter(|e| e.starts_with("drop:")).count();
    PoolDropReport {
        started_threads: started.load(Ordering::Acquire),
        exited_threads,
        active_jobs_finished: active_finished.load(Ordering::Acquire),
        drops_completed,
    }
}
