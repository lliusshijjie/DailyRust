use w05_day031_page_layout::header_parser::{
    EXPECTED_FORMAT_VERSION, HeaderParseError, MAGIC, inspect_commit_progression, parse_header_512,
    verify_corrupted_header_rejected,
};

#[test]
fn header_parser_tracks_alternating_slots_tx_ids_and_checksums() {
    let headers = inspect_commit_progression(4);
    assert_eq!(headers.len(), 4);

    for i in 0..headers.len() {
        let h = &headers[i];
        assert_eq!(h.magic, MAGIC);
        assert_eq!(h.page_size, 4096);
        assert_eq!(h.slots[0].version, EXPECTED_FORMAT_VERSION);
        assert_eq!(h.slots[1].version, EXPECTED_FORMAT_VERSION);
    }

    for pair in headers.windows(2) {
        let prev = &pair[0];
        let next = &pair[1];
        assert_ne!(prev.god_byte.primary_slot, next.god_byte.primary_slot);

        let p_slot = &prev.slots[prev.god_byte.primary_slot];
        let n_slot = &next.slots[next.god_byte.primary_slot];
        assert!(n_slot.transaction_id > p_slot.transaction_id);
        assert_ne!(n_slot.slot_checksum, p_slot.slot_checksum);
        assert_ne!(
            n_slot.user_root.unwrap().root,
            p_slot.user_root.unwrap().root
        );
    }
}

#[test]
fn parser_and_redb_both_reject_short_or_corrupted_headers() {
    assert_eq!(
        parse_header_512(&[0u8; 64]).unwrap_err(),
        HeaderParseError::TooShort(64)
    );
    let (err, redb_rejected) = verify_corrupted_header_rejected();
    assert!(matches!(err, HeaderParseError::InvalidMagic(_)));
    assert!(redb_rejected);
}
