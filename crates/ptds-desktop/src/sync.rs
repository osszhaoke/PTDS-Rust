//! A Mac Store has one owner across desktop attachments. The network worker
//! returns a complete window; only the owner can publish it.
pub(crate) mod renewal;
use crate::commands::Controller;
use crate::review::Response;
use ptds_app::{Error,Result,provider_api::{CompleteWindow,FetchService,STANDING_INTERVAL_SECONDS}};
use ptds_cli::{connect_service::{ConnectService,NativeClock,NativeIds},oura_credentials::Vault};
use serde_json::{Value,json};
use std::fs::{File,OpenOptions};
use std::io::{self,Read,Write};
use std::os::{fd::AsRawFd,unix::{fs::{MetadataExt,FileTypeExt,PermissionsExt,OpenOptionsExt},net::{UnixListener,UnixStream}}};
use std::path::Path;
use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
use std::thread::{self,JoinHandle};
use std::time::{Duration,Instant};

pub fn enabled()->bool {!cfg!(feature="offline-sleep-rehearsal") && !cfg!(feature="owner-acceptance") && option_env!("PTDS_STANDING_SYNC")==Some("1")}
pub fn use_remote()->bool {
    if cfg!(feature="offline-sleep-rehearsal") { return false; }
    #[cfg(feature="engineering")] { true }
    #[cfg(not(feature="engineering"))] { crate::platform::production_root().is_ok_and(|r|r.join("release.json").exists()) }
}
pub struct Poller {
    companion:bool,
    active:bool,
    refreshed:bool,
    pub control_generation:u64,
    limited:u32,
    next:Instant,
    flight:Option<(Arc<AtomicBool>,JoinHandle<Result<Vec<CompleteWindow>>>)>,
    attempted: Option<(ptds_app::provider_api::FetchPlan,&'static str)>,
    pending:std::collections::VecDeque<ptds_app::provider_api::FetchPlan>,
}
impl Poller {
    pub fn new()->Self {Self{companion:false,active:false,control_generation:0,refreshed:false,limited:0,next:Instant::now(),flight:None,attempted:None,pending:Default::default()}}
    pub fn companion()->Self{{let mut p=Self::new();p.companion=true;p}}
    pub fn fetching(&self) -> bool { self.active && self.flight.as_ref().is_some_and(|(cancel,_)| !cancel.load(Ordering::SeqCst)) }
    pub fn set(&mut self,on:bool) {
        if cfg!(feature="offline-sleep-rehearsal") { return; }
        if self.active!=on {
            self.control_generation=self.control_generation.saturating_add(1);
            if let Some((cancel,_))=&self.flight {cancel.store(true,Ordering::SeqCst);}
            self.pending.clear();
            // Keep the exact in-flight request until its worker exits.
            self.active=on;
            self.refreshed=false;
            self.limited=0;
            if on {self.next=Instant::now();}
        }
    }
    pub fn defer_fresh_cycle(&mut self) { self.next=Instant::now()+Duration::from_secs(STANDING_INTERVAL_SECONDS); }
    pub fn request_now(&mut self) -> Result<()> {
        if !self.active {return Err(Error::new("ACTION_NOT_AVAILABLE"));}
        if self.limited>0 {return Err(Error::new("PROVIDER_RATE_LIMITED"));}
        if !self.fetching() {self.next=Instant::now();}
        Ok(())
    }
    pub fn renewed(&mut self) {if self.active {self.next=Instant::now();}}
    pub fn tick(&mut self, s:&mut ConnectService, vault:&dyn Vault,ids:&NativeIds, clock:&NativeClock)->Result<Option<&'static str>> {
        if cfg!(feature="offline-sleep-rehearsal") { return Err(Error::new("OFFLINE_ENTRY_DENIED")); }
        if self.flight.as_ref().is_some_and(|(_,worker)|worker.is_finished()) {
            let (cancel,worker)=self.flight.take().unwrap();
            let stopped=cancel.load(Ordering::SeqCst)||!self.active;
            let attempt=self.attempted.take();
            let whoop_window=attempt.as_ref().filter(|(_,brand)|*brand=="WHOOP").map(|(plan,_)|plan);
            let windows=match worker.join().map_err(|_|Error::new("WORKER_EXIT")).and_then(|r|r) {
                _ if stopped => {
                    if let Some((plan,brand))=&attempt{
                        s.flow.store.standing_day_status(&s.flow.session,plan,brand,Some(&Error::new("CANCELLED")),clock)?;
                    }
                    return Ok(None);
                },
                Ok(windows)=>{self.refreshed=false;self.limited=0;windows},
                Err(e)=>{
                    if let Some((plan,brand))=&attempt{
                        s.flow.store.standing_day_status(&s.flow.session,plan,brand,Some(&e),clock)?;
                    }
                    if e.code=="WHOOP_WAITING_FOR_DATA" && let Some(plan)=whoop_window
                        && s.flow.store.standing_window_checked(&s.flow.session,plan,clock)? { self.next=Instant::now(); }
                    self.pending.clear();if !self.companion{s.flow.store.forget_health7();}
                    if self.companion || s.standing_provider()=="WHOOP" {
                        if e.code=="WHOOP_RESOURCE_TOKEN_EXPIRED" {
                            if !self.refreshed {self.refreshed=true;return Err(e);}
                            return Err(Error::new("REAUTH_REQUIRED"));
                        }
                        if e.code=="PROVIDER_RATE_LIMITED" {
                            self.limited=(self.limited+1).min(4);
                            self.next=Instant::now()+Duration::from_secs(STANDING_INTERVAL_SECONDS*(1<<self.limited));
                        }else if matches!(e.code,"WHOOP_WAITING_FOR_DATA"|"WHOOP_WAITING_FOR_SCORED_SLEEP"|"WHOOP_SLEEP_UNSCORABLE") {self.refreshed=false;self.limited=0;}
                    }
                    return Err(e);
                }
            };
            let mut changed=false;
            for window in windows {
                let result=s.flow.store.standing_publish(&s.flow.session,&window,ids,clock,&||cancel.load(Ordering::SeqCst))?;
                changed |= result["state"]=="COMMITTED";
                if s.flow.store.standing_window_checked(&s.flow.session,window.plan(),clock)? { self.next=Instant::now(); }
            }
            if !self.companion{s.flow.store.forget_health7();}
            return Ok(Some(if changed {"COMMITTED"} else {"UNCHANGED"}));
        }
        if self.active && self.flight.is_none() && (!self.pending.is_empty() || Instant::now()>=self.next) {
            if !self.companion && s.standing_needs_supplement() {
                if self.pending.is_empty(){
                    self.next=Instant::now()+Duration::from_secs(STANDING_INTERVAL_SECONDS);
                    self.pending=s.flow.store.standing_plans(&s.flow.session,ids,clock)?.into();
                }
                let plan=self.pending.pop_front().ok_or_else(||Error::new("STANDING_BINDING"))?;
                s.flow.store.standing_day_started(&s.flow.session,&plan,"OURA",clock)?;
                let (admission,bearer,access)=match s.standing_health_source(&plan,vault,clock){
                    Ok(source)=>source, Err(e)=>{
                        s.flow.store.standing_day_status(&s.flow.session,&plan,"OURA",Some(&e),clock)?;
                        self.pending.clear();return Err(e);
                    }
                };
                let cancel=Arc::new(AtomicBool::new(false));
                let flag=cancel.clone();
                self.attempted=Some((plan.clone(),"OURA"));
                let clock=*clock;
                self.flight=Some((cancel,thread::spawn(move || {
                    let mut pages=ptds_cli::connect_auth_transport::Health7Pages::new(admission,bearer,access,&clock)?;
                    let window=FetchService::default().fetch_standing_health7(plan,&mut pages,&||flag.load(Ordering::SeqCst))?;
                    Ok(vec![window])
                })));
                return Ok(None);
            }
            self.next=Instant::now()+Duration::from_secs(STANDING_INTERVAL_SECONDS);
            if self.companion || s.standing_provider()=="WHOOP" {
                let (plan,mut source)=s.standing_whoop_fetch(vault,ids,clock)?;
                s.flow.store.standing_day_started(&s.flow.session,&plan,"WHOOP",clock)?;
                self.attempted=Some((plan.clone(),"WHOOP"));
                let cancel=Arc::new(AtomicBool::new(false));
                let flag=cancel.clone();
                self.flight=Some((cancel,thread::spawn(move || {
                    FetchService::default().fetch(plan,&mut source,&||flag.load(Ordering::SeqCst)).map(|w|vec![w])
                })));
                return Ok(None);
            }
            let (plan,mut source)=if let Some(plan)=self.pending.pop_front(){
                let source=s.standing_oura_pages(&plan,vault,clock)?;
                (plan,source)
            }else{
                let (plans,source)=s.standing_fetch(vault,ids,clock)?;
                self.pending=plans.into();
                let first=self.pending.pop_front().ok_or_else(||Error::new("STANDING_BINDING"))?;
                (first,source)
            };
            s.flow.store.standing_day_started(&s.flow.session,&plan,"OURA",clock)?;
            self.attempted=Some((plan.clone(),"OURA"));
            let cancel=Arc::new(AtomicBool::new(false));
            let flag=cancel.clone();
            self.flight=Some((cancel,thread::spawn(move || {
                FetchService::default().fetch(plan,&mut source,&||flag.load(Ordering::SeqCst)).map(|window|vec![window])
            })));
        }
        Ok(None)
    }
}
impl Drop for Poller {
    fn drop(&mut self){
        if let Some((cancel,worker))=self.flight.take(){cancel.store(true,Ordering::SeqCst);let _=worker.join();}
    }
}

