//! Starts the worker in an AppContainer. This needs no administrator rights.
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows_sys::Win32::Security::Isolation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

pub fn open_url(url: &str) -> Result<String, String> {
    let result = unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), null(), null(), 1) } as usize;
    if result > 32 { Ok(String::new()) } else { Err(format!("ShellExecuteW {result}")) }
}

pub fn run(exe: &Path, args: &[&str], internet: bool) -> String {
    // Windows app sandboxes can read a program only if its folder allows them to.
    let folder = std::env::temp_dir().join("network-blocking-worker");
    std::fs::create_dir_all(&folder).unwrap();
    let granted = std::process::Command::new("icacls").arg(&folder).args(["/grant", "*S-1-15-2-1:(OI)(CI)RX"]).output().unwrap();
    assert!(granted.status.success(), "icacls failed");
    let worker = folder.join("worker.exe");
    std::fs::copy(exe, &worker).unwrap();

    let (child_in, mut to_child) = std::io::pipe().unwrap();
    let (mut from_child, child_out) = std::io::pipe().unwrap();
    let name = wide("medred.network-blocking-test");
    let mut output = String::new();
    unsafe {
        let mut sid = null_mut();
        DeleteAppContainerProfile(name.as_ptr());
        let hr = CreateAppContainerProfile(name.as_ptr(), name.as_ptr(), name.as_ptr(), null(), 0, &mut sid);
        assert!(hr >= 0, "CreateAppContainerProfile {hr:#x}");
        // 4 is SE_GROUP_ENABLED.
        let mut capability = SID_AND_ATTRIBUTES { Sid: null_mut(), Attributes: 4 };
        assert!(ConvertStringSidToSidW(wide("S-1-15-3-1").as_ptr(), &mut capability.Sid) != 0); // internetClient
        let mut security = SECURITY_CAPABILITIES { AppContainerSid: sid, Capabilities: &mut capability, CapabilityCount: internet as u32, Reserved: 0 };

        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = storage.as_mut_ptr().cast();
        assert!(InitializeProcThreadAttributeList(list, 1, 0, &mut size) != 0);
        assert!(UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize, (&raw mut security).cast(), size_of::<SECURITY_CAPABILITIES>(), null_mut(), null_mut()) != 0);

        for handle in [child_in.as_raw_handle(), child_out.as_raw_handle()] {
            assert!(SetHandleInformation(handle as HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) != 0);
        }
        let mut start: STARTUPINFOEXW = std::mem::zeroed();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        start.StartupInfo.hStdInput = child_in.as_raw_handle() as HANDLE;
        start.StartupInfo.hStdOutput = child_out.as_raw_handle() as HANDLE;
        start.StartupInfo.hStdError = child_out.as_raw_handle() as HANDLE;
        start.lpAttributeList = list;
        let quoted: Vec<String> = std::iter::once(worker.to_str().unwrap()).chain(args.iter().copied()).map(|a| format!("\"{a}\"")).collect();
        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessW(null(), wide(&quoted.join(" ")).as_mut_ptr(), null(), null(), 1, EXTENDED_STARTUPINFO_PRESENT, null(), null(), &start.StartupInfo, &mut process);
        assert!(ok != 0, "CreateProcessW: {}", std::io::Error::last_os_error());
        drop((child_in, child_out));
        to_child.write_all(b"document text").unwrap();
        drop(to_child);
        let reader = std::thread::spawn(move || { let mut s = String::new(); let _ = from_child.read_to_string(&mut s); s });
        if WaitForSingleObject(process.hProcess, 60_000) != WAIT_OBJECT_0 { TerminateProcess(process.hProcess, 1); }
        let mut code = 0;
        GetExitCodeProcess(process.hProcess, &mut code);
        output.push_str(&reader.join().unwrap());
        output.push_str(&format!("exit code {code:#x}\n"));
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
        DeleteAppContainerProfile(name.as_ptr());
    }
    let _ = std::fs::remove_dir_all(&folder);
    output
}
