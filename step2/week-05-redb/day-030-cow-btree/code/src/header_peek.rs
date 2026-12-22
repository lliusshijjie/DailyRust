use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderSummary {
    pub primary_slot: usize,
    pub tx_id: u64,
    pub root_page: Option<(u32, u32, u8)>,
}

/// 从 `.redb` 文件头 512 字节中提取主提交槽编号、事务 ID 与 user root 页号。
pub fn peek_header(path: &Path) -> HeaderSummary {
    let mut file = File::open(path).expect("open db file for header peek");
    let mut buf = [0u8; 512];
    file.read_exact(&mut buf).expect("read 512-byte header");

    let primary_slot = usize::from((buf[9] & 1) != 0);
    let slot_off = 64 + primary_slot * 128;
    let slot = &buf[slot_off..slot_off + 128];

    let tx_id = u64::from_le_bytes(slot[104..112].try_into().unwrap());
    let root_page = if slot[1] != 0 {
        let raw = u64::from_le_bytes(slot[8..16].try_into().unwrap());
        let order = (raw >> 59) as u8;
        let index = (raw & (0x000F_FFFF >> order)) as u32;
        let region = ((raw >> 20) & 0x000F_FFFF) as u32;
        Some((region, index, order))
    } else {
        None
    };

    HeaderSummary {
        primary_slot,
        tx_id,
        root_page,
    }
}
