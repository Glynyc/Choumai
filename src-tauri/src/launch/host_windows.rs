//! The session host on Windows: `choumai --session-host`, started once per launch.
//!
//! It creates the session's **named Job Object** (`Local\Choumai-<marker>`), starts the
//! game suspended, puts it in the job and resumes it, so the game and everything it
//! starts belong to the job from their first instruction. It holds the job's handle,
//! which keeps the name alive for the app to open (also after an app restart), and
//! exits with the game's exit code once the job has no processes left.
//!
//! The job has no kill-on-close and allows no breakaway: closing Choumai leaves the game
//! running, and a game's children can't slip out of the session.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectAssociateCompletionPortInformation, SetInformationJobObject,
    JOBOBJECT_ASSOCIATE_COMPLETION_PORT,
};
use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, CREATE_SUSPENDED, INFINITE, THREAD_SUSPEND_RESUME};
use windows_sys::Win32::System::IO::{CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED};

use super::command::LaunchSpec;
use super::host::SPEC_ENV;
use super::tracker_windows::{job_name, Handle};

/// `JOB_OBJECT_MSG_ACTIVE_PROCESS_ZERO`: the job's last process exited.
const MSG_ACTIVE_PROCESS_ZERO: u32 = 4;

/// Resumes every thread of a process started with `CREATE_SUSPENDED`.
/// (std's `Child` doesn't expose the main thread's handle.)
pub(crate) fn resume_process(pid: u32) -> bool {
    let mut resumed = false;
    // SAFETY: plain Toolhelp/thread calls; handles are closed by `Handle`.
    unsafe {
        let Some(snap) = Handle::valid(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)) else { return false };
        let mut t: THREADENTRY32 = std::mem::zeroed();
        t.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut ok = Thread32First(snap.0, &mut t);
        while ok != 0 {
            if t.th32OwnerProcessID == pid {
                if let Some(h) = Handle::valid(OpenThread(THREAD_SUSPEND_RESUME, 0, t.th32ThreadID)) {
                    resumed |= ResumeThread(h.0) != u32::MAX;
                }
            }
            ok = Thread32Next(snap.0, &mut t);
        }
    }
    resumed
}

pub fn run() -> i32 {
    let spec: LaunchSpec = match std::env::var(SPEC_ENV).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        Some(s) => s,
        None => {
            eprintln!("choumai session host: missing or invalid {SPEC_ENV}");
            return 120;
        }
    };
    let marker = spec.env.iter().rev().find(|(k, _)| k == super::MARKER_ENV).map(|(_, v)| v.clone()).unwrap_or_default();

    let mut log = spec.log.as_ref().and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok());
    let note = |log: &mut Option<std::fs::File>, line: String| {
        if let Some(f) = log.as_mut() {
            use std::io::Write;
            let _ = writeln!(f, "[choumai] {line}");
        }
    };
    note(&mut log, format!("{} {:?}", spec.program.display(), spec.args));
    note(&mut log, format!("cwd {}", spec.cwd.display()));
    note(&mut log, format!("job Local\\Choumai-{marker}"));

    // SAFETY: Win32 calls with valid arguments; handles are closed by `Handle` on return.
    let (job, port) = unsafe {
        let name = job_name(&marker);
        let Some(job) = Handle::valid(CreateJobObjectW(std::ptr::null(), name.as_ptr())) else {
            note(&mut log, format!("couldn't create the job object: {}", std::io::Error::last_os_error()));
            return 121;
        };
        let Some(port) = Handle::valid(CreateIoCompletionPort(INVALID_HANDLE_VALUE, std::ptr::null_mut(), 0, 1)) else {
            note(&mut log, format!("couldn't create a completion port: {}", std::io::Error::last_os_error()));
            return 121;
        };
        let assoc = JOBOBJECT_ASSOCIATE_COMPLETION_PORT { CompletionKey: job.0, CompletionPort: port.0 };
        if SetInformationJobObject(
            job.0,
            JobObjectAssociateCompletionPortInformation,
            &assoc as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_ASSOCIATE_COMPLETION_PORT>() as u32,
        ) == 0
        {
            note(&mut log, format!("couldn't watch the job object: {}", std::io::Error::last_os_error()));
            return 121;
        }
        (job, port)
    };

    let (out, err) = match &log {
        Some(f) => (f.try_clone().map(Stdio::from).unwrap_or(Stdio::null()), f.try_clone().map(Stdio::from).unwrap_or(Stdio::null())),
        None => (Stdio::null(), Stdio::null()),
    };
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .creation_flags(CREATE_SUSPENDED);
    cmd.env_remove(SPEC_ENV);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            note(&mut log, format!("couldn't start {}: {e}", spec.program.display()));
            return 127;
        }
    };
    // SAFETY: both handles are valid; the child is still suspended.
    if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as _) } == 0 {
        note(&mut log, format!("couldn't add the game to its job object: {}", std::io::Error::last_os_error()));
        let _ = child.kill();
        return 121;
    }
    if !resume_process(child.id()) {
        note(&mut log, "couldn't resume the game's main thread".into());
        let _ = child.kill();
        return 121;
    }

    // Watch the game for the app (it may be closed): the job holds the whole tree, so the
    // marker (the job's PIDs, see `tracker::scan`) finds everything; no host PID needed.
    let watcher = spec.state.clone().filter(|_| !marker.is_empty()).and_then(|path| {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        super::host_state::spawn_watcher(path, marker.clone(), None, stop.clone()).ok().map(|h| (h, stop))
    });

    // Wait until the job is empty: the game and everything it started have exited.
    loop {
        let (mut msg, mut key, mut ov): (u32, usize, *mut OVERLAPPED) = (0, 0, std::ptr::null_mut());
        // SAFETY: valid port and out-pointers.
        let ok = unsafe { GetQueuedCompletionStatus(port.0, &mut msg, &mut key, &mut ov, INFINITE) };
        if ok == 0 {
            break;
        }
        if key == job.0 as usize && msg == MSG_ACTIVE_PROCESS_ZERO {
            break;
        }
    }
    let code = child.try_wait().ok().flatten().and_then(|s| s.code()).unwrap_or(0);
    if let Some(path) = &spec.state {
        super::host_state::finish_watcher(path, watcher, code);
    }
    drop(job);
    code
}
