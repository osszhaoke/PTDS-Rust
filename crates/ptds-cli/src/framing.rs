//! Private HOST/1 pipes. Length/JSON bounds, duplicate-key rejection and bounded I/O.
use ptds_app::{Error, Result, canonical};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    os::fd::AsRawFd,
    time::{Duration, Instant},
};
pub const MAX_INPUT: usize = 10 * 1024 * 1024;
pub const MAX_OUTPUT: usize = 24 * 1024 * 1024;
pub fn nonblocking(fd: i32) -> Result<()> {
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    // Darwin SDK fcntl.h: F_GETFL=3, F_SETFL=4, O_NONBLOCK=4. Only an owned pipe.
    let flags = unsafe { fcntl(fd, 3) };
    if flags < 0 || unsafe { fcntl(fd, 4, flags | 4) } < 0 {
        return Err(Error::new("PIPE_IO"));
    }
    Ok(())
}
pub fn length(header: [u8; 4], max: usize) -> Result<usize> {
    let n = u32::from_be_bytes(header) as usize;
    if n == 0 || n > max {
        return Err(Error::new("FRAME_LIMIT"));
    }
    Ok(n)
}
pub fn read<R: Read + AsRawFd>(r: &mut R, stop: &dyn Fn() -> bool) -> Result<Option<Value>> {
    let mut header = [0; 4];
    let mut filled = 0;
    let mut started = None;
    while filled < 4 {
        if stop() {
            return Ok(None);
        }
        match r.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err(Error::new("TRUNCATED_FRAME")),
            Ok(n) => {
                filled += n;
                started.get_or_insert(Instant::now());
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(_) => return Err(Error::new("PIPE_IO")),
        }
        if started.is_some_and(|t| Instant::now().duration_since(t) > Duration::from_secs(5)) {
            return Err(Error::new("FRAME_TIMEOUT"));
        }
    }
    let mut b = vec![0; length(header, MAX_INPUT)?];
    let mut n = 0;
    let start = Instant::now();
    while n < b.len() {
        if stop() {
            return Ok(None);
        }
        if start.elapsed() > Duration::from_secs(5) {
            return Err(Error::new("FRAME_TIMEOUT"));
        }
        match r.read(&mut b[n..]) {
            Ok(0) => return Err(Error::new("TRUNCATED_FRAME")),
            Ok(k) => n += k,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(_) => return Err(Error::new("PIPE_IO")),
        }
    }
    Ok(Some(canonical::parse(&b)?))
}
pub fn write<W: Write>(w: &mut W, v: &Value) -> Result<()> {
    let b = canonical::bytes(v)?;
    if b.is_empty() || b.len() > MAX_OUTPUT {
        return Err(Error::new("FRAME_LIMIT"));
    }
    let mut framed = (b.len() as u32).to_be_bytes().to_vec();
    framed.extend(b);
    let mut n = 0;
    let start = Instant::now();
    while n < framed.len() {
        if start.elapsed() > Duration::from_secs(5) {
            return Err(Error::new("DELIVERY_UNKNOWN"));
        }
        match w.write(&framed[n..]) {
            Ok(0) => return Err(Error::new("DELIVERY_UNKNOWN")),
            Ok(k) => n += k,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(_) => return Err(Error::new("DELIVERY_UNKNOWN")),
        }
    }
    w.flush().map_err(|_| Error::new("DELIVERY_UNKNOWN"))
}
pub use ptds_app::canonical::base64;
