//! The first start on a computer registers the container. This file holds only one test, because
//! forgetting the container would disturb the others.
#![cfg(windows)]

mod common;

use std::io::Write;
use std::process::{Child, Command, Stdio};

use common::*;
use windows_sys::Win32::Security::Isolation::DeleteAppContainerProfile;

#[test]
fn several_apps_can_start_their_first_worker_at_once() {
    let name = "io.github.jorj-pineda.medred-simplified.worker";
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let pdf = fixture("lab-report.pdf");
    for round in 0..10 {
        // SAFETY: the name ends in a zero.
        assert_eq!(unsafe { DeleteAppContainerProfile(name.as_ptr()) }, 0);
        let mut apps: Vec<Child> = (0..6)
            .map(|_| {
                Command::new(env!("CARGO_BIN_EXE_parent"))
                    .arg(env!("CARGO_BIN_EXE_medred-worker"))
                    .arg(library())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        for app in &mut apps {
            app.stdin.take().unwrap().write_all(&pdf).unwrap();
        }
        for app in apps {
            let status = app.wait_with_output().unwrap().status;
            assert!(status.success(), "round {round}");
        }
    }
}
