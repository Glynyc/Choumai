//! Windows process tracking (Phase 6). Each launch runs in a **named Job Object**,
//! `Local\Choumai-<marker>`, that the session host creates and holds open (see
//! `host_windows.rs`). Every process the game starts joins that job, so the job's
//! process list is the session: `scan` gives those processes the session's marker and
//! the shared tracking rules (`tracker::classify`/`tick`) do the rest, as on Linux.
//! Reattaching after an app restart opens the job by name again.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{JobObjectBasicProcessIdList, OpenJobObjectW, QueryInformationJobObject};

/// `JOB_OBJECT_QUERY` access right (winnt.h); windows-sys doesn't export it under this name.
const JOB_OBJECT_QUERY: u32 = 0x0004;
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};

use super::tracker::Proc;

/// The job's name for a session marker, as a NUL-terminated UTF-16 string.
/// `Local\` keeps it in this login session's namespace.
pub fn job_name(marker: &str) -> Vec<u16> {
    format!("Local\\Choumai-{marker}").encode_utf16().chain(std::iter::once(0)).collect()
}

/// Closes a handle when dropped.
pub struct Handle(pub HANDLE);

impl Handle {
    pub fn valid(h: HANDLE) -> Option<Handle> {
        (!h.is_null() && h != INVALID_HANDLE_VALUE).then_some(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: we own this handle.
        unsafe { CloseHandle(self.0) };
    }
}

/// PIDs in the session's job, or `None` if the job doesn't exist (any more).
pub fn job_pids(marker: &str) -> Option<Vec<u32>> {
    let name = job_name(marker);
    // SAFETY: valid NUL-terminated name; the handle is closed by `Handle`.
    let job = Handle::valid(unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, name.as_ptr()) })?;
    let mut cap = 256usize;
    loop {
        // JOBOBJECT_BASIC_PROCESS_ID_LIST: two u32 counts (one usize), then the PIDs as usize.
        let mut buf = vec![0usize; cap + 1];
        let bytes = (buf.len() * std::mem::size_of::<usize>()) as u32;
        // SAFETY: the buffer is `bytes` long and suitably aligned.
        let ok = unsafe {
            QueryInformationJobObject(job.0, JobObjectBasicProcessIdList, buf.as_mut_ptr() as *mut c_void, bytes, std::ptr::null_mut())
        };
        // SAFETY: the first 8 bytes are the two u32 counts.
        let (assigned, listed) = unsafe {
            let p = buf.as_ptr() as *const u32;
            (*p as usize, *p.add(1) as usize)
        };
        if ok == 0 {
            if assigned > cap && cap < 65536 {
                cap = assigned + 64; // more processes than room (ERROR_MORE_DATA): ask again
                continue;
            }
            return Some(vec![]);
        }
        return Some(buf[1..1 + listed.min(cap)].iter().map(|&p| p as u32).collect());
    }
}

/// All processes: (pid, parent pid, lower-cased exe name).
fn snapshot() -> Vec<(u32, u32, String)> {
    let mut out = vec![];
    // SAFETY: plain Toolhelp calls with a properly sized entry.
    unsafe {
        let Some(snap) = Handle::valid(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else { return out };
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap.0, &mut e);
        while ok != 0 {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase()));
            ok = Process32NextW(snap.0, &mut e);
        }
    }
    out
}

pub fn scan(markers: &[&str]) -> Vec<Proc> {
    let me = std::process::id();
    let mut procs: Vec<Proc> = snapshot()
        .into_iter()
        .filter(|(pid, ..)| *pid != me && *pid != 0)
        .map(|(pid, ppid, name)| Proc { pid, ppid, names: vec![name], marker: None })
        .collect();
    for m in markers {
        let Some(pids) = job_pids(m) else { continue };
        for p in procs.iter_mut().filter(|p| pids.contains(&p.pid)) {
            p.marker = Some((*m).to_owned());
        }
    }
    procs
}

