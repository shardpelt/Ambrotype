// SPDX-License-Identifier: GPL-3.0-or-later
//! Keywords as the Mac's Finder tags, so a folder sorts and groups by them
//! there. A tag is on the file (an extended attribute), not in it: a raw's
//! bytes stay as they are. The tags are a binary property list of names, each
//! with an optional colour after a line break ("Red\n6"). On other systems
//! nothing is written.

use std::path::Path;

/// The most bytes of tags read or written; macOS keeps far less on a file.
#[cfg(any(target_os = "macos", test))]
const MAX_BYTES: usize = 1 << 20;

/// `photo`'s keywords went from `before` to `after`: give its file the Finder
/// tags of `after`, and take off those that are gone. Tags the person made in
/// the Finder stay. The keywords are saved elsewhere by now, so a file that
/// can't be tagged (read-only, a drive without them) is only logged.
pub fn follow(photo: &Path, before: &[String], after: &[String]) {
    if before == after {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Err(e) = mac::follow(photo, before, after) {
        eprintln!("Finder tags of {}: {e}", photo.display());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = photo;
}

/// `tags` without the keywords that went, and with those it lacks.
#[cfg(any(target_os = "macos", test))]
fn merged(tags: &[String], before: &[String], after: &[String]) -> Vec<String> {
    let name = |s: &str| s.split('\n').next().unwrap_or("").trim().to_lowercase();
    let has = |list: &[String], tag: &str| list.iter().any(|k| name(k) == name(tag));
    let mut out = tags.to_vec();
    out.retain(|t| !has(before, t) || has(after, t));
    for k in after {
        if !has(&out, k) {
            out.push(k.clone());
        }
    }
    out
}

/// `tags` as a binary property list: an array of strings. `None` when there
/// are more than one can count.
#[cfg(any(target_os = "macos", test))]
fn encode(tags: &[String]) -> Option<Vec<u8>> {
    /// An object's first bytes: its kind, and how many items follow.
    fn head(out: &mut Vec<u8>, kind: u8, n: usize) {
        if n < 15 {
            out.push(kind | n as u8);
        } else {
            out.extend([kind | 0x0f, 0x12]);
            out.extend((n as u32).to_be_bytes());
        }
    }
    // Object 0 is the array; its strings are 1, 2, …
    let count = u16::try_from(tags.len()).ok()?.checked_add(1)?;
    let mut out = b"bplist00".to_vec();
    let mut offsets = vec![out.len() as u32];
    head(&mut out, 0xa0, tags.len());
    out.extend((1..count).flat_map(u16::to_be_bytes));
    for t in tags {
        offsets.push(out.len() as u32);
        if t.is_ascii() {
            head(&mut out, 0x50, t.len());
            out.extend(t.as_bytes());
        } else {
            let units: Vec<u16> = t.encode_utf16().collect();
            head(&mut out, 0x60, units.len());
            out.extend(units.iter().flat_map(|u| u.to_be_bytes()));
        }
    }
    let table = out.len() as u64;
    out.extend(offsets.iter().flat_map(|o| o.to_be_bytes()));
    // The trailer: 4-byte offsets, 2-byte references, the array on top.
    out.extend([0, 0, 0, 0, 0, 0, 4, 2]);
    out.extend(u64::from(count).to_be_bytes());
    out.extend(0u64.to_be_bytes());
    out.extend(table.to_be_bytes());
    (out.len() <= MAX_BYTES).then_some(out)
}

/// The strings of a binary property list that is an array of them; `None`
/// for anything else.
#[cfg(any(target_os = "macos", test))]
fn decode(data: &[u8]) -> Option<Vec<String>> {
    let number = |at: usize, size: usize| -> Option<usize> {
        let bytes = data.get(at..at.checked_add(size)?)?;
        let n = bytes
            .iter()
            .try_fold(0u64, |n, b| Some(n.checked_mul(256)? + u64::from(*b)))?;
        usize::try_from(n).ok()
    };
    // An object's kind, how many items it has, and where they start.
    let head = |at: usize| -> Option<(u8, usize, usize)> {
        let b = *data.get(at)?;
        if b & 0x0f != 0x0f {
            return Some((b >> 4, usize::from(b & 0x0f), at + 1));
        }
        let int = *data.get(at + 1)?;
        let size = 1usize << (int & 0x0f).min(4);
        (int >> 4 == 1).then_some(())?;
        Some((b >> 4, number(at + 2, size)?, at + 2 + size))
    };
    if !data.starts_with(b"bplist00") || data.len() > MAX_BYTES {
        return None;
    }
    let trailer = data.len().checked_sub(32)?;
    let (offset, reference) = (number(trailer + 6, 1)?, number(trailer + 7, 1)?);
    let (top, table) = (number(trailer + 16, 8)?, number(trailer + 24, 8)?);
    let place = |i: usize| number(table.checked_add(i.checked_mul(offset)?)?, offset);
    let (0xa, count, refs) = head(place(top)?)? else {
        return None;
    };
    let (mut out, mut read) = (Vec::new(), 0);
    for i in 0..count {
        let (kind, len, at) = head(place(number(
            refs.checked_add(i.checked_mul(reference)?)?,
            reference,
        )?)?)?;
        let size = len.checked_mul(if kind == 6 { 2 } else { 1 })?;
        let bytes = data.get(at..at.checked_add(size)?)?;
        // Many references to one long text would fill the memory.
        read += size + 1;
        (read <= data.len()).then_some(())?;
        out.push(match kind {
            5 => String::from_utf8(bytes.to_vec()).ok()?,
            6 => {
                let units = bytes
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]));
                char::decode_utf16(units).collect::<Result<_, _>>().ok()?
            }
            _ => return None,
        });
    }
    Some(out)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{MAX_BYTES, decode, encode, merged};
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::io::{Error, ErrorKind, Result};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    const NAME: &CStr = c"com.apple.metadata:_kMDItemUserTags";
    /// "Attribute not found" (sys/errno.h).
    const ENOATTR: i32 = 93;

    unsafe extern "C" {
        fn getxattr(
            path: *const c_char,
            name: *const c_char,
            value: *mut c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> isize;
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> c_int;
    }

    pub(super) fn follow(photo: &Path, before: &[String], after: &[String]) -> Result<()> {
        let path = CString::new(photo.as_os_str().as_bytes())?;
        let tags = read(&path)?;
        let new = merged(&tags, before, after);
        if new == tags {
            return Ok(());
        }
        let bytes = encode(&new).ok_or_else(|| Error::other("too many keywords"))?;
        // SAFETY: both names end in a NUL, and `bytes` is as long as we say.
        let failed = unsafe {
            setxattr(
                path.as_ptr(),
                NAME.as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len(),
                0,
                0,
            )
        };
        if failed == 0 {
            Ok(())
        } else {
            Err(Error::last_os_error())
        }
    }

    /// The file's tags; an error for tags we can't read, so they aren't
    /// written over.
    pub(super) fn read(path: &CStr) -> Result<Vec<String>> {
        let mut bytes = vec![0u8; MAX_BYTES];
        // SAFETY: both names end in a NUL, and `bytes` has the room we say.
        let len = unsafe {
            getxattr(
                path.as_ptr(),
                NAME.as_ptr(),
                bytes.as_mut_ptr().cast(),
                bytes.len(),
                0,
                0,
            )
        };
        let Ok(len) = usize::try_from(len) else {
            let e = Error::last_os_error();
            return match e.raw_os_error() {
                Some(ENOATTR) => Ok(Vec::new()),
                _ => Err(e),
            };
        };
        decode(&bytes[..len])
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "tags in a form we don't know"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn keywords_come_and_go_and_the_persons_own_tags_stay() {
        let tags = list(&["Red\n6", "Work", "sea"]);
        let got = merged(&tags, &list(&["Sea", "old"]), &list(&["dog", "red"]));
        assert_eq!(got, ["Red\n6", "Work", "dog"]);
        assert_eq!(merged(&tags, &[], &list(&["SEA"])), tags);
    }

    #[test]
    fn a_list_reads_back() {
        let long = "x".repeat(300);
        let mut tags = list(&[
            "",
            "sea",
            "Red\n6",
            "Zürich",
            "海",
            "🐕",
            "fifteen letters",
            &long,
        ]);
        assert_eq!(decode(&encode(&tags).unwrap()).unwrap(), tags);
        tags.extend((0..400).map(|i| format!("keyword {i}")));
        assert_eq!(decode(&encode(&tags).unwrap()).unwrap(), tags);
        assert_eq!(decode(&encode(&[]).unwrap()).unwrap(), list(&[]));
        // More than the limits: nothing, not a cut list.
        assert!(encode(&vec![String::new(); 70_000]).is_none());
        assert!(encode(&["x".repeat(MAX_BYTES)]).is_none());
    }

    /// Written by Python's plistlib, with 1-byte references as the Finder's.
    #[test]
    fn another_writers_list_is_read() {
        let mut data = b"bplist00\xa2\x01\x02URed\n6b".to_vec();
        data.extend([0x6d, 0x77, 0x72, 0x5a]); // 海牚, any two characters
        data.extend([8, 11, 17]);
        data.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        for n in [3u64, 0, 22] {
            data.extend(n.to_be_bytes());
        }
        assert_eq!(decode(&data).unwrap(), ["Red\n6", "\u{6d77}\u{725a}"]);
    }

    #[test]
    fn a_damaged_list_is_refused_not_a_crash() {
        let good = encode(&list(&["sea", "Zürich", "a longer keyword than fifteen"])).unwrap();
        for cut in 0..good.len() {
            let _ = decode(&good[..cut]);
        }
        for at in 0..good.len() {
            for b in [0, 1, 0x0f, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[at] = b;
                let _ = decode(&bad);
            }
        }
        // One long text named many times is refused, not copied each time.
        let mut many = b"bplist00".to_vec();
        many.extend([0xaf, 0x11, 0x10, 0x00]);
        many.extend([1u8; 0x1000]);
        let text = many.len() as u16;
        many.extend([0x5f, 0x11, 0x10, 0x00]);
        many.extend([b'x'; 0x1000]);
        let table = many.len() as u64;
        many.extend([0, 8]);
        many.extend(text.to_be_bytes());
        many.extend([0, 0, 0, 0, 0, 0, 2, 1]);
        for n in [2, 0, table] {
            many.extend(n.to_be_bytes());
        }
        assert_eq!(decode(&many), None);
    }

    /// On a Mac: the file itself, and Apple's own reader of the list.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_gets_the_tags_and_apple_reads_them() {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::env::temp_dir().join(format!("amb-finder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("Zürich 1.nef");
        std::fs::write(&photo, b"raw").unwrap();
        let path = std::ffi::CString::new(photo.as_os_str().as_bytes()).unwrap();
        follow(&photo, &[], &list(&["sea", "Zürich"]));
        assert_eq!(mac::read(&path).unwrap(), ["sea", "Zürich"]);
        follow(&photo, &list(&["sea", "Zürich"]), &list(&["Zürich", "dog"]));
        assert_eq!(mac::read(&path).unwrap(), ["Zürich", "dog"]);
        assert_eq!(std::fs::read(&photo).unwrap(), b"raw");

        let plist = dir.join("tags.plist");
        std::fs::write(&plist, encode(&list(&["sea", "Zürich"])).unwrap()).unwrap();
        let run = |args: &[&str]| {
            let out = std::process::Command::new("plutil")
                .args(args)
                .arg(&plist)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        let xml = run(&["-convert", "xml1", "-o", "-"]);
        assert!(xml.contains("<string>sea</string>") && xml.contains("<string>Zürich</string>"));
        run(&["-convert", "binary1"]);
        let theirs = decode(&std::fs::read(&plist).unwrap()).unwrap();
        assert_eq!(theirs, ["sea", "Zürich"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
