//! Native selections are capabilities issued by the picker, never paths supplied by the WebView.
use super::*;
use std::{collections::BTreeMap, fs::{self, File}, io::Read, path::{Path,PathBuf}};
use ptds_sqlite::catalog::FileLocation;

const MAX_BYTES:u64=10*1024*1024;
#[derive(Clone)]
pub struct Selected { path:PathBuf, device:u64, inode:u64, length:u64, changed:Option<std::time::SystemTime> }
fn unavailable()->Error { Error::new("ORIGINAL_LOCATION_UNAVAILABLE") }
fn identity(m:&fs::Metadata)->(u64,u64){
    #[cfg(unix)] {use std::os::unix::fs::MetadataExt;(m.dev(),m.ino())}
    #[cfg(not(unix))] {let _=m;(0,0)}
}
impl Selected {
    fn inspect(path:&Path, report:bool)->Result<Self>{
        let pathname=path.to_str().filter(|p|p.len()<=4096 && !p.chars().any(char::is_control)).ok_or_else(unavailable)?;
        let formats:&[&str]=if report{&["pdf","png","jpg","jpeg","heic","heif"]}else{&["csv","xlsx","png"]};
        if !path.is_absolute() || !formats.contains(&path.extension().and_then(|e|e.to_str()).unwrap_or("").to_lowercase().as_str()){
            return Err(Error::new("FILE_FORMAT_UNSUPPORTED"));
        }
        let m=fs::symlink_metadata(path).map_err(|_|unavailable())?;
        if !m.is_file() || m.len()==0 || m.len()>MAX_BYTES {return Err(Error::new("FILE_SIZE_LIMIT"));}
        let canonical=path.canonicalize().map_err(|_|unavailable())?;
        if canonical.to_str()!=Some(pathname){return Err(unavailable());}
        let (device,inode)=identity(&m);
        Ok(Self{path:canonical,device,inode,length:m.len(),changed:m.modified().ok()})
    }
    fn open(&self)->Result<File>{
        let file=File::open(&self.path).map_err(|_|unavailable())?;
        let m=file.metadata().map_err(|_|unavailable())?;
        if !m.is_file() || identity(&m)!=(self.device,self.inode) || m.len()!=self.length || m.modified().ok()!=self.changed {
            return Err(Error::new("ORIGINAL_REPLACED"));
        }
        Ok(file)
    }
    pub(super) fn label(&self)->&str {self.path.file_name().and_then(|s|s.to_str()).unwrap_or("")}
    pub(super) fn contents(&self,cancel:&dyn Fn()->bool)->Result<(Vec<u8>,FileLocation)>{
        // Hash the same chunk stream retained for parsing. No separate pathname read is trusted.
        struct CopyRead<'a>{file:File,data:&'a mut Vec<u8>}
        impl Read for CopyRead<'_>{fn read(&mut self,b:&mut[u8])->std::io::Result<usize>{
            let n=self.file.read(b)?;if self.data.len()+n>MAX_BYTES as usize{return Err(std::io::Error::other("file limit"));}
            self.data.extend_from_slice(&b[..n]);Ok(n)
        }}
        let file=self.open()?;let mut data=Vec::with_capacity(self.length as usize);
        let (digest,length)=ptds_app::canonical::reader_hash(&mut CopyRead{file,data:&mut data},MAX_BYTES,cancel)?;
        self.open()?;if length!=self.length{return Err(Error::new("ORIGINAL_REPLACED"));}
        let location=FileLocation{path:self.path.to_string_lossy().into(),device:self.device,inode:self.inode,length,digest};
        Ok((data,location))
    }
    #[cfg(feature="engineering")]
    pub fn load(&self,mapping:Option<crate::imports::work::ChosenMapping>,cancel:&dyn Fn()->bool)->Result<crate::imports::work::Loaded>{
        let (data,location)=self.contents(cancel)?;
        use crate::imports::work::Loaded;
        let ext=self.path.extension().and_then(|s|s.to_str()).unwrap_or("");
        use crate::imports::work::ChosenMapping::*;
        if let Some(choice)=mapping{
            let digest=match &choice{Csv(d,_,_)|Sheet(d,_)|Workbook(d,_)=>d};
            if digest!=&location.digest{return Err(Error::new("ORIGINAL_REPLACED"))}
            return match choice{
               Csv(_,m,edits) if ext.eq_ignore_ascii_case("csv")=>{
                    match ptds_app::mapped_table::corrected_candidate(data.clone(),&m,&edits,cancel){
                       Ok(candidate)=>Ok(Loaded::Preview(candidate,Some(location))),
                       Err(e) if e.code=="INVALID_DATE"&&e.physical_line.is_some()=>Ok(Loaded::Columns(json!({"digest":location.digest,"invalid_date":ptds_app::mapped_table::invalid_date_row(&data,&m,e.physical_line.unwrap(),cancel)?}))),
                       Err(e)=>Err(e)
                    }
               },
               Sheet(_,sheet) if ext.eq_ignore_ascii_case("xlsx")=>Ok(Loaded::Columns(ptds_app::workbook::options(&data,&sheet,cancel)?)),
               Workbook(_,m) if ext.eq_ignore_ascii_case("xlsx")=>Ok(Loaded::Preview(ptds_app::workbook::candidate(data,&m,cancel)?,Some(location))),
               _=>Err(Error::new("FILE_FORMAT_UNSUPPORTED"))
            }
        }
        if ext.eq_ignore_ascii_case("xlsx"){return Ok(Loaded::Columns(ptds_app::workbook::sheet_names(&data)?))}
        if ext.eq_ignore_ascii_case("csv") {
            // Inspect the bounded first physical line before invoking the ordinary
            // parser. Malformed standard input stays on its original error path.
            let line=data.strip_prefix(&[239,187,191]).unwrap_or(&data).split(|&b|b==b'\n'||b==b'\r').next().unwrap_or_default();
            let standard_header=ptds_app::csv_input::HEADER.join(",");
            if line!=standard_header.as_bytes() && line!=b"metric,value,unit,date,utc_offset" {
                match ptds_app::csv_input::parse(data.clone(),&ptds_app::definitions()?,cancel) {
                    Ok(standard)=>return Ok(Loaded::Preview(standard.into_candidate(),Some(location))),
                    Err(e) if matches!(e.code,"CSV_HEADER"|"INVALID_UTF8"|"CSV_QUOTE"|"CSV_COLUMNS")=>{},
                    Err(e)=>return Err(e),
                }
                return Ok(Loaded::Columns(ptds_app::mapped_table::options(&data,cancel)?))
            }
        }
        if ext.eq_ignore_ascii_case("csv") {
            let parsed=ptds_app::csv_input::parse(data,&ptds_app::definitions()?,cancel)?;
            return Ok(Loaded::Preview(parsed.into_candidate(),Some(location)));
        }
        if !ext.eq_ignore_ascii_case("png"){return Err(Error::new("FILE_FORMAT_UNSUPPORTED"))}
        match crate::imports::inspect_selected_png(data,cancel)? {
            crate::imports::ImageReview::Mapped(candidate)=>Ok(Loaded::Preview(candidate,Some(location))),
            crate::imports::ImageReview::NeedsReview(hint)=>{
                let (bytes,again)=self.contents(cancel)?;
                if location.digest!=again.digest {return Err(Error::new("ORIGINAL_REPLACED"));}
                Ok(Loaded::UnmappedImage{bytes,hint})
            }
        }
    }
}
#[derive(Default)]
pub struct Book{files:BTreeMap<String,Selected>}
impl Book {
    pub fn replace(&mut self,paths:&[String],ids:&dyn Ids,report:bool)->Result<Value>{
        if paths.len()>20{return Err(Error::new("FILE_BATCH_LIMIT"));}
        // Complete metadata preflight for every selection before reading any contents.
        if report && paths.len()!=1{return Err(Error::new("FILE_BATCH_LIMIT"));}
        let checked=paths.iter().map(|s|Selected::inspect(Path::new(s),report)).collect::<Result<Vec<_>>>()?;
        let mut files=BTreeMap::new();let mut list=Vec::new();
        for f in checked{
            let id=ids.next()?;
            list.push(if report{json!({"id":id,"name":f.label()})}else{json!({"id":id,"name":f.label(),"path":f.path,"length":f.length})});
            files.insert(id,f);
        }
        self.files=files;Ok(Value::Array(list))
    }
    pub fn get(&self,id:&str)->Result<Selected>{
        self.files.get(id).cloned().ok_or(Error::new("PREVIEW_EXPIRED"))
    }
}
/// Open an AppKit sheet owned by this exact WebView window. No shell process or
/// caller-supplied pathname participates in selecting a file.
#[cfg(target_os="macos")]
pub async fn pick(window: &tauri::WebviewWindow,report:bool) -> Result<Vec<String>> {
    use std::ffi::{CStr, CString, c_char, c_void};
    type Reply = tauri::async_runtime::Sender<Result<Vec<String>>>;
    type Callback = extern "C" fn(*mut c_void, i32, usize, *const *const c_char);
    unsafe extern "C" {
        fn ptds_choose_sources(window: *mut c_void, directory: *const c_char, english: bool, report:bool,
                               context: *mut c_void, callback: Callback);
    }
    extern "C" fn receive(ctx: *mut c_void, status: i32, count: usize, paths: *const *const c_char) {
        // AppKit invokes this once. Copy its borrowed file representations before returning.
        let sender = unsafe { Box::from_raw(ctx.cast::<Reply>()) };
        let selection = match status {
            0 => Ok(Vec::new()),
            -1 => Err(Error::new("HOST_BUSY")),
            -2 => Err(Error::new("FILE_BATCH_LIMIT")),
            1 if count == 0 => Ok(Vec::new()),
            1 if count <= 20 && !paths.is_null() => {
                unsafe { std::slice::from_raw_parts(paths, count) }.iter().map(|&path| {
                    if path.is_null() { return Err(unavailable()); }
                    unsafe { CStr::from_ptr(path) }.to_str().map(str::to_owned).map_err(|_| unavailable())
                }).collect()
            }
            _ => Err(Error::new("FILE_PICKER_UNAVAILABLE")),
        };
        let _ = sender.try_send(selection);
    }
    let (sender, mut answer) = tauri::async_runtime::channel(1);
    let owner = window.clone();
    #[cfg(feature="engineering")]
    let examples = crate::imports::root().map(|root|root.join("Example files")).filter(|p|p.is_dir());
    #[cfg(not(feature="engineering"))]
    let examples:Option<PathBuf>=None;
    let directory = CString::new(examples.as_deref().and_then(Path::to_str).unwrap_or("")).map_err(|_|unavailable())?;
    let english = matches!(ptds_app::ui_locale::current(),Some(ptds_app::ui_locale::Language::English));
    window.run_on_main_thread(move || {
        match owner.ns_window() {
            Ok(native) => unsafe {
                ptds_choose_sources(native, directory.as_ptr(), english, report, Box::into_raw(Box::new(sender)).cast(), receive);
            },
            Err(_) => { let _ = sender.try_send(Err(Error::new("FILE_PICKER_UNAVAILABLE"))); }
        }
    }).map_err(|_|Error::new("FILE_PICKER_UNAVAILABLE"))?;
    answer.recv().await.ok_or(Error::new("FILE_PICKER_UNAVAILABLE"))?
}
#[cfg(not(target_os="macos"))]
pub async fn pick(_: &tauri::WebviewWindow,_:bool) -> Result<Vec<String>> { Err(Error::new("FILE_PICKER_UNAVAILABLE")) }

pub fn reveal(loc:&FileLocation)->Result<()> {
    let selected=Selected::inspect(Path::new(&loc.path),false)?;
    if (selected.device,selected.inode,selected.length)!=(loc.device,loc.inode,loc.length){return Err(Error::new("ORIGINAL_REPLACED"));}
    let (d,_)=ptds_app::canonical::reader_hash(&mut selected.open()?,MAX_BYTES,&||false)?;
    if d!=loc.digest{return Err(Error::new("ORIGINAL_REPLACED"));}
    #[cfg(target_os="macos")]
    if std::process::Command::new("/usr/bin/open").arg("-R").arg(&selected.path).status().is_ok_and(|s|s.success()){return Ok(());}
    Err(unavailable())
}
