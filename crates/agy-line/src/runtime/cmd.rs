//! Bounded-timeout subprocess runner with Unix process-group kill (`killpg`) and
//! Windows `CREATE_NO_WINDOW` + Job Object tree termination (`KILL_ON_JOB_CLOSE`).

use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CmdOutput {
    pub status_code: i32,
    pub stdout: Vec<u8>,
    #[allow(dead_code)]
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

const MAX_PIPE_CAPTURE: usize = 512 * 1024;

fn read_pipe_bounded<R: Read>(mut reader: R) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut limited = (&mut reader).take(MAX_PIPE_CAPTURE as u64);
    let _ = limited.read_to_end(&mut buf);
    buf
}

/// Runs an executable at `program` with a strict wall-clock `timeout`, killing the entire
/// process group / job tree on timeout or drop.
pub fn run_command_with_timeout(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    env_vars: &[(&str, &str)],
    timeout: Duration,
) -> io::Result<CmdOutput> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for &(k, v) in env_vars {
        cmd.env(k, v);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    #[cfg(windows)]
    let job_guard = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
        WindowsJobGuard::create().ok()
    };

    let mut child = cmd.spawn()?;

    #[cfg(windows)]
    if let Some(ref job) = job_guard {
        use std::os::windows::io::AsRawHandle;
        job.assign(child.as_raw_handle());
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_thread =
        std::thread::spawn(move || stdout_pipe.map(read_pipe_bounded).unwrap_or_default());
    let err_thread =
        std::thread::spawn(move || stderr_pipe.map(read_pipe_bounded).unwrap_or_default());

    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let mut exit_code = -1i32;

    loop {
        match child.try_wait()? {
            Some(status) => {
                exit_code = status.code().unwrap_or(-1);
                break;
            }
            None => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    kill_process_tree(&mut child);
                    #[cfg(windows)]
                    if let Some(ref job) = job_guard {
                        job.terminate();
                    }
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();

    Ok(CmdOutput {
        status_code: exit_code,
        stdout,
        stderr,
        timed_out,
    })
}

fn kill_process_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as libc::pid_t;
        if pid > 0 {
            unsafe {
                libc::killpg(pid, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
}

#[cfg(windows)]
struct WindowsJobGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl WindowsJobGuard {
    fn create() -> io::Result<Self> {
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                let err = io::Error::last_os_error();
                CloseHandle(handle);
                return Err(err);
            }
            Ok(Self { handle })
        }
    }

    fn assign(&self, process_handle: std::os::windows::io::RawHandle) {
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        unsafe {
            let _ = AssignProcessToJobObject(self.handle, process_handle as _);
        }
    }

    fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        unsafe {
            let _ = TerminateJobObject(self.handle, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for WindowsJobGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        unsafe {
            CloseHandle(self.handle);
        }
    }
}
