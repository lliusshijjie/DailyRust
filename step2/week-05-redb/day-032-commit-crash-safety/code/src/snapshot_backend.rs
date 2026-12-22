use redb::{BackendError, StorageBackend};
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotOp {
    Write {
        offset: u64,
        len: usize,
        touches_header: bool,
    },
    SetLen(u64),
    SyncData,
}

impl fmt::Display for SnapshotOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Write {
                offset,
                len,
                touches_header,
            } => {
                if *touches_header {
                    write!(f, "write(off={offset}, len={len}) [HEADER]")
                } else {
                    write!(f, "write(off={offset}, len={len})")
                }
            }
            Self::SetLen(len) => write!(f, "set_len({len})"),
            Self::SyncData => f.write_str("sync_data()"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CutPoint {
    pub seq: usize,
    pub op: SnapshotOp,
    pub image: Vec<u8>,
}

/// 可在每次 `write` / `set_len` / `sync_data` 后保存完整镜像的内存后端。
#[derive(Debug, Clone, Default)]
pub struct RecordingBackend {
    data: Arc<RwLock<Vec<u8>>>,
    recording: Arc<AtomicBool>,
    cuts: Arc<Mutex<Vec<CutPoint>>>,
}

impl RecordingBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_recording(&self, enabled: bool) {
        self.recording.store(enabled, Ordering::Release);
    }

    pub fn take_cut_points(&self) -> Vec<CutPoint> {
        std::mem::take(&mut *self.cuts.lock().unwrap())
    }

    fn maybe_snapshot(&self, op: SnapshotOp, image: Vec<u8>) {
        if self.recording.load(Ordering::Acquire) {
            let mut cuts = self.cuts.lock().unwrap();
            let seq = cuts.len();
            cuts.push(CutPoint { seq, op, image });
        }
    }
}

impl StorageBackend for RecordingBackend {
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
        let snap = {
            let mut guard = self.data.write().unwrap();
            guard.resize(new_len, 0);
            self.recording.load(Ordering::Acquire).then(|| guard.clone())
        };
        if let Some(image) = snap {
            self.maybe_snapshot(SnapshotOp::SetLen(len), image);
        }
        Ok(())
    }

    fn sync_data(&self) -> Result<(), BackendError> {
        let snap = self
            .recording
            .load(Ordering::Acquire)
            .then(|| self.data.read().unwrap().clone());
        if let Some(image) = snap {
            self.maybe_snapshot(SnapshotOp::SyncData, image);
        }
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> Result<(), BackendError> {
        let touches_header = offset < 512;
        let snap = {
            let mut guard = self.data.write().unwrap();
            let start = usize::try_from(offset).map_err(|_| io::Error::other("offset overflow"))?;
            let end = start
                .checked_add(data.len())
                .ok_or_else(|| io::Error::other("write overflow"))?;
            if end > guard.len() {
                guard.resize(end, 0);
            }
            guard[start..end].copy_from_slice(data);
            self.recording.load(Ordering::Acquire).then(|| guard.clone())
        };
        if let Some(image) = snap {
            self.maybe_snapshot(
                SnapshotOp::Write {
                    offset,
                    len: data.len(),
                    touches_header,
                },
                image,
            );
        }
        Ok(())
    }
}

/// 独立的镜像后端，用于逐个打开切点快照而不互相污染。
#[derive(Debug)]
pub struct ImageBackend {
    data: RwLock<Vec<u8>>,
}

impl ImageBackend {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            data: RwLock::new(bytes),
        }
    }
}

impl StorageBackend for ImageBackend {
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