/// Asks these processes to close their visible windows (like clicking ✕).
pub fn close_windows(pids: &[u32]) {
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam is the `&Vec<u32>` passed below, alive for the EnumWindows call.
        let pids = unsafe { &*(lparam as *const Vec<u32>) };
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pids.contains(&pid) && IsWindowVisible(hwnd) != 0 {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    let list: Vec<u32> = pids.to_vec();
    // SAFETY: the callback only reads `list`, which outlives the call.
    unsafe { EnumWindows(Some(each), &list as *const Vec<u32> as LPARAM) };
}

/// Ends these processes at once.
pub fn terminate(pids: &[u32]) {
    for &pid in pids {
        // SAFETY: the handle is closed by `Handle`.
        if let Some(h) = Handle::valid(unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) }) {
            unsafe { TerminateProcess(h.0, 1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{sessions, Db};
    use crate::launch::tracker::{members, recover, tick, Active};
    use chrono::Utc;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

    /// What the session host does: a named job, the program started suspended, put in
    /// the job, resumed. `cmd_line` is passed to `cmd.exe` as is.
    fn start_in_job(marker: &str, cmd_line: &str) -> (Handle, std::process::Child) {
        let name = job_name(marker);
        let job = Handle::valid(unsafe { CreateJobObjectW(std::ptr::null(), name.as_ptr()) }).expect("job");
        let child = std::process::Command::new("cmd.exe")
            .raw_arg(cmd_line)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        assert_ne!(unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as _) }, 0);
        assert!(crate::launch::host_windows::resume_process(child.id()));
        (job, child)
    }

    fn setup() -> (Db, i64) {
        let db = Db::open_in_memory();
        let install = db
            .with(|c| {
                let g = crate::db::games::create(c, "G", None)?;
                crate::db::installs::add(c, g, &crate::db::installs::NewInstall { exe_path: r"C:\fake\g\game.exe".into(), name: None })
            })
            .unwrap();
        (db, install)
    }

    #[test]
    fn job_names_are_per_session() {
        let n = String::from_utf16(&job_name("abc")[..]).unwrap();
        assert_eq!(n, "Local\\Choumai-abc\0");
        assert_eq!(job_pids("no-such-session-job"), None);
    }

    /// A launcher that exits at once (exit code 4), leaving a grandchild that runs ~2 s:
    /// the job keeps tracking the grandchild until it exits, through the real tick loop.
    #[test]
    fn real_job_is_tracked_until_the_last_process_exits() {
        let (db, install) = setup();
        let marker = format!("test-{}-tree", std::process::id());
        let t0 = Utc::now();
        let (_job, host) = start_in_job(&marker, r#"/c start "" /b ping -n 3 127.0.0.1 & exit 4"#);
        let id = db.with(|c| sessions::start(c, install, &marker, None, &t0.to_rfc3339())).unwrap();
        let mut list = vec![Active {
            session_id: id,
            game_id: 1,
            install_id: install,
            marker: marker.clone(),
            host: Some(host),
            started: t0,
            last_alive: t0,
            last_beat: t0,
            real_seen: false,
            waiting: false,
            empty_ticks: 0,
            exit_code: None,
            log: None,
        }];
        let mut seen_ping = false;
        let mut ended = vec![];
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let procs = scan(&[&marker]);
            seen_ping |= procs.iter().any(|p| p.marker.as_deref() == Some(marker.as_str()) && p.names[0] == "ping.exe");
            ended = tick(&db, &mut list, &procs, Utc::now()).unwrap();
            if !ended.is_empty() {
                break;
            }
        }
        assert!(seen_ping, "the grandchild carried the session's marker");
        assert_eq!(ended.len(), 1, "session ended");
        let elapsed = (Utc::now() - t0).num_milliseconds();
        assert!(elapsed >= 1500, "kept tracking the grandchild after the launcher exited ({elapsed} ms)");
        assert_eq!(ended[0].status, "failed", "under 10 s");
        let code: Option<i32> = db.with(|c| Ok(c.query_row("SELECT exit_code FROM sessions WHERE id = ?1", [id], |r| r.get(0))?)).unwrap();
        assert_eq!(code, Some(4));
    }

    /// After an app restart, a running session is found again through its job's name.
    #[test]
    fn reattaches_by_job_name() {
        let (db, install) = setup();
        let marker = format!("test-{}-reattach", std::process::id());
        let (_job, mut child) = start_in_job(&marker, "/c ping -n 4 127.0.0.1");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let t0 = Utc::now() - chrono::Duration::minutes(5);
        let live = db.with(|c| sessions::start(c, install, &marker, None, &t0.to_rfc3339())).unwrap();
        let procs = scan(&[&marker]);
        assert!(!members(&procs, &marker, None).is_empty(), "job members found by name");
        let (reattached, closed) = recover(&db, &procs, Utc::now()).unwrap();
        assert_eq!(reattached.iter().map(|a| a.session_id).collect::<Vec<_>>(), vec![live]);
        assert!(closed.is_empty());
        terminate(&job_pids(&marker).unwrap());
        let _ = child.wait();
        // TerminateProcess is asynchronous: the job empties a moment later.
        let mut left = job_pids(&marker);
        for _ in 0..30 {
            if left == Some(vec![]) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            left = job_pids(&marker);
        }
        assert_eq!(left, Some(vec![]), "job empty after Stop");
    }
}
