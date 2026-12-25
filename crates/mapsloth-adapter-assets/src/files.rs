//! Where pack files are read from: the file system, or a platform's own
//! files, known by an address (`content://…`) instead of a path (ADR-0116).

use std::{
    fs::File,
    io::{Error, ErrorKind, Read, Result, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

/// An open file.
pub trait ReadSeek: Read + Seek {}

impl<T: Read + Seek> ReadSeek for T {}

/// Files a platform reads itself. An address has a scheme (`content://`)
/// and ends in `/` and the file's name, so it shows like a path.
pub trait RemoteFiles: Send + Sync {
    /// The length in bytes of the file at `address` (`NotFound`: it is gone).
    fn size(&self, address: &str) -> Result<u64>;

    /// Exactly `length` bytes from `offset` on, any thread, several at once
    /// (`NotFound`: the file is gone; it is an error if it is too short).
    fn read(&self, address: &str, offset: u64, length: u32) -> Result<Vec<u8>>;
}

/// The files the library reads.
#[derive(Clone, Default)]
pub struct Files(Option<Arc<dyn RemoteFiles>>);

/// Read at once from a file, unless a single asset is larger: each request
/// to a remote file has its price, and SMB servers answer up to this much
/// with one (ADR-0136).
pub const AT_ONCE: u64 = 1 << 20;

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
            // Asking for the size is a request of its own; a read past the
            // end fails without it, and this much memory is no risk.
            if length > AT_ONCE {
                check(remote.size(address)?)?;
            }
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

    /// `file` for reading from its start (or anywhere), and its length.
    pub fn open(&self, file: &Path) -> Result<(Box<dyn ReadSeek>, u64)> {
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
            let length = (self.size - self.next).min(AT_ONCE);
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

impl Seek for Blocks {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let start = self.next - self.block.len() as u64;
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
            SeekFrom::Current(by) => (start + self.used as u64).checked_add_signed(by),
        }
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "before the file's start"))?;
        // Within the block read already, nothing is read again.
        if (start..=self.next).contains(&target) {
            self.used = (target - start) as usize;
        } else {
            self.block.clear();
            self.used = 0;
            self.next = target.min(self.size);
        }
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One file, `0123456789` over and over.
    struct Digits(u64);

    impl RemoteFiles for Digits {
        fn size(&self, _: &str) -> Result<u64> {
            Ok(self.0)
        }
        fn read(&self, _: &str, offset: u64, length: u32) -> Result<Vec<u8>> {
            Ok((offset..offset + u64::from(length))
                .map(|n| b'0' + (n % 10) as u8)
                .collect())
        }
    }

    #[test]
    fn a_remote_file_can_be_read_from_anywhere() {
        let size = 2 * AT_ONCE + 5;
        let files = Files::with_remote(Arc::new(Digits(size)));
        let (mut file, _) = files.open(Path::new("content://a/b")).unwrap();
        let mut at = |to| {
            file.seek(to).unwrap();
            let mut buf = [0; 3];
            file.read_exact(&mut buf).unwrap();
            String::from_utf8(buf.to_vec()).unwrap()
        };
        assert_eq!(at(SeekFrom::Start(4)), "456");
        assert_eq!(at(SeekFrom::Current(-2)), "567");
        assert_eq!(at(SeekFrom::Start(1_200_001)), "123");
        assert_eq!(at(SeekFrom::End(-3)), "456");
        assert_eq!(at(SeekFrom::Start(0)), "012");
        assert!(file.seek(SeekFrom::Current(-9)).is_err());
    }
}
