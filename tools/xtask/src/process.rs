//! Process-group-isolated child execution with clean watchdog termination.

use std::{
    collections::BTreeMap,
    io::Read,
    path::Path,
    process::{
        Command,
        ExitStatus,
        Stdio,
    },
    sync::mpsc,
    thread,
    time::{
        Duration,
        Instant,
    },
};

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
    pub duration: Duration,
    pub stdout: String,
    pub stderr: String,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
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
    let mut final_status: Option<ExitStatus> = None;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                final_status = Some(status);
                break;
            }
            Ok(None) => {
                if start.elapsed() >= spec.timeout {
                    timed_out = true;
                    terminate_process_group(child_pid);
                    // Wait briefly for child reap after SIGTERM/SIGKILL
                    let reap_deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                final_status = Some(status);
                                break;
                            }
                            Ok(None) if Instant::now() < reap_deadline => {
                                thread::sleep(Duration::from_millis(10));
                            }
                            _ => {
                                let _ = child.kill();
                                final_status = child.wait().ok();
                                break;
                            }
                        }
                    }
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
        duration: start.elapsed(),
        stdout,
        stderr,
    })
}

fn terminate_process_group(pid: u32) {
    #[cfg(unix)]
    unsafe {
        let pgid = pid as libc::pid_t;
        if pgid > 0 {
            // Send SIGTERM to the isolated process group (-pgid) and exact pid.
            let _ = libc::kill(-pgid, libc::SIGTERM);
            let _ = libc::kill(pgid, libc::SIGTERM);
            thread::sleep(Duration::from_millis(80));
            let _ = libc::kill(-pgid, libc::SIGKILL);
            let _ = libc::kill(pgid, libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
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