const SOCKET:&str="standing.sock";
const MAX_FRAME:usize=4*1024*1024;
unsafe extern "C" {
    fn getsockopt(fd:i32,level:i32,name:i32,value:*mut i32,len:*mut u32)->i32;
    fn proc_pidpath(pid:i32,buffer:*mut u8,max:u32)->i32;
    fn geteuid()->u32;
}
fn root()->io::Result<()>{
    #[cfg(feature="engineering")]
    let root=crate::imports::root().or_else(||option_env!("PTDS_HEALTH7_NATIVE_REVIEW_ROOT").map(Path::new))
        .ok_or(io::ErrorKind::PermissionDenied)?.to_path_buf();
    #[cfg(not(feature="engineering"))]
    let root={
        let user=crate::platform::production_root().map_err(|_|io::ErrorKind::PermissionDenied)?;
        let scope=ptds_sqlite::HostStorageScope::connect_production(&user).map_err(|_|io::ErrorKind::PermissionDenied)?;
        let ipc=scope.root().join("standing-ipc");
        use std::os::unix::fs::DirBuilderExt;
        match std::fs::DirBuilder::new().mode(0o700).create(&ipc){
            Ok(())=>(),Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>(),Err(e)=>return Err(e),
        }
        ipc
    };
    if !enabled() || !root.is_absolute() || root.canonicalize()?.as_path()!=root
        {return Err(io::ErrorKind::PermissionDenied.into());}
    let m=root.symlink_metadata()?;
    if !m.is_dir() || m.uid()!=unsafe{geteuid()} || m.mode()&0o077!=0 {return Err(io::ErrorKind::PermissionDenied.into());}
    std::env::set_current_dir(root)
}
fn same_binary(s:&UnixStream)->io::Result<i32>{
    let mut pid=0;let mut len=4;
    let mut path=[0u8;4096];
    if unsafe{getsockopt(s.as_raw_fd(),0,2,&mut pid,&mut len)}!=0 || pid<=0 {return Err(io::ErrorKind::PermissionDenied.into());}
    let n=unsafe{proc_pidpath(pid,path.as_mut_ptr(),path.len() as u32)};
    if n<=0{return Err(io::ErrorKind::PermissionDenied.into());}
    let end=path.iter().position(|b|*b==0).ok_or(io::ErrorKind::InvalidData)?;
    let label=std::str::from_utf8(&path[..end]).map_err(|_|io::ErrorKind::InvalidData)?;
    if Path::new(label).canonicalize()?!=std::env::current_exe()?.canonicalize()? {return Err(io::ErrorKind::PermissionDenied.into());}
    Ok(pid)
}
fn write_frame(stream:&mut UnixStream,value:&Value)->io::Result<()>{
    let data=serde_json::to_vec(value)?;
    if data.len()>MAX_FRAME{return Err(io::ErrorKind::InvalidData.into());}
    stream.write_all(&(data.len() as u32).to_be_bytes())?;stream.write_all(&data)
}
fn read_frame(stream:&mut UnixStream)->io::Result<Value>{
    let mut len=[0u8;4];stream.read_exact(&mut len)?;
    let len=u32::from_be_bytes(len) as usize;
    if len==0 || len>MAX_FRAME{return Err(io::ErrorKind::InvalidData.into());}
    let mut data=vec![0;len];stream.read_exact(&mut data)?;Ok(serde_json::from_slice(&data)?)
}
pub struct Remote {
    stream: Mutex<Option<UnixStream>>,
    socket: std::path::PathBuf,
    directory: (u64, u64),
    owner_pid: i32,
}
fn attached_stream(socket: &Path, directory: (u64,u64)) -> io::Result<(UnixStream, i32)> {
    let parent = socket.parent().ok_or(io::ErrorKind::PermissionDenied)?;
    let metadata = parent.symlink_metadata()?;
    if !metadata.is_dir() || parent.canonicalize()? != parent || metadata.uid() != unsafe { geteuid() }
        || metadata.mode() & 0o077 != 0 || (metadata.dev(),metadata.ino()) != directory {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Darwin limits sockaddr_un even for a deep, otherwise valid private root.
    let address = if std::env::current_dir()? == parent {
        Path::new(socket.file_name().ok_or(io::ErrorKind::InvalidInput)?)
    } else {
        socket
    };
    let stream = UnixStream::connect(address)?;
    let pid = same_binary(&stream)?;
    stream.set_read_timeout(Some(Duration::from_secs(12)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    Ok((stream,pid))
}

fn exchange_frame(stream: &mut UnixStream, request: &Value) -> io::Result<std::result::Result<Value,String>> {
    write_frame(stream, request)?;
    let reply = read_frame(stream)?;
    let fields = reply.as_object().filter(|f| f.len() == 1).ok_or(io::ErrorKind::InvalidData)?;
    if let Some(value) = fields.get("ok") { return Ok(Ok(value.clone())); }
    if let Some(error) = fields.get("error").and_then(Value::as_str) { return Ok(Err(error.to_owned())); }
    Err(io::ErrorKind::InvalidData.into())
}
impl Remote {
    pub fn open()->io::Result<Self>{
        if cfg!(feature="offline-sleep-rehearsal") { return Err(io::ErrorKind::PermissionDenied.into()); }
        let may_start=if cfg!(feature="engineering"){
            option_env!("PTDS_CATALOG_SAMPLE")==Some("1") && option_env!("PTDS_REGULAR_SYNTHETIC_ROOT").is_some()
        }else{true};
        match Self::connect() {
            Ok(remote)=>return Ok(remote),
            Err(e) if may_start && matches!(e.kind(),io::ErrorKind::NotFound|io::ErrorKind::ConnectionRefused)=>{
                // Check the bound directory again before launching a Store owner. A missing
                // directory and a missing socket must never grant the same permission.
                root()?;
            }
            Err(e)=>return Err(e),
        }
        use std::os::unix::process::CommandExt;
        use std::process::{Command,Stdio};
        let mut child=Command::new(std::env::current_exe()?).arg("--standing-owner").process_group(0)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        thread::spawn(move ||{let _=child.wait();});
        let deadline=Instant::now()+Duration::from_secs(10);
        loop {
            match Self::connect(){
                Ok(remote)=>return Ok(remote),
                Err(e) if Instant::now()<deadline && matches!(e.kind(),io::ErrorKind::NotFound|io::ErrorKind::ConnectionRefused)=>thread::sleep(Duration::from_millis(80)),
                Err(e)=>return Err(e),
            }
        }
    }
    pub fn connect()->io::Result<Self>{
        if cfg!(feature="offline-sleep-rehearsal") { return Err(io::ErrorKind::PermissionDenied.into()); }
        root()?;
        let path = std::env::current_dir()?;
        let m = path.symlink_metadata()?;
        let directory = (m.dev(),m.ino());
        let socket = path.join(SOCKET);
        let (stream, owner_pid) = attached_stream(&socket, directory)?;
        Ok(Self { stream: Mutex::new(Some(stream)), socket, directory, owner_pid })
    }
    pub fn call(&self, request: Value) -> std::result::Result<Value, String> {
        let mut slot = self.stream.lock().map_err(|_| "HOST_UNAVAILABLE")?;
        if slot.is_none() {
            // Only a read can reattach; never launch an owner or replay the failed action here.
            if request["method"] != "snapshot" { return Err("HOST_DELIVERY_UNKNOWN".into()); }
            let (stream, pid) = attached_stream(&self.socket, self.directory).map_err(|_| "HOST_UNAVAILABLE")?;
            if pid != self.owner_pid { return Err("HOST_UNAVAILABLE".into()); }
            *slot = Some(stream);
        }
        match exchange_frame(slot.as_mut().ok_or("HOST_UNAVAILABLE")?, &request) {
            Ok(reply) => reply,
            Err(_) => {
                if let Some(stream) = slot.take() { let _ = stream.shutdown(std::net::Shutdown::Both); }
                Err("HOST_DELIVERY_UNKNOWN".into())
            }
        }
    }
}
fn dispatch(c:&Controller,q:&Value)->std::result::Result<Value,String>{
    match q["method"].as_str(){
        Some("snapshot")=>c.snapshot(),
        Some("native_report_selection")=>{
            let paths:Vec<String>=serde_json::from_value(q["paths"].clone()).map_err(|_|"INVALID_QUERY")?;
            c.register_report(&paths)
        }
        Some("action")=>c.action_query(q["action"].as_str().ok_or("INVALID_ACTION")?,q.get("query").filter(|v|!v.is_null()).cloned()).map(|_|Value::Null),
        Some("review")=>c.respond(serde_json::from_value::<Response>(q["response"].clone()).map_err(|_|"INVALID_DECISION")?).map(|_|Value::Null),
        #[cfg(feature="engineering")]
        Some("native_selection")=>{
            let paths:Vec<String>=serde_json::from_value(q["paths"].clone()).map_err(|_|"INVALID_QUERY")?;
            c.register_native_files(&paths)
        }
        Some("quit_all")=>if c.close(){Ok(json!(true))}else{Err("STORE_CLOSE_UNKNOWN".into())},
        Some("detach")=>Ok(json!(true)),
        _=>Err("ACTION_NOT_AVAILABLE".into()),
    }
}
pub fn serve()->io::Result<()> {
    if cfg!(feature="offline-sleep-rehearsal") { return Err(io::ErrorKind::PermissionDenied.into()); }
    root()?;
    let guard:File=OpenOptions::new().create(true).truncate(false).mode(0o600).read(true).write(true).open("standing.owner.lock")?;
    guard.try_lock().map_err(|_|io::ErrorKind::AddrInUse)?;
    if let Ok(m)=std::fs::symlink_metadata(SOCKET){
        if !m.file_type().is_socket(){return Err(io::ErrorKind::PermissionDenied.into());}
        std::fs::remove_file(SOCKET)?;
    }
    let listener=UnixListener::bind(SOCKET)?;
    std::fs::set_permissions(SOCKET,std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let controller=Controller::start();
    let mut idle_since=Instant::now();
    let mut was_attached=false;
    'server: loop{
        let mut stream=match listener.accept(){
            Ok((s,_))=>s,
            Err(e) if e.kind()==io::ErrorKind::WouldBlock=>{
                let active=controller.snapshot().is_ok_and(|v|v["state"]["standing"]["enabled"]==true || v["state"]["whoop_standing"]["enabled"]==true);
                if !active && idle_since.elapsed()>Duration::from_secs(if was_attached{2}else{45}){break;}
                thread::sleep(Duration::from_millis(80));continue;
            }
            Err(e)=>return Err(e)
        };
        if same_binary(&stream).is_err(){continue;}
        // On Darwin an accepted socket can inherit the listener's O_NONBLOCK.
        // The per-window framing needs blocking reads with a finite timeout.
        stream.set_nonblocking(false)?;
        stream.set_write_timeout(Some(Duration::from_secs(6)))?;
        eprintln!("STANDING_WINDOW ATTACHED");
        stream.set_read_timeout(Some(Duration::from_secs(45)))?;
        was_attached=true;
        while let Ok(q)=read_frame(&mut stream) {
            let reply=match dispatch(&controller,&q){Ok(v)=>json!({"ok":v}),Err(e)=>json!({"error":e})};
            let wrote=write_frame(&mut stream,&reply);
            if q["method"]=="quit_all" {break 'server;}
            if wrote.is_err() || q["method"]=="detach"{break;}
        }
        controller.detach_window();
        idle_since=Instant::now();
    }
    let ok=controller.close();
    drop(listener);std::fs::remove_file(SOCKET)?;
    if !ok{return Err(io::Error::other("STORE_CLOSE_UNKNOWN"));}
    eprintln!("STANDING_OWNER CLOSED_UNLOCKED");Ok(())
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    #[test]
    fn late_frame_cannot_answer_the_next_read_or_replay_the_first_action() {
        let dir = std::path::PathBuf::from(std::env::var_os("PTDS_CONNECT_TEST_ROOT").unwrap());
        assert_eq!(std::env::current_dir().unwrap(), dir);
        let m = dir.metadata().unwrap();
        let socket = dir.join("s");
        let listener = UnixListener::bind("s").unwrap();
        let (ready, done) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut old, _) = listener.accept().unwrap();
            let a = read_frame(&mut old).unwrap();
            assert_eq!(a["request"], "A");
            // A was accepted; the message carrying its first reply is deliberately delayed.
            done.recv_timeout(Duration::from_secs(3)).unwrap();
            let _ = write_frame(&mut old, &json!({"ok":"A"}));
            let (mut next,_) = listener.accept().unwrap();
            assert_eq!(read_frame(&mut next).unwrap()["method"], "snapshot");
            write_frame(&mut next,&json!({"ok":"B"})).unwrap();
            assert_eq!(read_frame(&mut next).unwrap()["request"], "A");
            write_frame(&mut next,&json!({"ok":"A"})).unwrap();
        });
        let (stream,pid)=attached_stream(&socket,(m.dev(),m.ino())).unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let client=Remote{stream:Mutex::new(Some(stream)),socket,directory:(m.dev(),m.ino()),owner_pid:pid};
        assert_eq!(client.call(json!({"method":"action","request":"A"})).unwrap_err(),"HOST_DELIVERY_UNKNOWN");
        assert_eq!(client.call(json!({"method":"action","request":"A"})).unwrap_err(),"HOST_DELIVERY_UNKNOWN");
        ready.send(()).unwrap();
        assert_eq!(client.call(json!({"method":"snapshot"})).unwrap(),"B");
        assert_eq!(client.call(json!({"method":"action","request":"A","action":"QUERY"})).unwrap(),"A");
        server.join().unwrap();
    }

    /// Use the actual confirmation, worker, SQLCipher commit and historical query.
    /// The test transport delays only the first reply on the original connection.
    #[cfg(feature="engineering")]
    #[test]
    fn committed_file_reply_lost_then_read_b_and_reopen_original_a() {
        use std::{path::PathBuf,sync::Arc};
        let root=PathBuf::from(std::env::var_os("PTDS_FRAME_FIXTURE").expect("registered frame fixture"));
        assert_eq!(crate::imports::root(),Some(root.as_path()));
        assert!(!root.join("spaces/local-assets").exists());
        let wait=|host:&Controller, desired:&dyn Fn(&Value)->bool|{
            let end=Instant::now()+Duration::from_secs(5);
            loop {
                let v=host.snapshot().unwrap();
                if desired(&v) {break v}
                assert!(v["error"].is_null(),"host result {}",v["error"]);
                assert!(Instant::now()<end,"host state {} review {}",v["state"]["state"],v["review"]["operation"]);
                thread::sleep(Duration::from_millis(8))
            }
        };
        let approve=|r:&Value|json!({"method":"review","response":{"challenge":r["challenge"],"operation":r["operation"],"request":r["request"],"decision":"approve"}});
        let host=Arc::new(Controller::start());
        wait(&host,&|v|v["state"]["allowed_actions"].as_array().is_some_and(|x|x.iter().any(|a|a=="CREATE")));
        host.action("CREATE").unwrap();
        let create=wait(&host,&|v|v["review"]["operation"]=="CREATE_SPACE");
        dispatch(&host,&approve(&create["review"])).unwrap();wait(&host,&|v|v["busy"]==false&&v["review"].is_null());
        let prepare=|name:&str,selection:&str|{
            let digest=ptds_app::canonical::sha256(&std::fs::read(root.join(name)).unwrap());
            host.action_query("FILE_SELECTION",Some(json!({"selection":selection}))).unwrap();
            host.action_query("FILE_PREVIEW",Some(json!({"selection":selection,"digest":digest}))).unwrap();
            let p=wait(&host,&|v|v["state"]["file_preview"]["selection"]==selection&&v["busy"]==false)["state"]["file_preview"].clone();
            let a=p["request"].as_str().unwrap().to_string();
            host.action_query("FILE_SAVE",Some(json!({"selection":selection,"preview":p["id"]}))).unwrap();
            let v=wait(&host,&|v|v["review"]["request"]==a);
            assert_ne!(v["state"]["file_result"]["request"],a);
            (a,approve(&v["review"]))
        };
        let (a,confirmation)=prepare("exam-16.csv",&"a".repeat(32));
        let parent=std::env::current_dir().unwrap();let meta=parent.metadata().unwrap();let sock=parent.join("f");
        let listener=UnixListener::bind("f").unwrap();
        let (release,gate)=std::sync::mpsc::channel();let (committed,marker)=std::sync::mpsc::channel();
        let (stop,quit)=std::sync::mpsc::channel();
        let worker=host.clone();let original=a.clone();
        let responder=thread::spawn(move||{
            let (mut old,_)=listener.accept().unwrap();
            let received=read_frame(&mut old).unwrap();assert_eq!(received["response"]["request"],original);
            dispatch(&worker,&received).unwrap();
            let saved=wait(&worker,&|s|s["state"]["file_result"]["request"]==original&&s["state"]["file_result"]["state"]=="COMMITTED");
            committed.send(saved["state"]["result"]["receipt"].clone()).unwrap();
            gate.recv_timeout(Duration::from_secs(10)).unwrap();
            let _=write_frame(&mut old,&json!({"ok":saved}));drop(old);
            let (mut live,_)=listener.accept().unwrap();
            loop {
                let q=read_frame(&mut live).unwrap();
                let last=q["method"]=="detach";let actual=dispatch(&worker,&q).unwrap();
                write_frame(&mut live,&json!({"ok":actual})).unwrap();if last {break}
            }
            quit.recv_timeout(Duration::from_secs(6)).unwrap();
        });
        let (stream,pid)=attached_stream(&sock,(meta.dev(),meta.ino())).unwrap();
        stream.set_read_timeout(Some(Duration::from_millis(650))).unwrap();
        let client=Remote{stream:Mutex::new(Some(stream)),socket:sock,directory:(meta.dev(),meta.ino()),owner_pid:pid};
        assert_eq!(client.call(confirmation.clone()).unwrap_err(),"HOST_DELIVERY_UNKNOWN");
        let receipt=marker.recv_timeout(Duration::from_secs(4)).unwrap();
        assert_eq!(receipt["request_id"],a);
        assert_eq!(client.call(confirmation).unwrap_err(),"HOST_DELIVERY_UNKNOWN");
        let (b,confirm_b)=prepare("exam-09.csv",&"b".repeat(32));assert_ne!(a,b);
        dispatch(&host,&confirm_b).unwrap();
        wait(&host,&|v|v["state"]["file_result"]["request"]==b&&v["busy"]==false);
        release.send(()).unwrap();
        assert_eq!(client.call(json!({"method":"snapshot"})).unwrap()["state"]["file_result"]["request"],b);
        for id in [&b,&a] {
            client.call(json!({"method":"action","action":"FILE_QUERY","query":{"request":id}})).unwrap();
            wait(&host,&|v|v["busy"]==false&&v["state"]["report_receipt"]["request"]==id.as_str());
            let queried=client.call(json!({"method":"snapshot"})).unwrap();
            assert_eq!(queried["state"]["report_receipt"],json!({"request":id,"state":"COMMITTED"}));
        }
        fn rows(host:&Controller,id:&str)->Value{
            host.action_query("HISTORY",Some(json!({"request":id}))).unwrap();
            let deadline=Instant::now()+Duration::from_secs(5);
            loop{
                let v=host.snapshot().unwrap();
                if v["busy"]==false{return v["state"]["data"]["rows"].clone()}
                assert!(Instant::now()<deadline);thread::sleep(Duration::from_millis(8));
            }
        }
        let rows_a=rows(&host,&a);let rows_b=rows(&host,&b);
        assert!(!rows_a.as_array().unwrap().is_empty());assert!(!rows_b.as_array().unwrap().is_empty());
        assert_ne!(rows_a[0]["observation_id"],rows_b[0]["observation_id"]);
        client.call(json!({"method":"detach"})).unwrap();drop(client);stop.send(()).unwrap();responder.join().unwrap();
        assert!(host.close());drop(host);
        let reopened=Controller::start();
        wait(&reopened,&|v|v["state"]["allowed_actions"].as_array().is_some_and(|x|x.iter().any(|a|a=="HISTORY")));
        reopened.action_query("FILE_QUERY",Some(json!({"request":a}))).unwrap();
        let v=wait(&reopened,&|v|v["busy"]==false&&v["state"]["report_receipt"]["request"]==a);
        assert_eq!(v["state"]["report_receipt"]["state"],"COMMITTED");
        assert_eq!(rows(&reopened,&a),rows_a);assert_eq!(rows(&reopened,&b),rows_b);
        if let Some(dir) = std::env::var_os("PTDS_TEST_ROOT") {
            let receipt = |id: &str, records: &Value| {
                let records: Vec<_> = records.as_array().unwrap().iter().map(|r|
                    json!({"observation":r["observation_id"], "revision":r["revision"]})
                ).collect();
                json!({"request": id, "state":"COMMITTED", "records":records})
            };
            let proof = json!({"a":receipt(&a,&rows_a), "b":receipt(&b,&rows_b),
                "reopened_a": v["state"]["report_receipt"], "first_reply":"HOST_DELIVERY_UNKNOWN"});
            std::fs::write(PathBuf::from(dir).join("review-delivery.json"),
                           serde_json::to_vec_pretty(&proof).unwrap()).unwrap();
        }
        assert!(reopened.close());
    }
}
