//! Local recognition of a single bounded grayscale raster. There is no Store or file-path input.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub type OcrResult<T> = Result<T, &'static str>;
pub const MAX_EDGE: usize = 2048;
pub const MAX_PACKET: usize = 4 + MAX_EDGE * MAX_EDGE;
pub fn unpack_request(packet: &[u8]) -> OcrResult<([u8; 16], &[u8])> {
    if packet.len() > 16 + MAX_PACKET { return Err("REPORT_IMAGE_LIMIT"); }
    let (id, raster) = packet.split_at_checked(16).ok_or("OCR_SCHEMA")?;
    Raster::parse(raster)?;
    Ok((id.try_into().map_err(|_| "OCR_SCHEMA")?, raster))
}

const TIME_LIMIT: Duration = Duration::from_secs(30);
const MAX_OUTPUT: usize = 512 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Line {
    text: String,
    bounds: [u16; 4],
}

#[derive(Serialize)]
pub struct Reading {
    engine: &'static str,
    lines: Vec<Line>,
}

struct Raster<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u8],
}

impl<'a> Raster<'a> {
    fn parse(packet: &'a [u8]) -> OcrResult<Self> {
        let header = packet.get(..4).ok_or("OCR_SCHEMA")?;
        let width = u16::from_be_bytes([header[0], header[1]]) as usize;
        let height = u16::from_be_bytes([header[2], header[3]]) as usize;
        if !(1..=MAX_EDGE).contains(&width) || !(1..=MAX_EDGE).contains(&height)
            || packet.len() - 4 != width * height {
            return Err("REPORT_IMAGE_LIMIT");
        }
        Ok(Self { width, height, pixels: &packet[4..] })
    }
}

struct Deadline<'a> {
    start: Instant,
    cancelled: &'a AtomicBool,
}

impl Deadline<'_> {
    fn check(&self) -> OcrResult<()> {
        if self.cancelled.load(Ordering::Acquire) { return Err("CANCELLED"); }
        if self.start.elapsed() >= TIME_LIMIT { return Err("REPORT_TIMEOUT"); }
        Ok(())
    }
}

pub fn recognize(packet: &[u8], cancelled: &AtomicBool) -> OcrResult<Reading> {
    let image = Raster::parse(packet)?;
    let deadline = Deadline { start: Instant::now(), cancelled };
    deadline.check()?;
    let reading = platform::read(&image, &deadline)?;
    deadline.check()?;
    if reading.lines.len() > 512 { return Err("REPORT_TEXT_LIMIT"); }
    for line in &reading.lines {
        let [x1, y1, x2, y2] = line.bounds;
        if line.text.is_empty() || line.text.len() > 4096 || line.text.chars().any(char::is_control)
            || x1 >= x2 || y1 >= y2 || x2 > 10_000 || y2 > 10_000 {
            return Err("OCR_SCHEMA");
        }
    }
    Ok(reading)
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    unsafe extern "C" {
        fn ptds_vision_lines(pixels: *const u8, width: usize, height: usize,
            output: *mut u8, capacity: usize, stopped: extern "C" fn(*const c_void) -> bool,
            context: *const c_void) -> isize;
    }
    extern "C" fn stopped(context: *const c_void) -> bool {
        // The synchronous native call drains its cancellation queue before returning.
        unsafe { (&*context.cast::<Deadline<'_>>()).check().is_err() }
    }
    pub(super) fn read(image: &Raster<'_>, deadline: &Deadline<'_>) -> OcrResult<Reading> {
        let mut output = vec![0; MAX_OUTPUT];
        let size = unsafe { ptds_vision_lines(image.pixels.as_ptr(), image.width, image.height,
            output.as_mut_ptr(), output.len(), stopped, (deadline as *const Deadline<'_>).cast()) };
        deadline.check()?;
        if size == -2 { return Err("REPORT_TEXT_LIMIT"); }
        if size <= 0 || size as usize > output.len() { return Err("REPORT_READER_FAILED"); }
        let lines = serde_json::from_slice(&output[..size as usize]).map_err(|_| "OCR_SCHEMA")?;
        Ok(Reading { engine: "Apple Vision", lines })
    }
}

#[cfg(target_os = "linux")]
#[path = "report_ocr_linux.rs"]
mod platform;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod platform {
    use super::*;
    pub(super) fn read(_: &Raster<'_>, _: &Deadline<'_>) -> OcrResult<Reading> {
        Err("REPORT_MODEL_UNAVAILABLE")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_request_binds_exact_dimensions_before_recognition() {
        let mut packet = vec![0x2a; 16];
        packet.extend([0, 2, 0, 1, 0, 255]);
        let (id, data) = unpack_request(&packet).unwrap();
        assert_eq!(id, [0x2a;16]);
        assert_eq!(Raster::parse(data).unwrap().pixels, &[0, 255]);
        packet.pop();
        assert_eq!(unpack_request(&packet).unwrap_err(), "REPORT_IMAGE_LIMIT");
        assert_eq!(unpack_request(&[0;15]).unwrap_err(), "OCR_SCHEMA");
        assert!(recognize(&[0,1,0,1,255], &AtomicBool::new(true)).is_err_and(|e| e=="CANCELLED"));
    }
}
