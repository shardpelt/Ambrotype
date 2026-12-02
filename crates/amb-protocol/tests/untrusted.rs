// SPDX-License-Identifier: GPL-3.0-or-later
//! Files the program did not write: a sidecar it can't read is an error, and
//! is left as it is.

use amb_protocol::DevelopState;

#[test]
fn a_sidecar_that_is_not_utf8_is_an_error_and_is_not_overwritten() {
    let dir = std::env::temp_dir().join(format!("amb-untrusted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.xmp");
    let bytes = b"<x:xmpmeta \xff\xfe not text".to_vec();
    std::fs::write(&path, &bytes).unwrap();
    let e = DevelopState::new().save(&path).unwrap_err().to_string();
    assert!(e.contains("a.xmp"), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_dir_all(&dir).ok();
}
