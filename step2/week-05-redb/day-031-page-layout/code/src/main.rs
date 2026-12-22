use w05_day031_page_layout::header_parser::{
    inspect_commit_progression, verify_corrupted_header_rejected,
};

fn main() {
    println!("=== 1. 512-byte header progression across 4 commits ===");
    for (idx, h) in inspect_commit_progression(4).iter().enumerate() {
        let primary = &h.slots[h.god_byte.primary_slot];
        println!(
            "  commit#{idx}: page_size={} god=0x{:02x} primary_slot={} | tx_id={} ver={} root={:?} slot_cksum={:#034x}",
            h.page_size,
            h.god_byte.raw,
            h.god_byte.primary_slot,
            primary.transaction_id,
            primary.version,
            primary.user_root.map(|r| (r.root.region, r.root.page_index, r.root.page_order, r.length)),
            primary.slot_checksum
        );
    }

    let (err, redb_rejected) = verify_corrupted_header_rejected();
    println!("\n=== 2. corrupted magic detection ===");
    println!("  parser_err={err} | redb_rejected={redb_rejected}");
}
