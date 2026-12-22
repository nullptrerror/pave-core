// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! WebAssembly memory grows only when the allocator asks for more, and the standard one asks for
//! 64 KB at a time. An engine can take time in proportion to the whole memory for each step, so a
//! scan that needs a gigabyte would spend most of its time on growing.

/// Takes a quarter more memory than there is if the memory has grown since the last call. The
/// allocator keeps it for later. Does nothing on other platforms.
#[inline]
pub fn grow_ahead() {
    #[cfg(target_arch = "wasm32")]
    {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        const LEAST: usize = 16 << 20;
        const MOST: usize = 256 << 20;
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        let pages = || core::arch::wasm32::memory_size::<0>();
        let now = pages();
        if now > SEEN.load(Relaxed) {
            let step = (now * (65_536 / 4)).clamp(LEAST, MOST);
            let mut ahead: Vec<u8> = Vec::new();
            // Without that much memory left, the scan goes on in small steps.
            let _ = ahead.try_reserve_exact(step);
            drop(std::hint::black_box(ahead));
            SEEN.store(pages(), Relaxed);
        }
    }
}
