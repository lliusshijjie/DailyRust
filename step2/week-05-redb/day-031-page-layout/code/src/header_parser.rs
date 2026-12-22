use redb::{BackendError, Database, StorageBackend, TableDefinition};
use std::fmt;
use std::io;
use std::sync::{Arc, RwLock};

pub const MAGIC: [u8; 9] = [b'r', b'e', b'd', b'b', 0x1A, 0x0A, 0xA9, 0x0D, 0x0A];
pub const GOD_BYTE_OFFSET: usize = 9;
pub const PRIMARY_BIT: u8 = 1;
pub const RECOVERY_REQUIRED: u8 = 2;
pub const TWO_PHASE_COMMIT: u8 = 4;
pub const PRIMARY_UNFLUSHED: u8 = 8;

pub const SLOT_SIZE: usize = 128;
pub const SLOT_0_OFFSET: usize = 64;
pub const SLOT_1_OFFSET: usize = 192;
pub const EXPECTED_FORMAT_VERSION: u8 = 3;

const KV: TableDefinition<u64, &str> = TableDefinition::new("kv");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderParseError {
    TooShort(usize),
    InvalidMagic([u8; 9]),
    UnsupportedVersion { slot: usize, version: u8 },
}

impl fmt::Display for HeaderParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort(n) => write!(f, "header too short: {n} bytes (need >= 512)"),
            Self::InvalidMagic(m) => write!(f, "invalid redb magic bytes: {m:02x?}"),
            Self::UnsupportedVersion { slot, version } => {
                write!(f, "unsupported format version {version} in slot {slot}")
            }
        }
    }
}

