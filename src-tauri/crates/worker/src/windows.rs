//! The worker process on Windows. The app starts it in an AppContainer without capabilities, so it
//! has no network and reads only what every such container may read. A job ends it with the app.

use std::ffi::{OsStr, c_void};
use std::fs::OpenOptions;
use std::io::{self, ErrorKind, PipeReader, PipeWriter, Read, Write};
use std::marker::PhantomData;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_SUCCESS, HANDLE, HANDLE_FLAG_INHERIT, LocalFree,
    SetHandleInformation, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ACCESS_MODE, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, ProgressInvokeNever,
    SE_FILE_OBJECT, SE_OBJECT_TYPE, SE_REGISTRY_KEY, SET_ACCESS, SetEntriesInAclW,
    SetNamedSecurityInfoW, TREE_SEC_INFO_RESET, TRUSTEE_IS_SID, TRUSTEE_W,
    TreeSetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_FLAGS, ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid,
    FreeSid, GetAce, GetTokenInformation, INHERIT_ONLY_ACE, NO_INHERITANCE, PSID,
    SECURITY_CAPABILITIES, SECURITY_MAX_SID_SIZE, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
    TOKEN_APPCONTAINER_INFORMATION, TOKEN_GROUPS, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
    TokenAppContainerSid, TokenCapabilities, TokenIsAppContainer, WinBuiltinAnyPackageSid,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Registry::KEY_READ;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateMutexW, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetCurrentThread, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    OpenProcessToken, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ReleaseMutex,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject,
};
use windows_sys::core::BOOL;

use crate::client::WorkerError;

pub type Input = PipeWriter;
pub type Output = PipeReader;

/// Windows derives the identity of the container from this name.
const CONTAINER: &str = "io.github.jorj-pineda.medred-simplified.worker";

/// How often to check whether the worker still runs, while the app waits for it.
const PIPE_CHECK: Duration = Duration::from_millis(100);

const READ_AND_RUN: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;

/// `ERROR_ALREADY_EXISTS` in the form that this function returns.
const ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;

/// Not in `windows-sys`.
const PROCESS_CREATION_CHILD_PROCESS_RESTRICTED: u32 = 1;

struct Handles {
    process: OwnedHandle,
    /// Closing this kills the worker. Only the app holds it, so that also happens when the app dies.
    job: OwnedHandle,
    id: u32,
}

#[derive(Clone)]
pub struct Process(Arc<Handles>);

/// On Windows, the container blocks services from the start, for every worker.
pub enum Services {
    Cut,
    Keep,
}

impl Process {
    pub fn start(command: Command, _: Services) -> Result<(Self, Input, Output), WorkerError> {
        start(&command).map_err(|_| WorkerError::CannotStart)
    }

    pub fn id(&self) -> u32 {
        self.0.id
    }

    /// Call this once, after the worker is ready.
    pub fn confine(&self, memory: u64) -> Result<(), WorkerError> {
        if !matches!(is_confined(&self.0), Ok(true)) {
            return Err(WorkerError::SandboxFailed);
        }
        limit_job(&self.0.job, Some(memory)).map_err(|_| WorkerError::CannotStart)
    }

    pub fn kill(&self) {
        // SAFETY: the handle is valid. This fails only when the process has already ended.
        unsafe { TerminateJobObject(raw(&self.0.job), 1) };
    }

    pub fn kill_and_wait(&self) {
        self.kill();
        // SAFETY: the handle is valid.
        unsafe { WaitForSingleObject(raw(&self.0.process), INFINITE) };
    }

