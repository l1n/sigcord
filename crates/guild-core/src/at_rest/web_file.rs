//! redb's file in a browser: redb's own takes std's `File`, which there is
//! none of, so the same few calls on ours (`crates/web-std`).
//!
//! No locks: one page has the files, and redb takes `Unsupported` as that.

use redb::{BackendError, StorageBackend};
use std::fs::File;

#[derive(Debug)]
pub(crate) struct WebFile(File);

impl WebFile {
    pub fn new(f: File) -> WebFile {
        WebFile(f)
    }
}

impl StorageBackend for WebFile {
    fn len(&self) -> Result<u64, BackendError> {
        Ok(self.0.metadata()?.len())
    }
    fn read(&self, at: u64, out: &mut [u8]) -> Result<(), BackendError> {
        Ok(self.0.read_exact_at(out, at)?)
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        Ok(self.0.set_len(len)?)
    }
    fn sync_data(&self) -> Result<(), BackendError> {
        Ok(self.0.sync_data()?)
    }
    fn write(&self, at: u64, data: &[u8]) -> Result<(), BackendError> {
        Ok(self.0.write_all_at(data, at)?)
    }
}