impl std::error::Error for HeaderParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GodByte {
    pub raw: u8,
    pub primary_slot: usize,
    pub recovery_required: bool,
    pub two_phase_commit: bool,
    pub primary_unflushed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedPageNumber {
    pub raw: u64,
    pub region: u32,
    pub page_index: u32,
    pub page_order: u8,
}

impl ParsedPageNumber {
    pub fn from_le_bytes(bytes: [u8; 8]) -> Self {
        let raw = u64::from_le_bytes(bytes);
        let page_order = (raw >> 59) as u8;
        let page_index = (raw & (0x000F_FFFF >> page_order)) as u32;
        let region = ((raw >> 20) & 0x000F_FFFF) as u32;
        Self {
            raw,
            region,
            page_index,
            page_order,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedBtreeHeader {
    pub root: ParsedPageNumber,
    pub checksum: u128,
    pub length: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommitSlot {
    pub version: u8,
    pub user_root: Option<ParsedBtreeHeader>,
    pub system_root: Option<ParsedBtreeHeader>,
    pub transaction_id: u64,
    pub slot_checksum: u128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHeader {
    pub magic: [u8; 9],
    pub god_byte: GodByte,
    pub page_size: u32,
    pub region_header_pages: u32,
    pub region_max_data_pages: u32,
    pub num_full_regions: u32,
    pub trailing_region_data_pages: u32,
    pub slots: [CommitSlot; 2],
}

fn read_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap())
}

fn read_u64(bytes: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap())
}

fn read_u128(bytes: &[u8], off: usize) -> u128 {
    u128::from_le_bytes(bytes[off..off + 16].try_into().unwrap())
}

fn parse_btree_header(slot: &[u8], off: usize) -> ParsedBtreeHeader {
    let root = ParsedPageNumber::from_le_bytes(slot[off..off + 8].try_into().unwrap());
    let checksum = read_u128(slot, off + 8);
    let length = read_u64(slot, off + 24);
    ParsedBtreeHeader {
        root,
        checksum,
        length,
    }
}

fn parse_slot(slot_idx: usize, slot: &[u8]) -> Result<CommitSlot, HeaderParseError> {
    let version = slot[0];
    if version != EXPECTED_FORMAT_VERSION {
        return Err(HeaderParseError::UnsupportedVersion {
            slot: slot_idx,
            version,
        });
    }
    let user_root = (slot[1] != 0).then(|| parse_btree_header(slot, 8));
    let system_root = (slot[2] != 0).then(|| parse_btree_header(slot, 40));
    let transaction_id = read_u64(slot, 104);
    let slot_checksum = read_u128(slot, 112);

    Ok(CommitSlot {
        version,
        user_root,
        system_root,
        transaction_id,
        slot_checksum,
    })
}

/// 解析 redb 5.0.1 文件头前 512 字节，还原超级头、god byte 与两个 128 字节提交槽。
pub fn parse_header_512(bytes: &[u8]) -> Result<ParsedHeader, HeaderParseError> {
    if bytes.len() < 512 {
        return Err(HeaderParseError::TooShort(bytes.len()));
    }
    let magic: [u8; 9] = bytes[0..9].try_into().unwrap();
    if magic != MAGIC {
        return Err(HeaderParseError::InvalidMagic(magic));
    }
    let raw_god = bytes[GOD_BYTE_OFFSET];
    let god_byte = GodByte {
        raw: raw_god,
        primary_slot: usize::from((raw_god & PRIMARY_BIT) != 0),
        recovery_required: (raw_god & RECOVERY_REQUIRED) != 0,
        two_phase_commit: (raw_god & TWO_PHASE_COMMIT) != 0,
        primary_unflushed: (raw_god & PRIMARY_UNFLUSHED) != 0,
    };

    let slot0 = parse_slot(0, &bytes[SLOT_0_OFFSET..SLOT_0_OFFSET + SLOT_SIZE])?;
    let slot1 = parse_slot(1, &bytes[SLOT_1_OFFSET..SLOT_1_OFFSET + SLOT_SIZE])?;

    Ok(ParsedHeader {
        magic,
        god_byte,
        page_size: read_u32(bytes, 12),
        region_header_pages: read_u32(bytes, 16),
        region_max_data_pages: read_u32(bytes, 20),
        num_full_regions: read_u32(bytes, 24),
        trailing_region_data_pages: read_u32(bytes, 28),
        slots: [slot0, slot1],
    })
}

/// 可共享查看原始字节的内存 `StorageBackend`，避免在仓库或磁盘残留测试文件。
#[derive(Debug, Clone, Default)]
pub struct SharedMemBackend {
    data: Arc<RwLock<Vec<u8>>>,
}

impl SharedMemBackend {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self {
            data: Arc::new(RwLock::new(bytes)),
        }
    }

    pub fn header_512(&self) -> Vec<u8> {
        let guard = self.data.read().unwrap();
        guard[..512].to_vec()
    }

    pub fn snapshot(&self) -> Vec<u8> {
        self.data.read().unwrap().clone()
    }
}

impl StorageBackend for SharedMemBackend {
    fn len(&self) -> Result<u64, BackendError> {
        Ok(self.data.read().unwrap().len() as u64)
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> Result<(), BackendError> {
        let guard = self.data.read().unwrap();
        let start = usize::try_from(offset).map_err(|_| io::Error::other("offset overflow"))?;
        let end = start
            .checked_add(out.len())
            .ok_or_else(|| io::Error::other("read overflow"))?;
        if end > guard.len() {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        out.copy_from_slice(&guard[start..end]);
        Ok(())
    }

    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        let new_len = usize::try_from(len).map_err(|_| io::Error::other("len overflow"))?;
        self.data.write().unwrap().resize(new_len, 0);
        Ok(())
    }

    fn sync_data(&self) -> Result<(), BackendError> {
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        let mut guard = self.data.write().unwrap();
        let start = usize::try_from(offset).map_err(|_| io::Error::other("offset overflow"))?;
        let end = start
            .checked_add(data.len())
            .ok_or_else(|| io::Error::other("write overflow"))?;
        if end > guard.len() {
            guard.resize(end, 0);
        }
        guard[start..end].copy_from_slice(data);
        Ok(())
    }
}

/// 连续提交若干事务，收集每次提交后的 512 字节文件头解析结果。
pub fn inspect_commit_progression(commits: usize) -> Vec<ParsedHeader> {
    let mem = SharedMemBackend::default();
    let db = Database::builder()
        .create_with_backend(mem.clone())
        .expect("create shared mem db");

    let mut headers = Vec::with_capacity(commits);
    for i in 0..commits as u64 {
        let w = db.begin_write().unwrap();
        {
            let mut t = w.open_table(KV).unwrap();
            t.insert(i, format!("value-{i}").as_str()).unwrap();
        }
        w.commit().unwrap();
        headers.push(parse_header_512(&mem.header_512()).expect("valid 512-byte header"));
    }
    headers
}

/// 篡改 magic 字节后，确认自写解析器与 redb 本体都会将其判定为损坏。
pub fn verify_corrupted_header_rejected() -> (HeaderParseError, bool) {
    let mem = SharedMemBackend::default();
    let db = Database::builder()
        .create_with_backend(mem.clone())
        .expect("create db");
    let w = db.begin_write().unwrap();
    w.open_table(KV).unwrap().insert(1, "ok").unwrap();
    w.commit().unwrap();
    drop(db);

    let mut corrupted = mem.snapshot();
    corrupted[0] ^= 0xFF;

    let parse_err = parse_header_512(&corrupted).unwrap_err();
    let redb_rejected = Database::builder()
        .open_read_only_with_backend(SharedMemBackend::from_bytes(corrupted))
        .is_err();

    (parse_err, redb_rejected)
}
