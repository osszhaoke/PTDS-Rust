//! One reader plus one replaceable selection. Only the Store owner installs a preview.
use ptds_app::{Error, Result, ingest::Candidate};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use std::thread::{self, JoinHandle};

pub enum Loaded {
    Preview(Candidate,Option<ptds_sqlite::catalog::FileLocation>),
    Columns(serde_json::Value),
    UnmappedImage { bytes: Vec<u8>, hint: serde_json::Value },
}
pub enum ChosenMapping{
    Csv(String,ptds_app::mapped_table::Mapping,ptds_app::mapped_table::DateEdits),
    Sheet(String,String),
    Workbook(String,ptds_app::workbook::Selection),
}
enum Input { Bound(String), Native(crate::commands::catalog_files::Selected,Option<ChosenMapping>) }
struct Selection {
    epoch: String,
    input: Input,
}

struct Reader {
    epoch: String,
    cancelled: Arc<AtomicBool>,
    thread: JoinHandle<Result<Loaded>>,
}

pub struct FileWork {
    selected: Arc<Mutex<String>>,
    running: Option<Reader>,
    next: Option<Selection>,
}

impl FileWork {
    pub fn new(selected: Arc<Mutex<String>>) -> Self {
        Self { selected, running: None, next: None }
    }

    pub fn pending(&self) -> bool { self.running.is_some() || self.next.is_some() }

    pub fn submit(&mut self, epoch: String, digest: String) {
        self.replace(epoch,Input::Bound(digest));
    }
    pub fn submit_chosen(&mut self,epoch:String,selected:crate::commands::catalog_files::Selected,mapping:Option<ChosenMapping>){self.replace(epoch,Input::Native(selected,mapping));}
    fn replace(&mut self,epoch:String,input:Input){
        if let Some(reader) = &self.running {
            reader.cancelled.store(true, Ordering::Release);
        }
        self.next = Some(Selection { epoch, input });
    }

    pub fn poll(&mut self) -> Option<(String, Result<Loaded>)> {
        if self.running.as_ref().is_some_and(|r| r.thread.is_finished()) {
            let reader = self.running.take()?;
            let result = reader.thread.join().unwrap_or_else(|_| Err(Error::new("WORKER_EXIT")));
            let current = self.selected.lock().is_ok_and(|s| *s == reader.epoch);
            if self.next.is_none() && current && !reader.cancelled.load(Ordering::Acquire) {
                return Some((reader.epoch, result));
            }
        }
        if self.running.is_none() && let Some(job) = self.next.take() {
            if !self.selected.lock().is_ok_and(|s| *s == job.epoch) { return None; }
            let cancelled = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&cancelled);
            let selected = Arc::clone(&self.selected);
            let epoch = job.epoch.clone();
            let reader = thread::Builder::new().name("ptds-file-reader".into()).spawn(move || {
                let cancelled=|| flag.load(Ordering::Acquire) || !selected.lock().is_ok_and(|s| *s == epoch);
                match job.input {
                    Input::Bound(hash)=>super::read_candidate(&hash,&cancelled).map(|c|Loaded::Preview(c,None)),
                    Input::Native(file,mapping)=>file.load(mapping,&cancelled)
                }
            });
            match reader {
                Ok(thread) => self.running = Some(Reader { epoch: job.epoch, cancelled, thread }),
                Err(_) => return Some((job.epoch, Err(Error::new("WORKER_EXIT")))),
            }
        }
        None
    }
}

impl Drop for FileWork {
    fn drop(&mut self) {
        if let Some(reader) = self.running.take() {
            reader.cancelled.store(true, Ordering::Release);
            let _ = reader.thread.join();
        }
    }
}
