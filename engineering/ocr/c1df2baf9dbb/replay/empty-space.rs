// Isolated engineering fixture. Only the anonymous test pipe carries synthetic slot bytes.
use ptds_app::{Error, Result, connect_contract::{self,RuntimeAdmission}, ports::{Clock,Ids,Review,ReviewKind}};
use ptds_cli::{connect_service::{ConnectService,NativeClock,NativeIds},oura_credentials::{namespace,Secret,Vault}};
use ptds_sqlite::HostStorageScope;
use std::{collections::BTreeMap,fs,io, path::Path};

#[derive(Default)]
struct Fixture(BTreeMap<String,Vec<u8>>);
impl Vault for Fixture {
    fn load(&self,k:&str)->Result<Secret> {Secret::new(self.0.get(k).ok_or(Error::new("CREDENTIAL_MISSING"))?.clone())}
    fn save(&mut self,k:&str,v:&Secret)->Result<()> {self.0.insert(k.to_owned(),v.0.to_vec());Ok(())}
    fn erase(&mut self,k:&str)->Result<()> {self.0.remove(k);Ok(())}
}
struct CreateOnly(bool);
impl Review for CreateOnly {
    fn confirm(&mut self,operation:&str,id:&str,summary:&str)->Result<ReviewKind>{
        if self.0 || operation!="CREATE_SPACE" || id.len()!=32 || summary.is_empty(){return Err(Error::new("CONFIRMATION_DECLINED"))}
        self.0=true;
        Ok(ReviewKind::Engineering)
    }
}
fn main()->std::result::Result<(),Box<dyn std::error::Error>>{
    let seed=std::env::args().nth(1).as_deref()==Some("seed");
    let root=Path::new("/trial");
    let mut slots=if seed {Fixture::default()} else {Fixture(serde_json::from_reader(io::stdin().lock())?)};
    let scope=HostStorageScope::connect_synthetic(root)?;
    let clock=NativeClock::default();let ids=NativeIds;
    let install_slot=namespace("/trial","INSTALLATION","ID");
    if seed {
        for name in ["spaces","fixtures","exports","backups"] {fs::create_dir(root.join(name))?;}
        slots.save(&install_slot,&Secret::new(ids.next()?.into_bytes())?)?;
    }
    let installation=String::from_utf8(slots.load(&install_slot)?.0.to_vec())?;
    let key=connect_contract::unhex("363be23ecaed2cada6b2b6ea66656ed83af34fe6095e5a15815c44ffaa7494d0")?;
    let profile=include_bytes!("/input/resources/connect/release-profile-v1.json");
    let admission=RuntimeAdmission::engineering(profile,&key,&installation,connect_contract::unix(&clock)?)?;
    let target=scope.target("spaces","local-assets")?;
    let mut service=if seed {
        let mut review=CreateOnly(false);
        let service=ConnectService::create_desktop(scope,&target,admission,&mut slots,&mut review,&ids,&clock)?;
        assert!(review.0);
        service
    }else{
        ConnectService::open_desktop(scope,&target,admission,&mut slots,&ids,&clock)?
    };
    let count=service.flow.store.page(&service.flow.session,0,&clock.utc())?.len();
    service.close()?;
    if seed {
        assert_eq!(count,0);
        serde_json::to_writer(io::stdout().lock(),&slots.0)?;
    }else{println!("{}",serde_json::json!({"observation_count":count,"store_closed":true}));}
    Ok(())
}