    pub fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        let process = raw(&self.0.process);
        // SAFETY: the handle and the pointer are valid.
        unsafe {
            match WaitForSingleObject(process, 0) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    check(GetExitCodeProcess(process, &mut code))?;
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}

fn raw(handle: &impl AsRawHandle) -> HANDLE {
    handle.as_raw_handle()
}

fn check(result: BOOL) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn check_code(code: u32) -> io::Result<()> {
    if code != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    Ok(())
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// The identity of the container. `Drop` frees it.
struct Container(PSID);

impl Container {
    fn new() -> io::Result<Self> {
        let mut sid = null_mut();
        // SAFETY: both pointers are valid during the call.
        let result = unsafe {
            DeriveAppContainerSidFromAppContainerName(wide(CONTAINER).as_ptr(), &mut sid)
        };
        if result < 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        Ok(Self(sid))
    }
}

/// Registers the container for this user, unless an earlier start did that. No worker starts
/// without it. Windows then keeps a folder and some settings for the container.
fn register_container() -> io::Result<()> {
    /// Longer than several first starts need together.
    const PATIENCE: u32 = 10_000;
    let name = wide(CONTAINER);
    let text = name.as_ptr();
    // Windows fails in strange ways if two threads or programs do this at the same time.
    // SAFETY: the name is valid, and nothing else owns the new handle.
    let lock = unsafe {
        let lock = CreateMutexW(null(), 0, text);
        if lock.is_null() {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(lock)
    };
    // SAFETY: the handle is valid.
    match unsafe { WaitForSingleObject(raw(&lock), PATIENCE) } {
        WAIT_TIMEOUT => return Err(ErrorKind::TimedOut.into()),
        WAIT_FAILED => return Err(io::Error::last_os_error()),
        // Also if another program died while it held the lock.
        _ => {}
    }
    let mut sid = null_mut();
    // SAFETY: every pointer is valid during the call.
    let result = unsafe { CreateAppContainerProfile(text, text, text, null(), 0, &mut sid) };
    // Frees the identity.
    drop(Container(sid));
    let result = if result < 0 && result != ALREADY_EXISTS {
        Err(io::Error::from_raw_os_error(result))
    } else {
        protect_storage()
    };
    // SAFETY: this thread holds the lock.
    unsafe { ReleaseMutex(raw(&lock)) };
    result
}

/// A container may normally write to its own folder and settings, which stay on the computer. This
/// lets the worker only read them, so that a harmful PDF cannot leave document text there.
fn protect_storage() -> io::Result<()> {
    let container = Container::new()?;
    let local = std::env::var_os("LOCALAPPDATA").ok_or(ErrorKind::NotFound)?;
    let folder = Path::new(&local).join("Packages").join(CONTAINER);
    let settings = format!(
        r"CURRENT_USER\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppContainer\Storage\{CONTAINER}"
    );
    let places = [
        (wide(folder), SE_FILE_OBJECT, FILE_GENERIC_READ),
        (wide(settings), SE_REGISTRY_KEY, KEY_READ),
    ];
    for (name, kind, rights) in places {
        let rules = Rules::of(&name, kind)?;
        // Replaces what the container was allowed to do.
        let inheritance = SUB_CONTAINERS_AND_OBJECTS_INHERIT;
        let changed = rules.with(container.0, rights, SET_ACCESS, inheritance)?;
        // SAFETY: every pointer is valid during the call. It also changes everything inside.
        check_code(unsafe {
            TreeSetNamedSecurityInfoW(
                name.as_ptr(),
                kind,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                changed.0.cast(),
                null(),
                TREE_SEC_INFO_RESET,
                None,
                ProgressInvokeNever,
                null(),
            )
        })?;
    }
    Ok(())
}

/// Memory that Windows allocated with `LocalAlloc`. `Drop` frees it.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: nothing else frees this memory. Null is allowed.
        unsafe { LocalFree(self.0) };
    }
}

/// Who may do what with a file or a group of settings.
struct Rules {
    list: *mut ACL,
    /// Holds `list`.
    _descriptor: Local,
}

impl Rules {
    fn of(name: &[u16], kind: SE_OBJECT_TYPE) -> io::Result<Self> {
        let (mut list, mut descriptor) = (null_mut(), null_mut());
        // SAFETY: the name ends in a zero, and the pointers are valid during the call.
        let result = unsafe {
            GetNamedSecurityInfoW(
                name.as_ptr(),
                kind,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut list,
                null_mut(),
                &mut descriptor,
            )
        };
        let _descriptor = Local(descriptor);
        check_code(result)?;
        if list.is_null() {
            // Everyone may do everything. The app never makes such files.
            return Err(ErrorKind::Unsupported.into());
        }
        Ok(Self { list, _descriptor })
    }

