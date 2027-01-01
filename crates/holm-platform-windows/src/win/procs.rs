//! Processes (C.29): facts of a running process, and a program run with no window, no shell and a time limit that
//! ends its whole tree.

use std::io::Read;
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;

use holm_base::msg::Wall;
use windows::Win32::Foundation::{
    CloseHandle, FILETIME, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::pure::procs::{command_line, keep};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessInfo {
    pub started: Wall,
    pub program: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOutput {
    /// None for a program ended at the time limit or not started.
    pub exit: Option<u32>,
    pub output: Vec<u8>,
}

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// FILETIME (100 ns since 1601) to milliseconds since 1970.
fn wall(ft: FILETIME) -> Wall {
    let t = ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) as i64;
    Wall((t - 116_444_736_000_000_000) / 10_000)
}

pub fn info(pid: u32) -> Option<ProcessInfo> {
    unsafe {
        let h = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let (mut c, mut e, mut k, mut u) = Default::default();
        GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u).ok()?;
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()?;
        Some(ProcessInfo {
            started: wall(c),
            program: PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])),
        })
    }
}

/// Runs `program` in a job object; closing the job at the time limit ends the whole tree.
pub fn run(
    program: &Path,
    args: &[String],
    folder: &Path,
    time_limit: Duration,
    output_limit: usize,
) -> RunOutput {
    let not_started = RunOutput {
        exit: None,
        output: Vec::new(),
    };
    unsafe {
        let Ok(job) = CreateJobObjectW(None, PCWSTR::null()) else {
            return not_started;
        };
        let job = Owned(job);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .is_err()
        {
            return not_started;
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            bInheritHandle: true.into(),
            ..Default::default()
        };
        // Output pipe, and an input pipe whose write end is closed at once (input closed).
        let (mut out_r, mut out_w, mut in_r, mut in_w) = Default::default();
        if CreatePipe(&mut out_r, &mut out_w, Some(&sa), 0).is_err() {
            return not_started;
        }
        let (out_r, out_w) = (Owned(out_r), Owned(out_w));
        if CreatePipe(&mut in_r, &mut in_w, Some(&sa), 0).is_err() {
            return not_started;
        }
        let (in_r, in_w) = (Owned(in_r), Owned(in_w));
        let _ = SetHandleInformation(out_r.0, HANDLE_FLAG_INHERIT.0, Default::default());
        let _ = SetHandleInformation(in_w.0, HANDLE_FLAG_INHERIT.0, Default::default());
        drop(in_w);
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: in_r.0,
            hStdOutput: out_w.0,
            // Error output discarded: no handle.
            hStdError: HANDLE::default(),
            ..Default::default()
        };
        let mut cmd = wide(&command_line(&program.to_string_lossy(), args));
        let app = wide(&program.to_string_lossy());
        let dir = wide(&folder.to_string_lossy());
        let mut pi = PROCESS_INFORMATION::default();
        if CreateProcessW(
            PCWSTR(app.as_ptr()),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
            None,
            PCWSTR(dir.as_ptr()),
            &si,
            &mut pi,
        )
        .is_err()
        {
            return not_started;
        }
        let (process, thread) = (Owned(pi.hProcess), Owned(pi.hThread));
        // In the job before it runs, so every child is in it too.
        if AssignProcessToJobObject(job.0, process.0).is_err() {
            let _ = TerminateJobObject(job.0, 1);
            let _ = windows::Win32::System::Threading::TerminateProcess(process.0, 1);
            return not_started;
        }
        ResumeThread(thread.0);
        drop((out_w, in_r));
        // The reader owns the read end; it ends when every writer in the tree is gone.
        let raw = out_r.0.0 as usize;
        std::mem::forget(out_r);
        let reader = std::thread::spawn(move || {
            let mut f = std::fs::File::from_raw_handle(raw as *mut _);
            let mut kept = Vec::new();
            let mut chunk = [0u8; 8192];
            while let Ok(n) = f.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                keep(&mut kept, output_limit, &chunk[..n]);
            }
            kept
        });
        let ms = time_limit.as_millis().min(u32::MAX as u128 - 1) as u32;
        let exit = if WaitForSingleObject(process.0, ms) == WAIT_OBJECT_0 {
            let mut code = 0u32;
            GetExitCodeProcess(process.0, &mut code).ok().map(|_| code)
        } else {
            let _ = TerminateJobObject(job.0, 1);
            None
        };
        // Closing the job ends what is left of the tree, so the pipe closes.
        drop(job);
        RunOutput {
            exit,
            output: reader.join().unwrap_or_default(),
        }
    }
}
