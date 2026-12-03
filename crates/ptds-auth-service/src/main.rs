use ptds_auth_service::{attempt::Service, config::Config};
fn main() {
    if run().is_err() {
        eprintln!("AUTH_SERVICE_FAILED");
        std::process::exit(2)
    }
}
use std::io::Read;
fn bounded(path: &str, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut v = Vec::new();
    #[cfg(unix)]
    let file = if cfg!(feature = "synthetic") {
        std::fs::File::open(path)?
    } else {
        ptds_auth_service::config::protected_input(std::path::Path::new(path))
            .map_err(|e| std::io::Error::other(e.code))?
    };
    #[cfg(not(unix))]
    let file = std::fs::File::open(path)?;
    file.take(limit + 1).read_to_end(&mut v)?;
    if v.len() as u64 > limit {
        return Err(std::io::Error::other("input limit"));
    }
    Ok(v)
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 3 {
        return Err("config, journal root and existing key file paths required".into());
    }
    // No secret value is passed through argv or logs. Production config is
    // administrator provisioned; the service never invents a missing journal key.
    #[cfg(not(unix))]
    if !cfg!(feature = "synthetic") {
        return Err("production secure input not validated on this platform".into());
    }
    let raw = zeroize::Zeroizing::new(bounded(&args[0], 16384)?);
    if raw.len() > 16384 {
        return Err("config limit".into());
    }
    let config: Config = serde_json::from_slice(&raw)?;
    config.validate().map_err(|_| "config rejected")?;
    let listen = config.listen.clone();
    let key = zeroize::Zeroizing::new(bounded(&args[2], 32)?);
    if key.len() != 32 {
        return Err("key length".into());
    }
    let service = Service::open(config, std::path::Path::new(&args[1]), &key)
        .map_err(|_| "journal rejected")?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async{
  let listener=tokio::net::TcpListener::bind(&listen).await?;println!("AUTH_SERVICE_READY {}",listener.local_addr()?);
  let (stop,wait)=tokio::sync::oneshot::channel();
  let shared=std::sync::Arc::new(tokio::sync::Mutex::new(service));
  let maintenance=shared.clone();let (maintenance_stop,mut maintenance_wait)=tokio::sync::oneshot::channel::<()>();
  let sweeper=tokio::spawn(async move {let mut tick=tokio::time::interval(std::time::Duration::from_secs(1));loop{tokio::select!{_=&mut maintenance_wait=>break,_=tick.tick()=>{let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|std::io::Error::other("clock"))?.as_secs();maintenance.lock().await.maintain(now).map_err(|_|std::io::Error::other("maintenance storage"))?;}}}Ok::<(),std::io::Error>(())});
  // Foreground owner closes its input to request shutdown; no daemon/background mode.
  let input=std::thread::spawn(move||{use std::io::Read;let mut b=[0u8;1];let _=std::io::stdin().read(&mut b);let _=stop.send(());});
  let host=ptds_auth_service::HttpService::new(shared);
  axum::serve(listener,host.router().into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(async{let _=wait.await;}).await?;
  host.finish_requests().await;
  let _=maintenance_stop.send(());sweeper.await.map_err(|_|std::io::Error::other("maintenance owner"))??;
  input.join().map_err(|_|std::io::Error::other("input owner"))?;println!("AUTH_SERVICE_CLOSED");Ok::<(),std::io::Error>(())
 })?;
    Ok(())
}
