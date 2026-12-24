//! Where pack files are read from: the file system, or a platform's own
//! files, known by an address (`content://…`) instead of a path (ADR-0116).

use std::{
    fs::File,
    io::{Error, ErrorKind, Read, Result, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

/// Files a platform reads itself. An address has a scheme (`content://`)
/// and ends in `/` and the file's name, so it shows like a path.
pub trait RemoteFiles: Send + Sync {
    /// The length in bytes of the file at `address` (`NotFound`: it is gone).
    fn size(&self, address: &str) -> Result<u64>;

    /// Exactly `length` bytes from `offset` on (any thread, several at once).
    fn read(&self, address: &str, offset: u64, length: u32) -> Result<Vec<u8>>;
}

/// The files the library reads.
#[derive(Clone, Default)]
pub struct Files(Option<Arc<dyn RemoteFiles>>);

/// Read ahead at once from a remote file: each call has its price.
const BLOCK: usize = 256 * 1024;

/// The address in `path`, unless it is a path of the file system.
pub fn address(path: &Path) -> Option<&str> {
    path.to_str().filter(|p| p.contains("://"))
}

impl Files {
    /// The file system, and the platform's `remote` files.
    pub fn with_remote(remote: Arc<dyn RemoteFiles>) -> Self {
        Self(Some(remote))
    }

    fn remote(&self) -> Result<&Arc<dyn RemoteFiles>> {
        self.0.as_ref().ok_or_else(|| {
            Error::new(
                ErrorKind::NotFound,
                "files like this can't be read on this device",
            )
        })
    }

    /// `length` bytes of `file` from `offset` on. A missing file is
    /// reported as `NotFound`.
    pub fn read(&self, file: &Path, offset: u64, length: u64) -> Result<Vec<u8>> {
        let outside = || Error::new(ErrorKind::UnexpectedEof, "the asset lies outside its file");
        // Offset and length come from the pack's file table (or an old
        // index): check them before reserving `length` bytes.
        let check = |size: u64| match offset.checked_add(length) {
            Some(end) if end <= size => Ok(()),
            _ => Err(outside()),
        };
        if let Some(address) = address(file) {
            let remote = self.remote()?;
            check(remote.size(address)?)?;
            let length = u32::try_from(length).map_err(|_| outside())?;
            let bytes = remote.read(address, offset, length)?;
            return (bytes.len() == length as usize)
                .then_some(bytes)
                .ok_or_else(outside);
        }
        let mut file = File::open(file)?;
        check(file.metadata().map_or(0, |m| m.len()))?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; length as usize];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// `file` for reading from its start, and its length.
    pub fn open(&self, file: &Path) -> Result<(Box<dyn Read>, u64)> {
        if let Some(address) = address(file) {
            let remote = Arc::clone(self.remote()?);
            let size = remote.size(address)?;
            let reader = Blocks {
                remote,
                address: address.to_string(),
                size,
                next: 0,
                block: Vec::new(),
                used: 0,
            };
            return Ok((Box::new(reader), size));
        }
        let file = File::open(file)?;
        let size = file.metadata()?.len();
        Ok((Box::new(file), size))
    }
}

/// Reads a remote file block by block.
struct Blocks {
    remote: Arc<dyn RemoteFiles>,
    address: String,
    size: u64,
    /// Where the next block starts.
    next: u64,
    block: Vec<u8>,
    /// How much of `block` was handed out.
    used: usize,
}

impl Read for Blocks {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        if self.used == self.block.len() {
            let length = (self.size - self.next).min(BLOCK as u64);
            if length == 0 {
                return Ok(0);
            }
            self.block = self.remote.read(&self.address, self.next, length as u32)?;
            self.next += self.block.len() as u64;
            self.used = 0;
        }
        let count = buf.len().min(self.block.len() - self.used);
        buf[..count].copy_from_slice(&self.block[self.used..self.used + count]);
        self.used += count;
        Ok(count)
    }
}
