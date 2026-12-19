//! Process-group-isolated child execution with clean watchdog termination
//! and SIGINT/SIGTERM propagation to isolated child process groups.

use std::{
    collections::BTreeMap,
    io::Read,
    path::Path,
    process::{
        Command,
        ExitStatus,
        Stdio,
    },
    sync::{
        Once,
        atomic::{
            AtomicI32,
            Ordering,
        },
        mpsc,
    },
    thread,
    time::{
        Duration,
        Instant,
    },
};

pub const DEFAULT_SIGTERM_GRACE: Duration = Duration::from_millis(80);
pub const WINDOWS_WRAPPER_SIGTERM_GRACE: Duration = Duration::from_secs(3);

static INTERRUPTED_SIGNAL: AtomicI32 = AtomicI32::new(0);
#[cfg(unix)]
static SIGNAL_INSTALL_ONCE: Once = Once::new();

#[cfg(unix)]
extern "C" fn handle_termination_signal(sig: libc::c_int) {
    INTERRUPTED_SIGNAL.store(sig, Ordering::SeqCst);
}

/// Install async-signal-safe SIGINT/SIGTERM handlers that record the received
/// signal so active watchdogs terminate their isolated child process groups
/// cleanly before xtask exits.
pub fn install_signal_handlers() {
    #[cfg(unix)]
    SIGNAL_INSTALL_ONCE.call_once(|| unsafe {
        for sig in [libc::SIGINT, libc::SIGTERM] {
            let mut old: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(sig, std::ptr::null(), &mut old) == 0
                && old.sa_sigaction == libc::SIG_IGN
            {
                continue;
            }
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = handle_termination_signal as *const () as usize;
            libc::sigemptyset(&mut sa.sa_mask);
            sa.sa_flags = libc::SA_RESTART;
            let _ = libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    });
}

pub fn interrupted_signal() -> Option<i32> {
    let sig = INTERRUPTED_SIGNAL.load(Ordering::SeqCst);
    (sig != 0).then_some(sig)
}

#[derive(Clone, Debug)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: std::path::PathBuf,
    pub env: BTreeMap<String, String>,
    pub timeout: Duration,
}

#[derive(Clone, Debug)]
pub struct ProcessOutput {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub interrupted: bool,
    pub duration: Duration,
    pub stdout: String,
    pub stderr: String,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        !self.timed_out && !self.interrupted && self.exit_code == Some(0)
    }

    pub fn tail(&self, max_lines: usize) -> (String, String) {
        (
            tail_lines(&self.stdout, max_lines),
            tail_lines(&self.stderr, max_lines),
        )
    }
}

pub fn tail_lines(text: &str, max_lines: usize) -> String {
    if max_lines == 0 || text.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

pub fn run_command_with_watchdog(spec: &CommandSpec) -> anyhow::Result<ProcessOutput> {
    run_command_with_watchdog_grace(spec, DEFAULT_SIGTERM_GRACE)
}

pub fn run_command_with_watchdog_grace(
    spec: &CommandSpec,
    sigterm_grace: Duration,
) -> anyhow::Result<ProcessOutput> {
    if interrupted_signal().is_some() {
        return Ok(ProcessOutput {
            exit_code: None,
            timed_out: false,
            interrupted: true,
            duration: Duration::ZERO,
            stdout: String::new(),
            stderr: String::new(),
        });
    }

    let start = Instant::now();
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for (k, v) in &spec.env {
        cmd.env(k, v);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    let _ = libc::setpgid(0, 0);
                }
                Ok(())
            });
        }
    }

    let mut child = cmd.spawn().map_err(|e| {
        anyhow::anyhow!(
            "failed to spawn `{}` in {}: {e}",
            spec.program,
            spec.cwd.display()
        )
    })?;

    let child_pid = child.id();
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stdout_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stderr_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let (tx, rx) = mpsc::channel::<std::io::Result<ExitStatus>>();
    let poll_interval = Duration::from_millis(10);
    let mut timed_out = false;
    let mut interrupted = false;
    let mut final_status: Option<ExitStatus> = None;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                final_status = Some(status);
                break;
            }
            Ok(None) => {
                if interrupted_signal().is_some() {
                    interrupted = true;
                    final_status = terminate_child_with_grace(
                        &mut child,
                        child_pid,
                        sigterm_grace,
                    );
                    break;
                }
                if start.elapsed() >= spec.timeout {
                    timed_out = true;
                    final_status = terminate_child_with_grace(
                        &mut child,
                        child_pid,
                        sigterm_grace,
                    );
                    break;
                }
                thread::sleep(poll_interval);
            }
            Err(err) => {
                let _ = tx.send(Err(err));
                break;
            }
        }
    }
    drop(rx);

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    Ok(ProcessOutput {
        exit_code: final_status.and_then(|s| s.code()),
        timed_out,
        interrupted,
        duration: start.elapsed(),
        stdout,
        stderr,
    })
}

fn terminate_child_with_grace(
    child: &mut std::process::Child,
    pid: u32,
    sigterm_grace: Duration,
) -> Option<ExitStatus> {
    #[cfg(unix)]
    unsafe {
        let pgid = pid as libc::pid_t;
        if pgid > 0 {
            // Send SIGTERM to the isolated process group (-pgid) and exact pid.
            let _ = libc::kill(-pgid, libc::SIGTERM);
            let _ = libc::kill(pgid, libc::SIGTERM);
        }
    }

    let grace_deadline = Instant::now() + sigterm_grace;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                #[cfg(unix)]
                unsafe {
                    let pgid = pid as libc::pid_t;
                    if pgid > 0 {
                        let _ = libc::kill(-pgid, libc::SIGKILL);
                    }
                }
                return Some(status);
            },
            Ok(None) if Instant::now() < grace_deadline => {
                thread::sleep(Duration::from_millis(10));
            },
            _ => break,
        }
    }

    #[cfg(unix)]
    unsafe {
        let pgid = pid as libc::pid_t;
        if pgid > 0 {
            let _ = libc::kill(-pgid, libc::SIGKILL);
            let _ = libc::kill(pgid, libc::SIGKILL);
        }
    }

    let reap_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < reap_deadline => {
                thread::sleep(Duration::from_millis(10));
            },
            _ => {
                let _ = child.kill();
                return child.wait().ok();
            },
        }
    }
}

pub fn command_exists(program: &str) -> bool {
    if Path::new(program).is_absolute() {
        return Path::new(program).is_file();
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let full = dir.join(program);
            if full.is_file() {
                return true;
            }
        }
    }
    false
}
