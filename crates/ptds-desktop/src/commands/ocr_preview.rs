//! Stateless experiment. The main window supplies a raster or locally selected document bytes.
//! These commands have no filesystem path, catalog action, credential or Store parameter.
use crate::report_ocr::{self, Reading};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use tauri::ipc::{InvokeBody, Request};

static ACTIVE: Mutex<Option<([u8; 16], Arc<AtomicBool>)>> = Mutex::new(None);
const FILE_LIMIT: usize = 10 * 1024 * 1024;

fn main_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" { Ok(()) } else { Err("WINDOW_DENIED".into()) }
}

fn binary<'a>(request: &'a Request<'_>, max: usize) -> Result<&'a [u8], String> {
    match request.body() {
        InvokeBody::Raw(data) if !data.is_empty() && data.len() <= max => Ok(data),
        InvokeBody::Raw(_) => Err("FILE_SIZE_LIMIT".into()),
        _ => Err("OCR_SCHEMA".into()),
    }
}

struct ActiveJob;
impl Drop for ActiveJob {
    fn drop(&mut self) {
        if let Ok(mut slot) = ACTIVE.lock() { slot.take(); }
    }
}

#[tauri::command]
pub async fn report_ocr_pixels(window: tauri::WebviewWindow, request: Request<'_>) -> Result<Reading, String> {
    main_window(&window)?;
    let packet = binary(&request, 16 + report_ocr::MAX_PACKET)?;
    let (job, data) = report_ocr::unpack_request(packet)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    let permit = {
        let mut slot = ACTIVE.lock().map_err(|_| "REPORT_READER_FAILED")?;
        if slot.is_some() { return Err("HOST_BUSY".into()); }
        *slot = Some((job, Arc::clone(&cancelled)));
        ActiveJob
    };
    let pixels = data.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        report_ocr::recognize(&pixels, &cancelled).map_err(str::to_owned)
    }).await.map_err(|_| "REPORT_READER_FAILED")?
}

#[tauri::command]
pub fn report_ocr_cancel(window: tauri::WebviewWindow, job: [u8; 16]) -> Result<(), String> {
    main_window(&window)?;
    let active = ACTIVE.lock().map_err(|_| "REPORT_READER_FAILED")?;
    if let Some((id, flag)) = &*active {
        if id == &job { flag.store(true, Ordering::Release); }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn rasterize(bytes: &[u8], page: u32) -> Result<serde_json::Value, String> {
    unsafe extern "C" { fn ptds_preview_pdf_pages(bytes: *const u8, count: usize) -> i32; }
    let media = ptds_app::report::checked_media(bytes).map_err(|e| e.code.to_owned())?;
    let pages = match media {
        "application/pdf" => match unsafe { ptds_preview_pdf_pages(bytes.as_ptr(), bytes.len()) } {
            -1 => return Err("REPORT_ENCRYPTED".into()),
            -2 => return Err("REPORT_PAGE_LIMIT".into()),
            n @ 1..=32 => n as u32,
            _ => return Err("REPORT_UNREADABLE".into()),
        },
        "image/heic" => 1,
        _ => return Err("REPORT_FORMAT_UNSUPPORTED".into()),
    };
    if page == 0 || page > pages { return Err("REPORT_PAGE_LIMIT".into()); }
    let pixels = super::reports::render_original(bytes,page).map_err(|e| e.code.to_owned())?;
    Ok(serde_json::json!({"pages":pages,"jpeg":ptds_app::canonical::base64(&pixels)}))
}

#[cfg(not(target_os = "macos"))]
fn rasterize(_: &[u8], _: u32) -> Result<serde_json::Value, String> {
    Err("OCR_NATIVE_PAGE_UNAVAILABLE".into())
}

static RENDERING: AtomicBool = AtomicBool::new(false);
struct RenderPermit;
impl Drop for RenderPermit {
    fn drop(&mut self) { RENDERING.store(false, Ordering::Release); }
}
#[tauri::command]
pub async fn report_ocr_page(window: tauri::WebviewWindow, request: Request<'_>) -> Result<serde_json::Value, String> {
    main_window(&window)?;
    let packet = binary(&request, FILE_LIMIT+1)?;
    let (&page, bytes) = packet.split_first().ok_or("REPORT_INVALID")?;
    if page == 0 || page > 32 || bytes.is_empty() { return Err("REPORT_PAGE_LIMIT".into()); }
    RENDERING.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).map_err(|_| "HOST_BUSY")?;
    let permit = RenderPermit;
    let bytes = bytes.to_vec();
    tauri::async_runtime::spawn_blocking(move || {
        let _render = permit;
        rasterize(&bytes, u32::from(page))
    }).await.map_err(|_| "REPORT_READER_FAILED")?
}