    /// A copy with one more rule. The memory holds an `ACL`.
    fn with(
        &self,
        sid: PSID,
        rights: u32,
        mode: ACCESS_MODE,
        inheritance: ACE_FLAGS,
    ) -> io::Result<Local> {
        let access = EXPLICIT_ACCESS_W {
            grfAccessPermissions: rights,
            grfAccessMode: mode,
            grfInheritance: inheritance,
            Trustee: trustee(sid),
        };
        let mut changed = null_mut();
        // SAFETY: every pointer is valid during the call.
        let result = unsafe { SetEntriesInAclW(1, &access, self.list, &mut changed) };
        let changed = Local(changed.cast());
        check_code(result)?;
        Ok(changed)
    }

    /// Whether one rule names exactly this identity. Windows can also calculate what someone may
    /// do, but that counts rules for "Everyone", which do not apply to a container.
    fn allow(&self, sid: PSID, rights: u32) -> bool {
        /// `ACCESS_ALLOWED_ACE_TYPE`. Other kinds of rules look different in memory.
        const ALLOWED: u8 = 0;
        // SAFETY: the list is valid while `self` lives. Windows returns pointers into it, and a
        // rule of this kind has a mask and then an identity.
        unsafe {
            (0..u32::from((*self.list).AceCount)).any(|index| {
                let mut rule = null_mut();
                if GetAce(self.list, index, &mut rule) == 0 {
                    return false;
                }
                let rule = rule.cast::<ACCESS_ALLOWED_ACE>();
                (*rule).Header.AceType == ALLOWED
                    // Such a rule is only for files inside a folder.
                    && u32::from((*rule).Header.AceFlags) & INHERIT_ONLY_ACE == 0
                    && (*rule).Mask & rights == rights
                    && EqualSid((&raw mut (*rule).SidStart).cast(), sid) != 0
            })
        }
    }
}

fn trustee(sid: PSID) -> TRUSTEE_W {
    TRUSTEE_W {
        TrusteeForm: TRUSTEE_IS_SID,
        ptstrName: sid.cast(),
        // SAFETY: zeros are valid here, and mean nothing special.
        ..unsafe { std::mem::zeroed() }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Windows made this value, and nothing uses it any more.
            unsafe { FreeSid(self.0) };
        }
    }
}

fn start(command: &Command) -> io::Result<(Process, Input, Output)> {
    register_container()?;
    let container = Container::new()?;
    let (child_input, input) = io::pipe()?;
    let (output, child_output) = io::pipe()?;
    // A harmful PDF could make the worker print document text.
    let nothing = OpenOptions::new().write(true).open("NUL")?;
    let inherited = [raw(&child_input), raw(&child_output), raw(&nothing)];
    for handle in inherited {
        // SAFETY: the handle is valid.
        check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }

    // SAFETY: Windows accepts null for both, and returns a new handle.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: nothing else owns this handle.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    limit_job(&job, None)?;

    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: container.0,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let jobs = [raw(&job)];
    let mut attributes = Attributes::new(4)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &capabilities)?;
    // Without this list, the worker would get every handle that can be inherited.
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &inherited)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
    attributes.set(
        PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
        &PROCESS_CREATION_CHILD_PROCESS_RESTRICTED,
    )?;

    // SAFETY: zeros are valid for both structures.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    [
        startup.StartupInfo.hStdInput,
        startup.StartupInfo.hStdOutput,
        startup.StartupInfo.hStdError,
    ] = inherited;
    startup.lpAttributeList = attributes.list();

    let program = wide(command.get_program());
    let mut line = command_line(command);
    // Windows needs both. It changes the second one to the folder of the container.
    let system = std::env::var_os("SystemRoot").ok_or(ErrorKind::NotFound)?;
    let local = std::env::var_os("LOCALAPPDATA").ok_or(ErrorKind::NotFound)?;
    let mut environment = Vec::new();
    for (name, value) in [("LOCALAPPDATA=", &local), ("SystemRoot=", &system)] {
        environment.extend(OsStr::new(name).encode_wide());
        environment.extend(wide(value));
    }
    environment.push(0);
    // SAFETY: every pointer stays valid during the call, and texts end in a zero.
    check(unsafe {
        CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            // A console would need a helper process, which the worker may not start.
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | DETACHED_PROCESS,
            environment.as_ptr().cast(),
            wide(&system).as_ptr(),
            &startup.StartupInfo,
            &mut started,
        )
    })?;
    // SAFETY: nothing else owns these two handles.
    let process = unsafe {
        drop(OwnedHandle::from_raw_handle(started.hThread));
        OwnedHandle::from_raw_handle(started.hProcess)
    };
    let handles = Handles {
        process,
        job,
        id: started.dwProcessId,
    };
    Ok((Process(Arc::new(handles)), input, output))
}

