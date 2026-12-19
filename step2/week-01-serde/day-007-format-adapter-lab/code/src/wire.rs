pub const MAGIC: [u8; 2] = *b"MW";
pub const VERSION: u8 = 1;
pub const OPT_NONE: u8 = 0;
pub const OPT_SOME: u8 = 1;
pub const MAX_LEN_BYTES: usize = 64 * 1024 * 1024;

/// 轨迹条目：记录格式层读写每个数据模型事件时的字节偏移。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEntry {
    pub offset: usize,
    pub event: String,
}

/// 用来在复盘实验中注入典型格式 bug，演示如何通过轨迹 diff 快速定位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BugMode {
    #[default]
    None,
    /// 反序列化/序列化 `Option` 时把 0/1 tag 写反（常见协议实现笔误）。
    InvertedOptionTag,
    /// 反序列化完成后忘记检查末尾多余字节。
    SkipTrailingCheck,
}

/// 查找编码与解码轨迹之间第一个分叉点。
pub fn first_divergence<'a>(
    ser_trace: &'a [TraceEntry],
    de_trace: &'a [TraceEntry],
) -> Option<(usize, Option<&'a TraceEntry>, Option<&'a TraceEntry>)> {
    let max_len = ser_trace.len().max(de_trace.len());
    for i in 0..max_len {
        let s = ser_trace.get(i);
        let d = de_trace.get(i);
        if s != d {
            return Some((i, s, d));
        }
    }
    None
}

pub fn encode_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}
