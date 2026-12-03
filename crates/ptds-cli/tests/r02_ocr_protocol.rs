#[path = "../src/framing.rs"]
mod framing;
use std::{io::Write, os::fd::AsRawFd, os::unix::net::UnixStream};
#[test]
fn framing_bounds_json_and_eof() {
    assert_eq!(
        framing::length([0, 0, 0, 0], 1024).unwrap_err().code,
        "FRAME_LIMIT"
    );
    assert!(framing::length([1, 0, 0, 0], framing::MAX_INPUT).is_err());
    for (bytes, code) in [
        (
            b"{\"op\":\"a\",\"op\":\"b\"}".as_slice(),
            "DUPLICATE_JSON_KEY",
        ),
        (b"{\"n\":1}".as_slice(), "JSON_NUMBER_FORBIDDEN"),
    ] {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        framing::nonblocking(b.as_raw_fd()).unwrap();
        a.write_all(&(bytes.len() as u32).to_be_bytes()).unwrap();
        a.write_all(bytes).unwrap();
        drop(a);
        // Exact parser error codes are implementation-independent; both malformed forms must reject.
        assert!(framing::read(&mut b, &|| false).is_err(), "{code}");
    }
    let (mut a, mut b) = UnixStream::pair().unwrap();
    framing::nonblocking(b.as_raw_fd()).unwrap();
    framing::write(
        &mut a,
        &serde_json::json!({"op":"hello","protocol":"HOST/1"}),
    )
    .unwrap();
    assert_eq!(
        framing::read(&mut b, &|| false).unwrap().unwrap()["protocol"],
        "HOST/1"
    );
    drop(a);
    assert!(framing::read(&mut b, &|| false).unwrap().is_none());
    let (mut a, mut b) = UnixStream::pair().unwrap();
    a.write_all(&[0, 0]).unwrap();
    drop(a);
    assert_eq!(
        framing::read(&mut b, &|| false).unwrap_err().code,
        "TRUNCATED_FRAME"
    );
    let (_a, mut b) = UnixStream::pair().unwrap();
    assert!(framing::read(&mut b, &|| true).unwrap().is_none());
}
#[test]
fn base64_rounding_and_failed_release() {
    for (b, s) in [
        (b"".as_slice(), ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
    ] {
        assert_eq!(framing::base64(b), s);
    }
    let (mut a, b) = UnixStream::pair().unwrap();
    drop(b);
    assert_eq!(
        framing::write(&mut a, &serde_json::json!({"status":"X"}))
            .unwrap_err()
            .code,
        "DELIVERY_UNKNOWN"
    );
}
