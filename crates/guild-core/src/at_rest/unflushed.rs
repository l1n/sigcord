//! redb's file for core's own unit tests: redb's own, but nothing waits
//! for the disk to have it.
//!
//! The moves in `tests.rs` open and close hundreds of small stores, and on
//! a Mac each flush (F_FULLFSYNC) waits for the whole drive, one at a time
//! for everything on the machine: nine tenths of those tests' time. They
//! couldn't tell: they stop a move by unwinding, and what a dead process
//! wrote is there for the next whether it was flushed or not. A power cut,
//! which could tell, is tried on a made-up disk that knows what was
//! flushed (`tests.rs`, `Disk`). The tests in `tests/` run the real thing.

use redb::{backends::FileBackend, BackendError, StorageBackend};
use std::ops::Bound;

#[derive(Debug)]
pub(crate) struct Unflushed(FileBackend);

impl Unflushed {
    pub fn new(f: std::fs::File) -> Unflushed {
        Unflushed(FileBackend::new(f))
    }
}

impl StorageBackend for Unflushed {
    fn sync_data(&self) -> Result<(), BackendError> {
        Ok(())
    }

    fn len(&self) -> Result<u64, BackendError> {
        self.0.len()
    }
    fn read(&self, at: u64, out: &mut [u8]) -> Result<(), BackendError> {
        self.0.read(at, out)
    }
    fn set_len(&self, len: u64) -> Result<(), BackendError> {
        self.0.set_len(len)
    }
    fn write(&self, at: u64, data: &[u8]) -> Result<(), BackendError> {
        self.0.write(at, data)
    }
    fn close(&self) -> Result<(), BackendError> {
        self.0.close()
    }
    fn try_lock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<bool, BackendError> {
        self.0.try_lock_range(a, b)
    }
    fn try_lock_shared_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<bool, BackendError> {
        self.0.try_lock_shared_range(a, b)
    }
    fn lock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<(), BackendError> {
        self.0.lock_range(a, b)
    }
    fn lock_shared_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<(), BackendError> {
        self.0.lock_shared_range(a, b)
    }
    fn unlock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<(), BackendError> {
        self.0.unlock_range(a, b)
    }
    fn query_lock_range(&self, a: Bound<u64>, b: Bound<u64>) -> Result<bool, BackendError> {
        self.0.query_lock_range(a, b)
    }
}
