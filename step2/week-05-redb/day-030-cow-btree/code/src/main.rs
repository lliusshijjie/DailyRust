use w05_day030_cow_btree::cow_lab::run_cow_btree_experiment;

fn main() {
    println!("=== COW B+ tree stage progression ===");
    for m in run_cow_btree_experiment() {
        println!(
            "  {:<18} | file={:>7} B | h={} leaf={:<3} branch={:<2} alloc={:<3} | slot={} tx={} root={:?}",
            m.stage,
            m.file_len,
            m.tree_height,
            m.leaf_pages,
            m.branch_pages,
            m.allocated_pages,
            m.primary_slot,
            m.tx_id,
            m.root_page
        );
    }
}