/// The program and its arguments as one text, in the way that Windows programs split it again.
fn command_line(command: &Command) -> Vec<u16> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let mut line = Vec::new();
    for part in std::iter::once(command.get_program()).chain(command.get_args()) {
        if !line.is_empty() {
            line.push(b' ' as u16);
        }
        line.push(QUOTE);
        let mut backslashes = 0;
        for unit in part.encode_wide() {
            if unit == QUOTE {
                // Doubles the backslashes before a quote, and adds one for the quote.
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = if unit == BACKSLASH {
                backslashes + 1
            } else {
                0
            };
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
    line.push(0);
    line
}

/// Settings for a new process. Each value must stay valid until the process has started.
struct Attributes(Vec<usize>);

impl Attributes {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: with a null list, this only returns the size.
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: the storage has the size that Windows asked for.
        check(unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), count, 0, &mut size)
        })?;
        Ok(Self(storage))
    }

    fn list(&mut self) -> *mut c_void {
        self.0.as_mut_ptr().cast()
    }

    fn set<T>(&mut self, name: u32, value: &T) -> io::Result<()> {
        // SAFETY: the pointer and the size describe `value`.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0,
                name as usize,
                (&raw const *value).cast(),
                size_of::<T>(),
                null_mut(),
                null(),
            )
        })
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: `new` made this list.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

fn limit_job(job: &OwnedHandle, memory: Option<u64>) -> io::Result<()> {
    fn set<T>(job: &OwnedHandle, class: JOBOBJECTINFOCLASS, value: &T) -> io::Result<()> {
        let size = size_of::<T>() as u32;
        // SAFETY: the pointer and the size describe `value`.
        check(unsafe { SetInformationJobObject(raw(job), class, (&raw const *value).cast(), size) })
    }
    // SAFETY: zeros are valid here, and mean no limit.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    if let Some(memory) = memory {
        limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        limits.ProcessMemoryLimit = memory as usize;
    }
    set(job, JobObjectExtendedLimitInformation, &limits)?;
    let no_windows = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    set(job, JobObjectBasicUIRestrictions, &no_windows)
}

