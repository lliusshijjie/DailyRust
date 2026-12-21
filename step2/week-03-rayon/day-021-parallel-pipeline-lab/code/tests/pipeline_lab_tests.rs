use rayon::ThreadPoolBuilder;
use w03_day021_parallel_pipeline_lab::benchmark::OrderedDigest;
use w03_day021_parallel_pipeline_lab::pipeline::{PipelineError, deterministic_map_reduce};

#[test]
fn non_commutative_digest_is_identical_across_threads_and_thresholds() {
    let data: Vec<u64> = (0..4096u64).collect();
    let expected = OrderedDigest::from_chunk(&data, 8);

    // 确认 combine 确实非交换。
    let l = OrderedDigest::from_chunk(&data[..10], 8);
    let r = OrderedDigest::from_chunk(&data[10..20], 8);
    assert_ne!(
        OrderedDigest::combine(l, r).hash,
        OrderedDigest::combine(r, l).hash
    );

    let mut stats_by_threshold = Vec::new();
    for threshold in [64usize, 1024, data.len()] {
        for threads in [1usize, 2, 4] {
            let pool = ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            let (digest, stats) = deterministic_map_reduce(
                &pool,
                &data,
                threshold,
                &|c| OrderedDigest::from_chunk(c, 8),
                &OrderedDigest::combine,
            )
            .unwrap();
            assert_eq!(digest, expected);
            if threads == 4 {
                stats_by_threshold.push(stats);
            }
        }
    }

    assert!(stats_by_threshold[0].splits > stats_by_threshold[1].splits);
    assert_eq!(stats_by_threshold[2].splits, 0);
}

#[test]
fn four_thread_pipeline_steals_work_and_validates_inputs() {
    let data: Vec<u64> = (0..8192u64).collect();
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();

    assert_eq!(
        deterministic_map_reduce(&pool, &data, 0, &|c| c.len(), &|a, b| a + b),
        Err(PipelineError::InvalidThreshold)
    );
    assert_eq!(
        deterministic_map_reduce(&pool, &[] as &[u64], 64, &|c| c.len(), &|a, b| a + b),
        Err(PipelineError::EmptyInput)
    );

    let (digest, stats) = deterministic_map_reduce(
        &pool,
        &data,
        128,
        &|c| OrderedDigest::from_chunk(c, 64),
        &OrderedDigest::combine,
    )
    .unwrap();
    assert_eq!(digest.count, 8192);
    assert!(stats.splits > 0);
    assert!(stats.stolen_tasks >= 1 || stats.distinct_workers >= 2);
}

#[test]
fn panic_is_returned_as_error_and_pool_stays_reusable() {
    let data: Vec<u64> = (0..256u64).collect();
    let pool = ThreadPoolBuilder::new().num_threads(4).build().unwrap();

    let err = deterministic_map_reduce(
        &pool,
        &data,
        32,
        &|c| {
            if c[0] >= 128 {
                panic!("bad shard");
            }
            c.iter().sum::<u64>()
        },
        &|a, b| a + b,
    )
    .unwrap_err();
    assert_eq!(err, PipelineError::TaskPanicked("bad shard".to_string()));

    let (sum, _) = deterministic_map_reduce(&pool, &data, 64, &|c| c.iter().sum::<u64>(), &|a, b| a + b)
        .unwrap();
    assert_eq!(sum, (0..256u64).sum::<u64>());
}
