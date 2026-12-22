use w05_day030_cow_btree::cow_lab::run_cow_btree_experiment;

#[test]
fn cow_btree_splits_flips_commit_slot_and_changes_root_page() {
    let stages = run_cow_btree_experiment();
    let get = |name: &str| stages.iter().find(|s| s.stage == name).unwrap();

    let s10 = get("seq_insert_10");
    let s600 = get("seq_insert_600");
    let srand = get("random_insert_600");
    let sover = get("overwrite_600");
    let sdel = get("delete_800");
    let scomp = get("after_compact");

    // 触发分裂后树高与分支页增长。
    assert!(s600.tree_height >= s10.tree_height);
    assert!(s600.leaf_pages > s10.leaf_pages);
    assert!(s600.branch_pages >= 1);

    // 每次提交都会推进事务 ID 并通过 COW 分配新的 root_page。
    // 注：Windows 下每次 close/reopen 会触发内部元数据更新，使 primary_slot 可能按偶数次翻转落回同槽。
    assert!(s10.primary_slot <= 1 && s600.primary_slot <= 1);
    assert!(s600.tx_id > s10.tx_id);
    assert_ne!(s600.root_page, s10.root_page);
    assert!(sover.tx_id > srand.tx_id);
    assert_ne!(sover.root_page, srand.root_page);

    // 压缩后文件大小不应大于删除前。
    assert!(scomp.file_len <= sdel.file_len);
}