/// Asks Windows whether the worker is in our container, has no capabilities, and is in our job.
fn is_confined(worker: &Handles) -> io::Result<bool> {
    let process = raw(&worker.process);
    let mut in_job = 0;
    // SAFETY: the handles and the pointer are valid.
    check(unsafe { IsProcessInJob(process, raw(&worker.job), &mut in_job) })?;
    let token = token(process)?;
    let container = Container::new()?;
    let sid = token_information(&token, TokenAppContainerSid)?;
    let capabilities = token_information(&token, TokenCapabilities)?;
    // SAFETY: Windows filled both buffers with these structures. `Vec<usize>` aligns them.
    let (sid, capabilities) = unsafe {
        (
            (*sid.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer,
            (*capabilities.as_ptr().cast::<TOKEN_GROUPS>()).GroupCount,
        )
    };
    // SAFETY: both values are valid identities.
    let is_ours = !sid.is_null() && unsafe { EqualSid(sid, container.0) } != 0;
    Ok(in_job != 0 && is_contained(&token)? && is_ours && capabilities == 0)
}

fn token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: the handle and the pointer are valid, and nothing else owns the new handle.
    unsafe {
        check(OpenProcessToken(process, TOKEN_QUERY, &mut token))?;
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

fn token_information(
    token: &OwnedHandle,
    class: TOKEN_INFORMATION_CLASS,
) -> io::Result<Vec<usize>> {
    let mut buffer = vec![0usize; 512];
    let mut size = size_of_val(buffer.as_slice()) as u32;
    // SAFETY: the pointer and the size describe `buffer`.
    check(unsafe {
        GetTokenInformation(
            raw(token),
            class,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    })?;
    Ok(buffer)
}

fn is_contained(token: &OwnedHandle) -> io::Result<bool> {
    Ok(token_information(token, TokenIsAppContainer)?[0] as u32 != 0)
}

/// Whether this process runs in a container. The worker asks this about itself, and must stop if
/// the answer is no.
pub fn is_in_container() -> bool {
    // SAFETY: this always returns a valid handle that needs no closing.
    let own = unsafe { GetCurrentProcess() };
    token(own)
        .and_then(|token| is_contained(&token))
        .unwrap_or(false)
}

/// Ends this process without the cleanup code of its libraries.
pub fn stop() -> ! {
    // SAFETY: the handle is always valid.
    unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    unreachable!("Windows did not end the process");
}

/// Lets the worker read and run one file of the app. Files in "Program Files" already allow this.
/// It fails if the user may not change the file.
pub fn let_worker_run(file: &Path) -> io::Result<()> {
    allow(file, READ_AND_RUN)
}

/// Lets the worker read one file, but not run it. It fails if the user may not change the file.
pub fn let_worker_read(file: &Path) -> io::Result<()> {
    allow(file, FILE_GENERIC_READ)
}

fn allow(file: &Path, rights: u32) -> io::Result<()> {
    let container = Container::new()?;
    // Numbers, because Windows expects an identity at an address that is a multiple of 4.
    let mut everyone = [0u32; SECURITY_MAX_SID_SIZE.div_ceil(4) as usize];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: the pointer and the size describe `everyone`.
    check(unsafe {
        CreateWellKnownSid(
            WinBuiltinAnyPackageSid,
            null_mut(),
            everyone.as_mut_ptr().cast(),
            &mut size,
        )
    })?;
    let name = wide(file);
    let rules = Rules::of(&name, SE_FILE_OBJECT)?;
    if rules.allow(container.0, rights) || rules.allow(everyone.as_mut_ptr().cast(), rights) {
        return Ok(());
    }
    let changed = rules.with(container.0, rights, GRANT_ACCESS, NO_INHERITANCE)?;
    // SAFETY: every pointer is valid during the call.
    check_code(unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            changed.0.cast(),
            null(),
        )
    })
}

/// One end of a pipe. Windows cannot stop waiting for a pipe at a given moment, so another thread
/// watches the wait. At the deadline, it kills the worker.
pub struct Timed<'a, P> {
    pipe: &'a mut P,
    is_late: Arc<AtomicBool>,
    /// Dropping this ends the watching thread.
    done: Option<mpsc::Sender<()>>,
    watcher: Option<JoinHandle<()>>,
    /// Keeps this on the thread that created it, because the other thread watches only that one.
    _same_thread: PhantomData<*const ()>,
}

