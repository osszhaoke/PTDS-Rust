//! A bounded calculation queue. SQLite capture and publication stay with the Store owner.
use ptds_app::{Error, Result, compute::{Run, Snapshot}, ports::{Clock, Ids}};
use ptds_cli::connect_service::ConnectService;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::thread::{self, JoinHandle};

struct Computation {
    id: String,
    cancel: Arc<AtomicBool>,
    worker: JoinHandle<(Snapshot, Result<Run>)>,
}

#[derive(Default)]
pub(super) struct AnalysisQueue {
    running: Option<Computation>,
    requested: bool,
    published_revision: Option<String>,
}

impl AnalysisQueue {
    pub(super) fn schedule(&mut self) { self.requested = true; }

    pub(super) fn pending(&self) -> bool { self.requested || self.running.is_some() }

    pub(super) fn poll(&mut self, s: &mut ConnectService, ids: &dyn Ids, clock: &dyn Clock) -> Result<()> {
        if self.running.as_ref().is_some_and(|job| job.worker.is_finished()) {
            let job = self.running.take().expect("completed running calculation");
            let computation = job.worker.join().map_err(|_| Error::new("WORKER_EXIT"));
            match computation {
                Ok((snapshot, Ok(run))) => {
                    let published = s.flow.store.publish(&s.flow.session, &snapshot, run, &|| false);
                    match published {
                        Ok(result) if result.status == "PUBLISHED" => self.published_revision = Some(result.data_revision),
                        Ok(result) if result.status == "STALE" => self.schedule(),
                        Ok(_) => (),
                        Err(error) => {
                            s.flow.store.finish_job(&job.id, "FAILED")?;
                            return Err(error);
                        }
                    }
                }
                Ok((_, Err(error))) | Err(error) => {
                    s.flow.store.finish_job(&job.id, "FAILED")?;
                    return Err(error);
                }
            }
        }
        if !self.requested || self.running.is_some() { return Ok(()); }
        self.requested = false;
        let version = s.flow.store.revision_for_confirmation()?;
        if self.published_revision.as_ref() == Some(&version) { return Ok(()); }
        let snapshot = s.flow.store.capture(&s.flow.session, None, ids, clock)?;
        let id = snapshot.job_id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let worker = thread::Builder::new().name("ptds-analysis".into()).spawn(move || {
            let run = ptds_app::compute::calculate(&snapshot, &|| flag.load(Ordering::Acquire));
            (snapshot, run)
        });
        match worker {
            Ok(worker) => { self.running = Some(Computation { id, cancel, worker }); Ok(()) }
            Err(_) => {
                s.flow.store.finish_job(&id, "FAILED")?;
                Err(Error::new("WORKER_EXIT"))
            }
        }
    }

    pub(super) fn close(&mut self, s: &mut ConnectService) -> Result<()> {
        self.requested = false;
        if let Some(job) = self.running.take() {
            job.cancel.store(true, Ordering::Release);
            let _ = job.worker.join();
            s.flow.store.finish_job(&job.id, "CANCELLED")?;
        }
        Ok(())
    }
}

impl Drop for AnalysisQueue {
    fn drop(&mut self) {
        if let Some(job) = self.running.take() {
            job.cancel.store(true, Ordering::Release);
            let _ = job.worker.join();
        }
    }
}
