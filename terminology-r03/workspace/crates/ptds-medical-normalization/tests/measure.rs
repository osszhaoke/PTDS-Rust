mod common;
use ptds_medical_normalization::preview;
use std::time::Instant;

// Each measured trial uses a fresh process and the same frozen request in both binaries.
#[test]
fn measured_batch() {
    let Ok(size) = std::env::var("PTDS_M1_BATCH_ROWS") else {
        return;
    };
    let size: usize = size.parse().unwrap();
    let req = common::batch(size);
    let resources = common::resources();
    let start = Instant::now();
    let result = preview(&req, &resources);
    let micros = start.elapsed().as_micros();
    let outcome = match result {
        Ok(value) => {
            value.validate(&req, &resources).unwrap();
            assert!(
                value
                    .rows
                    .iter()
                    .all(|row| row.status == ptds_medical_contract::Status::Eligible)
            );
            "ELIGIBLE"
        }
        Err(error) => error.code,
    };
    let mode = std::env::var("PTDS_M1_MEASUREMENT").unwrap();
    assert_eq!(
        outcome,
        if mode == "seed" {
            "NORMALIZER_NOT_IMPLEMENTED"
        } else {
            "ELIGIBLE"
        }
    );
    println!("PTDS_INNER {micros} {outcome}");
}

#[cfg(target_os = "macos")]
#[test]
fn five_isolated_trials_per_size() {
    use std::process::Command;
    let Ok(mode) = std::env::var("PTDS_M1_MEASUREMENT") else {
        return;
    };
    let exe = std::env::current_exe().unwrap();
    for rows in [100, 256] {
        for trial in 1..=5 {
            let started = Instant::now();
            let child = Command::new("/usr/bin/time")
                .arg("-l")
                .arg(&exe)
                .args(["--exact", "measured_batch", "--nocapture"])
                .env("PTDS_M1_BATCH_ROWS", rows.to_string())
                .output()
                .unwrap();
            let process_us = started.elapsed().as_micros();
            let stdout = String::from_utf8(child.stdout).unwrap();
            let stderr = String::from_utf8(child.stderr).unwrap();
            assert!(child.status.success(), "{stdout} {stderr}");
            let rss: u64 = stderr
                .lines()
                .find(|l| l.contains("maximum resident set size"))
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let marker = stdout
                .lines()
                .find_map(|l| l.strip_prefix("PTDS_INNER "))
                .unwrap();
            let (elapsed, outcome) = marker.split_once(' ').unwrap();
            println!("PTDS_MEASURE {mode} {rows} {trial} {elapsed} {rss} {process_us} {outcome}");
        }
    }
}
