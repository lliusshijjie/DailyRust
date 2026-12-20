use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Builder;
use tokio::sync::oneshot;

/// 阻塞闸门：用 `Condvar` 精确控制 blocking 线程何时放行，避免依赖脆弱的 sleep。
#[derive(Clone, Default)]
struct PoolGate {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl PoolGate {
    fn new() -> Self {
        Self::default()
    }

    fn wait(&self, timeout: Duration) -> bool {
        let (lock, cv) = &*self.inner;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, timeout, |released| !*released)
            .expect("condvar wait");
        *guard
    }

    fn release(&self) {
        let (lock, cv) = &*self.inner;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockingReport {
    pub max_blocking_concurrency: usize,
    pub total_blocking_completed: usize,
    pub async_completed_while_blocked: usize,
}

#[derive(Debug, Clone)]
pub struct ShutdownReport {
    pub elapsed_ms: u128,
    pub blocking_finished_after_release: bool,
}

/// 压满 `max_blocking_threads(2)` 并额外排队 2 个 blocking 任务，
/// 证明异步 worker 线程池依然可以完整推进 20 个异步任务而不受阻塞池影响。
pub fn run_saturated_pool_experiment() -> BlockingReport {
    let rt = Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(2)
        .enable_time()
        .build()
        .expect("build runtime");

    let gate = PoolGate::new();
    let active = Arc::new(AtomicUsize::new(0));
    let max_active = Arc::new(AtomicUsize::new(0));
    let two_entered = Arc::new((Mutex::new(0usize), Condvar::new()));

    let mut blocking_handles = Vec::with_capacity(4);
    for _ in 0..4 {
        let gate_c = gate.clone();
        let active_c = Arc::clone(&active);
        let max_c = Arc::clone(&max_active);
        let entered_c = Arc::clone(&two_entered);
        blocking_handles.push(rt.spawn_blocking(move || {
            let cur = active_c.fetch_add(1, Ordering::AcqRel) + 1;
            max_c.fetch_max(cur, Ordering::AcqRel);
            {
                let (lock, cv) = &*entered_c;
                let mut count = lock.lock().unwrap();
                *count += 1;
                cv.notify_all();
            }
            gate_c.wait(Duration::from_secs(5));
            active_c.fetch_sub(1, Ordering::AcqRel);
        }));
    }

    // 等两个 blocking 线程全部进入闸门（剩余 2 个任务停留在 blocking 队列里）。
    {
        let (lock, cv) = &*two_entered;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |n| *n < 2)
            .expect("wait for 2 blocking threads");
        assert_eq!(*guard, 2, "expected 2 blocking threads to be saturated");
    }

    // 在 blocking pool 完全打满期间执行 20 个异步任务。
    let async_completed_while_blocked = rt.block_on(async {
        let mut txs_rxs = Vec::with_capacity(20);
        for i in 0..20 {
            let (tx, rx) = oneshot::channel();
            tokio::spawn(async move {
                tokio::task::yield_now().await;
                let _ = tx.send(i);
            });
            txs_rxs.push(rx);
        }

        let mut done = 0usize;
        for rx in txs_rxs {
            if rx.await.is_ok() {
                done += 1;
            }
        }
        done
    });

    // 确认异步任务全部完成后再释放阻塞闸门。
    gate.release();
    let total_blocking_completed = rt.block_on(async move {
        let mut done = 0usize;
        for h in blocking_handles {
            h.await.expect("blocking task join");
            done += 1;
        }
        done
    });

    BlockingReport {
        max_blocking_concurrency: max_active.load(Ordering::Acquire),
        total_blocking_completed,
        async_completed_while_blocked,
    }
}

/// 关闭等待实验：`shutdown_timeout(60ms)` 不会无限等待仍卡在闸门里的 blocking 线程，
/// 会在超时附近返回；随后我们放行闸门并确认线程干净退出，避免泄漏。
pub fn run_shutdown_timeout_experiment() -> ShutdownReport {
    let rt = Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_time()
        .build()
        .expect("build runtime");

    let gate = PoolGate::new();
    let started = Arc::new((Mutex::new(false), Condvar::new()));
    let finished = Arc::new((Mutex::new(false), Condvar::new()));
    let was_released = Arc::new(AtomicBool::new(false));

    let gate_c = gate.clone();
    let started_c = Arc::clone(&started);
    let finished_c = Arc::clone(&finished);
    let released_c = Arc::clone(&was_released);
    rt.spawn_blocking(move || {
        {
            let (lock, cv) = &*started_c;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        let ok = gate_c.wait(Duration::from_secs(5));
        released_c.store(ok, Ordering::Release);
        let (lock, cv) = &*finished_c;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    });

    {
        let (lock, cv) = &*started;
        let guard = lock.lock().unwrap();
        let (_g, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |s| !*s)
            .expect("wait blocking start");
    }

    let t0 = Instant::now();
    rt.shutdown_timeout(Duration::from_millis(60));
    let elapsed_ms = t0.elapsed().as_millis();

    // 放行闸门并等待测试线程干净退出。
    gate.release();
    {
        let (lock, cv) = &*finished;
        let guard = lock.lock().unwrap();
        let (guard, _) = cv
            .wait_timeout_while(guard, Duration::from_secs(2), |f| !*f)
            .expect("wait blocking finish");
        assert!(*guard, "blocking thread did not exit after release");
    }

    ShutdownReport {
        elapsed_ms,
        blocking_finished_after_release: was_released.load(Ordering::Acquire),
    }
}
