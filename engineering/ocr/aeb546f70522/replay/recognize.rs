#[path="/input/crates/ptds-desktop/src/report_ocr.rs"] mod report_ocr;
use std::{io::Read, sync::atomic::AtomicBool};
fn main(){
    let mut input=Vec::new();std::io::stdin().take(report_ocr::MAX_PACKET as u64+17).read_to_end(&mut input).unwrap();
    let stop=AtomicBool::new(std::env::args().any(|a|a=="--cancelled"));
    let result=report_ocr::unpack_request(&input).and_then(|(_, pixels)|report_ocr::recognize(pixels,&stop));
    match result{
        Ok(reading)=>println!("{}",serde_json::to_string(&reading).unwrap()),
        Err(code)=>{println!("{}",code); std::process::exit(2);}
    }
}
