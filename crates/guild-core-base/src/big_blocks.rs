//! Big blocks straight from the system, and straight back to it. macOS's
//! allocator keeps what's freed as ours, whatever its size: 60 pictures of 2
//! MB let go of were still 110 MB in `footprint`, minutes later, and
//! `malloc_zone_pressure_relief` gave back nothing (macOS 26.7). Linux's and
//! Windows' hand such blocks back by themselves. The desktop app's allocator,
//! and here because people's build optimises core and not the app: unoptimised
//! it cost a millisecond a frame.

use std::alloc::{GlobalAlloc, Layout, System};

/// A photo as it's drawn, a file, a decoder's workings. Smaller ones are
/// many and quick to reuse, which System is good at.
const BIG: usize = 256 << 10;
/// Every page is at least this, so a mapping is aligned to it.
const PAGE: usize = 4096;

const READ_WRITE: i32 = 0x1 | 0x2;
const PRIVATE_ANON: i32 = 0x2 | 0x1000;
/// `footprint` lists them apart, as "Memory Tag 240".
const TAG: i32 = (240u32 << 24) as i32;

extern "C" {
    fn mmap(at: *mut u8, len: usize, may: i32, flags: i32, fd: i32, offset: i64) -> *mut u8;
    fn munmap(at: *mut u8, len: usize) -> i32;
}

pub struct BigApart;

fn big(l: &Layout) -> bool {
    l.size() >= BIG && l.align() <= PAGE
}

// SAFETY: `big` says from the layout alone who has a block, and a block's
// layout is the same when it's given back; the rest is System's.
unsafe impl GlobalAlloc for BigApart {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !big(&l) {
            return System.alloc(l);
        }
        let at = mmap(std::ptr::null_mut(), l.size(), READ_WRITE, PRIVATE_ANON, TAG, 0);
        // It says -1, not null, when there's none.
        if at.addr() == usize::MAX { std::ptr::null_mut() } else { at }
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if big(&l) { self.alloc(l) } else { System.alloc_zeroed(l) }
    }

    unsafe fn dealloc(&self, at: *mut u8, l: Layout) {
        if big(&l) {
            munmap(at, l.size());
        } else {
            System.dealloc(at, l);
        }
    }

    unsafe fn realloc(&self, at: *mut u8, l: Layout, size: usize) -> *mut u8 {
        let to = Layout::from_size_align_unchecked(size, l.align());
        if !big(&l) && !big(&to) {
            return System.realloc(at, l, size);
        }
        if big(&l) && big(&to) && l.size().div_ceil(PAGE) == size.div_ceil(PAGE) {
            return at;
        }
        let new = self.alloc(to);
        if !new.is_null() {
            std::ptr::copy_nonoverlapping(at, new, l.size().min(size));
            self.dealloc(at, l);
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_and_shrinking_across_the_line_keeps_whats_in_it() {
        let a = BigApart;
        let of = |n: usize| Layout::from_size_align(n, 8).unwrap();
        // SAFETY: each block is used within its size, and given back once.
        unsafe {
            let mut n = 1000;
            let mut at = a.alloc(of(n));
            (0..n).for_each(|i| *at.add(i) = i as u8);
            for to in [BIG - 1, BIG, BIG + 1, BIG + 20_000, 5 << 20, BIG + 9, BIG - 9, 700, 6 << 20] {
                at = a.realloc(at, of(n), to);
                assert!((0..n.min(to)).all(|i| *at.add(i) == i as u8), "{n} {to}");
                (n..to).for_each(|i| *at.add(i) = i as u8);
                n = to;
            }
            a.dealloc(at, of(n));
            let zeroed = a.alloc_zeroed(of(3 * BIG));
            assert!((0..3 * BIG).all(|i| *zeroed.add(i) == 0));
            a.dealloc(zeroed, of(3 * BIG));
        }
    }

    #[test]
    fn one_too_big_to_have_is_null() {
        // SAFETY: nothing is written.
        assert!(unsafe { BigApart.alloc(Layout::from_size_align(1 << 60, 8).unwrap()) }.is_null());
    }
}
