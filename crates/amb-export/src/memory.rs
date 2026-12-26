// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether this computer has the memory free that a big picture takes. An
//! allocation that fails ends the program, and with it what isn't saved, so
//! this is asked before the first buffer is made (owner's choice, 2026-12-26).

use crate::{Error, Format};

impl Format {
    /// Memory an export takes per pixel at its peak, from the resize on:
    /// `amb render` at 20 megapixels (AVIF at 5) took 16 to 25 bytes, AVIF 45
    /// and EXR 37 (2026-12-26).
    pub(crate) fn bytes_each(self) -> u64 {
        match self {
            Format::Avif => 45,
            Format::Exr => 37,
            _ => 25,
        }
    }
}

/// Refuse a `w × h` picture that takes more memory than is free now, at
/// `each` bytes a pixel. Where the system can't say, nothing is refused.
pub(crate) fn check(w: u64, h: u64, each: u64) -> Result<(), Error> {
    let need = w.saturating_mul(h).saturating_mul(each);
    match free() {
        Some(free) if need > free => Err(Error::Unsupported(format!(
            "A picture of {w} × {h} pixels takes about {} GB of memory to make, more than the {} GB this computer can give it now. Close other programs, or choose a smaller size.",
            gb(need),
            gb(free)
        ))),
        _ => Ok(()),
    }
}

fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / f64::from(1 << 30))
}

#[cfg(test)]
thread_local! {
    /// What [`free`] says on this thread, for a test.
    pub(crate) static FREE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

fn free() -> Option<u64> {
    #[cfg(test)]
    if let Some(free) = FREE.get() {
        return Some(free);
    }
    system_free()
}

/// Memory and swap that programs can still take.
#[cfg(target_os = "linux")]
fn system_free() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb = |name: &str| -> Option<u64> {
        let line = info.lines().find_map(|l| l.strip_prefix(name))?;
        line.trim().strip_suffix(" kB")?.trim().parse().ok()
    };
    Some((kb("MemAvailable:")? + kb("SwapFree:").unwrap_or(0)) * 1024)
}

/// What this program can still allocate, the page file included.
#[cfg(windows)]
fn system_free() -> Option<u64> {
    /// `MEMORYSTATUSEX` of the Windows API (sysinfoapi.h).
    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: size_of::<MemoryStatus>() as u32,
        ..MemoryStatus::default()
    };
    // SAFETY: the struct has the API's layout and says its own length.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    ok.then_some(status.avail_page_file)
}

/// The memory the Mac has: macOS frees and swaps as programs ask for more,
/// so what is free at one moment says little.
#[cfg(target_os = "macos")]
fn system_free() -> Option<u64> {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            old: *mut c_void,
            old_len: *mut usize,
            new: *mut c_void,
            new_len: usize,
        ) -> c_int;
    }
    let (mut size, mut len) = (0u64, size_of::<u64>());
    // SAFETY: `hw.memsize` is a 64-bit number, and `len` says that is the room.
    let failed = unsafe {
        sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut size).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (failed == 0 && size > 0).then_some(size)
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn system_free() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use amb_engine::buffer::Image;

    #[test]
    fn a_picture_past_the_free_memory_is_refused_with_both_sizes() {
        FREE.set(Some(8 << 30));
        assert!(check(5000, 4000, 40).is_ok());
        let e = check(20_000, 20_000, 40).unwrap_err().to_string();
        assert!(e.contains("14.9 GB") && e.contains("the 8.0 GB"), "{e}");
        assert!(check(u64::MAX, 2, 40).is_err());
    }

    #[test]
    fn an_export_and_a_collage_ask_before_they_start() {
        let photo = Image::from_fn(8, 8, |_, _| [0.2; 3]);
        let mut s = crate::ExportSettings::new(Format::Png);
        s.enlarge = true;
        s.resize = crate::Resize::Exact(400, 300);
        let template = crate::collage::Template::from_json(
            r##"{ "format": "ambrotype-collage/1", "width": 400, "height": 300,
                "background": "#000000", "free": true, "cells": [ [0, 0, 1, 1] ] }"##,
        )
        .unwrap();
        let export = |s: &_| crate::export_bytes(&photo, &Default::default(), s).map(|_| ());
        let collage = || crate::collage::Canvas::new(&template).map(|_| ());
        assert!(export(&s).is_ok() && collage().is_ok());
        FREE.set(Some(1 << 20));
        let mut border = s.clone();
        border.border = Some(serde_json::from_str(r#"{ "width": 5.0 }"#).unwrap());
        for refused in [export(&s), export(&border), collage()] {
            let e = refused.unwrap_err().to_string();
            assert!(e.contains("can give it now"), "{e}");
        }
    }

    /// Every system we build for says it, in bytes.
    #[cfg(any(target_os = "linux", windows, target_os = "macos"))]
    #[test]
    fn the_system_says_what_is_free() {
        let free = system_free().expect("an answer");
        assert!((64 << 20..1 << 50).contains(&free), "{free}");
    }
}