/// Waits until the watching thread has ended. Otherwise, it could end a later, unrelated wait of
/// this thread, or kill the worker after the answer arrived. It never blocks, so this is short.
impl<P> Drop for Timed<'_, P> {
    fn drop(&mut self) {
        self.done.take();
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

impl<'a, P> Timed<'a, P> {
    pub fn new(pipe: &'a mut P, deadline: Instant, process: &Process) -> Self {
        let (done, wait) = mpsc::channel::<()>();
        let is_late = Arc::new(AtomicBool::new(false));
        let (late, worker) = (is_late.clone(), process.clone());
        let started = this_thread().and_then(|waiting| {
            let watch = move || {
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    let pause = left.clamp(Duration::from_millis(1), PIPE_CHECK);
                    if wait.recv_timeout(pause) != Err(RecvTimeoutError::Timeout) {
                        return;
                    }
                    if Instant::now() >= deadline {
                        late.store(true, Ordering::SeqCst);
                        worker.kill();
                    }
                    // Usually, the pipe closes with the worker. But a program that the app started
                    // at the same moment can hold a copy of the pipe, and keep it open.
                    if !matches!(worker.try_wait(), Ok(None)) {
                        // SAFETY: the handle is valid. This fails when the thread does not wait.
                        unsafe { CancelSynchronousIo(raw(&waiting)) };
                    }
                }
            };
            thread::Builder::new().spawn(watch)
        });
        if started.is_err() {
            // Without the other thread, nothing would end the wait.
            is_late.store(true, Ordering::SeqCst);
            process.kill();
        }
        Self {
            pipe,
            is_late,
            done: Some(done),
            watcher: started.ok(),
            _same_thread: PhantomData,
        }
    }

    /// Rust reports a wait that another thread ended as `TimedOut`, also before the deadline.
    fn finish<T>(&self, result: io::Result<T>) -> io::Result<T> {
        self.check_time()?;
        result.map_err(|error| match error.kind() {
            ErrorKind::TimedOut => ErrorKind::BrokenPipe.into(),
            _ => error,
        })
    }

    fn check_time(&self) -> io::Result<()> {
        if self.is_late.load(Ordering::SeqCst) {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}

fn this_thread() -> io::Result<OwnedHandle> {
    let mut thread = null_mut();
    // SAFETY: the pointer is valid, and nothing else owns the new handle.
    unsafe {
        let process = GetCurrentProcess();
        check(DuplicateHandle(
            process,
            GetCurrentThread(),
            process,
            &mut thread,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        ))?;
        Ok(OwnedHandle::from_raw_handle(thread))
    }
}

impl<P: Read> Read for Timed<'_, P> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.check_time()?;
        let result = self.pipe.read(buffer);
        self.finish(result)
    }
}

impl<P: Write> Write for Timed<'_, P> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.check_time()?;
        let result = self.pipe.write(buffer);
        self.finish(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pipe.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;

    /// Everything here is right except for the container.
    #[test]
    fn refuses_a_process_without_a_container() {
        let mut child = Command::new("cmd").stdin(Stdio::piped()).spawn().unwrap();
        // SAFETY: Windows returns a new handle, and nothing else owns it.
        let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(null(), null())) };
        limit_job(&job, None).unwrap();
        // SAFETY: both handles are valid.
        check(unsafe { AssignProcessToJobObject(raw(&job), raw(&child)) }).unwrap();
        let id = child.id();
        let input = child.stdin.take();
        let process = OwnedHandle::from(child);
        let worker = Process(Arc::new(Handles { process, job, id }));
        assert_eq!(
            worker.confine(1_000_000_000),
            Err(WorkerError::SandboxFailed)
        );
        worker.kill_and_wait();
        drop(input);
    }

    /// A copy of the pipe keeps it open, so only the watching thread can end the wait.
    #[test]
    fn ends_a_wait_for_a_pipe_that_stays_open() {
        for ends_early in [false, true] {
            let mut child = Command::new("cmd").stdin(Stdio::piped()).spawn().unwrap();
            // SAFETY: Windows returns a new handle, and nothing else owns it.
            let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(null(), null())) };
            // SAFETY: both handles are valid.
            check(unsafe { AssignProcessToJobObject(raw(&job), raw(&child)) }).unwrap();
            let (id, input) = (child.id(), child.stdin.take());
            let process = OwnedHandle::from(child);
            let worker = Process(Arc::new(Handles { process, job, id }));
            let (mut output, copy) = io::pipe().unwrap();
            let start = Instant::now();
            let wait = Duration::from_secs(if ends_early { 60 } else { 1 });
            if ends_early {
                worker.kill();
            }
            let result = Timed::new(&mut output, start + wait, &worker).read(&mut [0]);
            let is_late = result.unwrap_err().kind() == ErrorKind::TimedOut;
            assert_eq!(is_late, !ends_early);
            // The watching thread has its own copy, so it must be gone.
            assert_eq!(Arc::strong_count(&worker.0), 1);
            assert!(start.elapsed() < Duration::from_secs(10));
            drop((copy, input));
        }
    }

    #[test]
    fn keeps_arguments_whole() {
        let mut command = Command::new(r"C:\Program Files\a.exe");
        command.args([r"C:\two words\", r#"a"b"#, r#"\"#, ""]);
        let line = String::from_utf16(&command_line(&command)).unwrap();
        let expected = r#""C:\Program Files\a.exe" "C:\two words\\" "a\"b" "\\" """#;
        assert_eq!(line.trim_end_matches('\0'), expected);
    }
}
