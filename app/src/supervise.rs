//! Confined child processes (ADR-009 D9.1, D9.2; ADR-007 D7.10).
//!
//! A child starts with an empty environment and only its three pipes (every
//! other inherited descriptor is marked close-on-exec before exec), under
//! `RLIMIT_NOFILE` and `RLIMIT_CORE` from its `Confinement` and nothing else
//! (no `RLIMIT_NPROC`, no `RLIMIT_AS`). Its resident set is sampled every
//! 100 ms; crossing the RSS line, the deadline or an output bound kills it.
//! A kill is never a partial value: the caller receives `Killed`, not output.
use std::{process::ExitStatus, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, Command},
    task::JoinHandle,
};

const MIB: usize = 1024 * 1024;
/// The guest's 128 MiB output cap plus its JSON document envelope.
pub const STDOUT_LIMIT_BYTES: usize = 129 * MIB;
/// One report line is a few hundred bytes; anything near this is a fault.
pub const STDERR_LIMIT_BYTES: usize = MIB;
pub const RSS_SAMPLE_INTERVAL: Duration = Duration::from_millis(100);

pub struct Confinement {
    pub rss_limit_bytes: u64,
    pub deadline: Duration,
    pub nofile: u64,
    pub core: u64,
}

#[derive(Debug)]
pub struct ConfinedOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub peak_rss_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Killed {
    /// The deadline passed; the child was killed.
    Deadline,
    /// The RSS line or an output bound was crossed (which one, APP-219); the
    /// child was killed.
    ResourceLimit(Bound),
    /// The child could not start, or ended on a signal that was not ours.
    Crashed,
    /// Reading the caller's input failed; the child was killed so an input
    /// stream that errors never completes. A stream that ends early without
    /// an error looks complete here: callers bind the result to the expected
    /// digest and length (`imports::sandbox::ExpectedInput`).
    InputFailed,
}

/// The bound a [`Killed::ResourceLimit`] crossed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// The resident set passed the confinement's RSS line.
    Rss,
    /// stdout or stderr passed its byte bound.
    Output,
}
impl Killed {
    /// APP-219: the `reason` of a kill the supervisor decided (`rss`,
    /// `deadline` or `output`); `None` when the child crashed or the
    /// caller's input failed.
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::Deadline => Some("deadline"),
            Self::ResourceLimit(Bound::Rss) => Some("rss"),
            Self::ResourceLimit(Bound::Output) => Some("output"),
            Self::Crashed | Self::InputFailed => None,
        }
    }
}

enum Input {
    Complete,
    ChildClosed,
    ReadFailed,
}

async fn feed(mut input: impl AsyncRead + Unpin, mut pipe: ChildStdin) -> Input {
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = match input.read(&mut buffer).await {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => return Input::ReadFailed,
        };
        if pipe.write_all(&buffer[..n]).await.is_err() {
            return Input::ChildClosed;
        }
    }
    // Closing the pipe is the child's EOF.
    match pipe.shutdown().await {
        Ok(()) => Input::Complete,
        Err(_) => Input::ChildClosed,
    }
}

async fn drain(mut pipe: impl AsyncRead + Unpin, limit: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match pipe.read(&mut buffer).await {
            Ok(0) => return Some(bytes),
            Ok(n) if bytes.len() + n <= limit => bytes.extend_from_slice(&buffer[..n]),
            _ => return None,
        }
    }
}

#[cfg(target_os = "linux")]
fn rss_bytes(pid: u32) -> Option<u64> {
    let statm = std::fs::read_to_string(format!("/proc/{pid}/statm")).ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: sysconf reads a constant system value.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    u64::try_from(page).ok().map(|page| pages * page)
}

#[cfg(target_os = "macos")]
fn rss_bytes(pid: u32) -> Option<u64> {
    // SAFETY: proc_taskinfo is plain data; proc_pidinfo writes at most `size`
    // bytes into it and reports how many it wrote.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    let written = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    (written == size).then_some(info.pti_resident_size)
}

/// Mark every descriptor above stderr close-on-exec, so the child keeps only
/// its three pipes whatever the parent holds without `FD_CLOEXEC`. Marking
/// instead of closing leaves std's exec-error pipe (already close-on-exec)
/// working. Called only between fork and exec.
#[cfg(target_os = "linux")]
fn cloexec_inherited() -> std::io::Result<()> {
    // SAFETY: close_range only changes descriptor flags (Linux 5.11+).
    let marked = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3 as libc::c_uint,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    if marked == 0 {
        return Ok(());
    }
    // Older kernels: every descriptor the current soft limit allows.
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes one rlimit.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    cloexec_below(limit.rlim_cur.min(1 << 20) as libc::c_int)
}

#[cfg(not(target_os = "linux"))]
fn cloexec_inherited() -> std::io::Result<()> {
    // SAFETY: getdtablesize reads the descriptor table size, which bounds
    // every open descriptor even when RLIMIT_NOFILE is unlimited.
    cloexec_below(unsafe { libc::getdtablesize() })
}

fn cloexec_below(top: libc::c_int) -> std::io::Result<()> {
    for fd in 3..top {
        // SAFETY: F_GETFD/F_SETFD on a descriptor number; EBADF (not open)
        // is the common case and is skipped.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0
                && flags & libc::FD_CLOEXEC == 0
                && libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

async fn kill(child: &mut Child) {
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// Run `command` confined, streaming `stdin` to it, and return its exit
/// status and bounded output; any kill returns `Killed` and no output.
pub async fn run_confined(
    command: Command,
    stdin: impl AsyncRead + Unpin + Send + 'static,
    confinement: &Confinement,
) -> Result<ConfinedOutput, Killed> {
    match confined(command, stdin, confinement, std::future::pending()).await {
        Ok(output) => Ok(output),
        Err(Ended::Killed(killed)) => Err(killed),
        // A pending cancellation never completes.
        Err(Ended::Cancelled) => Err(Killed::Crashed),
    }
}

/// APP-024: [`run_confined`] that the caller can cancel. When `cancel`
/// completes while the child runs, the child is killed **and reaped** before
/// this returns `None`, so a caller that removes the child's scratch or frees
/// its slot afterwards never races a live child. A cancellation that arrives
/// after the child has exited changes nothing: its bounded output is
/// returned as usual and the caller discards it.
pub async fn run_confined_until(
    command: Command,
    stdin: impl AsyncRead + Unpin + Send + 'static,
    confinement: &Confinement,
    cancel: impl std::future::Future<Output = ()>,
) -> Option<Result<ConfinedOutput, Killed>> {
    match confined(command, stdin, confinement, cancel).await {
        Ok(output) => Some(Ok(output)),
        Err(Ended::Killed(killed)) => Some(Err(killed)),
        Err(Ended::Cancelled) => None,
    }
}

/// Aborts its tasks when dropped.
struct AbortOnDrop<const N: usize>([tokio::task::AbortHandle; N]);
impl<const N: usize> Drop for AbortOnDrop<N> {
    fn drop(&mut self) {
        for handle in &self.0 {
            handle.abort();
        }
    }
}

/// How a confined run ended without output.
enum Ended {
    Killed(Killed),
    /// The caller cancelled; the child was killed and reaped.
    Cancelled,
}
impl From<Killed> for Ended {
    fn from(killed: Killed) -> Self {
        Self::Killed(killed)
    }
}

async fn confined(
    mut command: Command,
    stdin: impl AsyncRead + Unpin + Send + 'static,
    confinement: &Confinement,
    cancel: impl std::future::Future<Output = ()>,
) -> Result<ConfinedOutput, Ended> {
    let mut cancel = std::pin::pin!(cancel);
    let (nofile, core) = (confinement.nofile, confinement.core);
    command
        .env_clear()
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    // SAFETY: runs in the forked child before exec; close_range, fcntl,
    // getdtablesize and setrlimit are plain system calls and touch no memory
    // shared with the parent.
    unsafe {
        command.pre_exec(move || {
            // Before RLIMIT_NOFILE drops: a descriptor numbered above the new
            // limit still exists and must not cross exec either.
            cloexec_inherited()?;
            for (resource, value) in [(libc::RLIMIT_NOFILE, nofile), (libc::RLIMIT_CORE, core)] {
                let limit = libc::rlimit {
                    rlim_cur: value as libc::rlim_t,
                    rlim_max: value as libc::rlim_t,
                };
                if libc::setrlimit(resource, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let deadline = tokio::time::Instant::now() + confinement.deadline;
    let mut child = command.spawn().map_err(|_| Killed::Crashed)?;
    let pid = child.id().ok_or(Killed::Crashed)?;
    let mut writer: JoinHandle<Input> =
        tokio::spawn(feed(stdin, child.stdin.take().ok_or(Killed::Crashed)?));
    let mut stdout: JoinHandle<Option<Vec<u8>>> = tokio::spawn(drain(
        child.stdout.take().ok_or(Killed::Crashed)?,
        STDOUT_LIMIT_BYTES,
    ));
    let mut stderr: JoinHandle<Option<Vec<u8>>> = tokio::spawn(drain(
        child.stderr.take().ok_or(Killed::Crashed)?,
        STDERR_LIMIT_BYTES,
    ));
    // APP-024 review: on every early return (cancelled, killed, deadline) the
    // feeding and draining tasks end with this call instead of lingering on
    // a pipe a descendant still holds open. A finished task is unaffected.
    let _helpers = AbortOnDrop([
        writer.abort_handle(),
        stdout.abort_handle(),
        stderr.abort_handle(),
    ]);
    let (mut out, mut err, mut fed) = (None, None, None);
    let mut ticker = tokio::time::interval(RSS_SAMPLE_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut peak_rss_bytes = 0u64;
    let status = loop {
        tokio::select! {
            status = child.wait() => break status.map_err(|_| Killed::Crashed)?,
            () = &mut cancel => {
                kill(&mut child).await;
                return Err(Ended::Cancelled);
            }
            _ = ticker.tick() => {
                if let Some(rss) = rss_bytes(pid) {
                    peak_rss_bytes = peak_rss_bytes.max(rss);
                    if rss > confinement.rss_limit_bytes {
                        kill(&mut child).await;
                        return Err(Ended::Killed(Killed::ResourceLimit(Bound::Rss)));
                    }
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                kill(&mut child).await;
                return Err(Ended::Killed(Killed::Deadline));
            }
            result = &mut writer, if fed.is_none() => {
                let input = result.unwrap_or(Input::ReadFailed);
                if matches!(input, Input::ReadFailed) {
                    kill(&mut child).await;
                    return Err(Ended::Killed(Killed::InputFailed));
                }
                fed = Some(input);
            }
            result = &mut stdout, if out.is_none() => match result.ok().flatten() {
                Some(bytes) => out = Some(bytes),
                None => {
                    kill(&mut child).await;
                    return Err(Ended::Killed(Killed::ResourceLimit(Bound::Output)));
                }
            },
            result = &mut stderr, if err.is_none() => match result.ok().flatten() {
                Some(bytes) => err = Some(bytes),
                None => {
                    kill(&mut child).await;
                    return Err(Ended::Killed(Killed::ResourceLimit(Bound::Output)));
                }
            },
        }
    };
    // The child is gone. Its input reached EOF (so the writer has finished)
    // or the child stopped reading early; an unfinished writer can only be
    // waiting on the caller's input and is abandoned.
    if fed.is_none() {
        if writer.is_finished() {
            if matches!(writer.await, Ok(Input::ReadFailed) | Err(_)) {
                return Err(Ended::Killed(Killed::InputFailed));
            }
        } else {
            writer.abort();
        }
    }
    // A descendant holding a pipe open cannot extend the deadline.
    let rest = async {
        let out = match out {
            Some(bytes) => Some(bytes),
            None => stdout.await.ok().flatten(),
        };
        let err = match err {
            Some(bytes) => Some(bytes),
            None => stderr.await.ok().flatten(),
        };
        (out, err)
    };
    // A caller that cancels meanwhile is not held for that drain either: the
    // slot and scratch it owns are freed now, not at the deadline.
    let (out, err) = tokio::select! {
        drained = tokio::time::timeout_at(deadline, rest) => drained.map_err(|_| Killed::Deadline)?,
        () = &mut cancel => return Err(Ended::Cancelled),
    };
    let (Some(stdout), Some(stderr)) = (out, err) else {
        return Err(Ended::Killed(Killed::ResourceLimit(Bound::Output)));
    };
    if status.code().is_none() {
        return Err(Ended::Killed(Killed::Crashed));
    }
    Ok(ConfinedOutput {
        status,
        stdout,
        stderr,
        peak_rss_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tokio::process::Command;

    const MIB: u64 = 1024 * 1024;

    fn confinement(rss_limit_bytes: u64, deadline: Duration) -> Confinement {
        Confinement {
            rss_limit_bytes,
            deadline,
            nofile: 64,
            core: 0,
        }
    }
    fn empty() -> &'static [u8] {
        b""
    }

    #[tokio::test]
    async fn killed_at_rss_line_reports_resource_limit() {
        // Perl holds a 256 MiB string resident until it is killed.
        let mut command = Command::new("/usr/bin/perl");
        command.args(["-e", "my $x = 'a' x (256 * 1024 * 1024); sleep 30;"]);
        let started = Instant::now();
        let outcome = run_confined(
            command,
            empty(),
            &confinement(64 * MIB, Duration::from_secs(20)),
        )
        .await;
        let killed = outcome.unwrap_err();
        assert_eq!(killed, Killed::ResourceLimit(Bound::Rss));
        assert_eq!(killed.reason(), Some("rss"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// APP-024: a cancelled child is killed and reaped before the call
    /// returns `None`; a cancellation after it exited changes nothing.
    #[tokio::test]
    async fn a_cancelled_child_is_killed_and_reaped_before_returning() {
        let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
        let mut command = Command::new("/bin/sleep");
        command.arg("30");
        let watcher = tokio::spawn(async move {
            let outcome = run_confined_until(
                command,
                empty(),
                &confinement(64 * MIB, Duration::from_secs(20)),
                async {
                    let _ = cancelled.await;
                },
            )
            .await;
            outcome.is_none()
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        let started = Instant::now();
        drop(cancel);
        assert!(watcher.await.unwrap(), "cancelled, not an outcome");
        assert!(started.elapsed() < Duration::from_secs(2));
        // Finished before cancellation: the output is returned as usual.
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "printf done"]);
        let outcome = run_confined_until(
            command,
            empty(),
            &confinement(64 * MIB, Duration::from_secs(20)),
            tokio::time::sleep(Duration::from_secs(5)),
        )
        .await;
        assert_eq!(outcome.unwrap().unwrap().stdout, b"done");
    }

    /// APP-024 review: a child that exited while a descendant still holds
    /// its stdout open leaves only the post-exit drain; a cancellation then
    /// ends the call at once instead of at the confinement deadline.
    #[tokio::test]
    async fn a_cancellation_during_the_post_exit_drain_returns_at_once() {
        let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
        let mut command = Command::new("/bin/sh");
        // The background sleep inherits stdout and outlives its parent.
        command.args(["-c", "sleep 3 & exit 0"]);
        let watcher = tokio::spawn(async move {
            run_confined_until(
                command,
                empty(),
                &confinement(64 * MIB, Duration::from_secs(20)),
                async {
                    let _ = cancelled.await;
                },
            )
            .await
            .is_none()
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!watcher.is_finished(), "held by the descendant's pipe");
        let started = Instant::now();
        drop(cancel);
        assert!(watcher.await.unwrap(), "cancelled, not an outcome");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn killed_at_deadline_reports_deadline() {
        let mut command = Command::new("/bin/sleep");
        command.arg("30");
        let started = Instant::now();
        let outcome = run_confined(
            command,
            empty(),
            &confinement(512 * MIB, Duration::from_millis(300)),
        )
        .await;
        assert_eq!(outcome.unwrap_err(), Killed::Deadline);
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    }

    #[tokio::test]
    async fn child_environment_is_empty() {
        let mut command = Command::new("/usr/bin/env");
        // Even a variable the caller set explicitly does not reach the child.
        command.env("GENUI_SECRET_PROBE", "must-not-leak");
        let output = run_confined(
            command,
            empty(),
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await
        .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    }

    #[tokio::test]
    async fn child_limits_are_nofile_and_core_only_from_confinement() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "ulimit -n; ulimit -c"]);
        let output = run_confined(
            command,
            empty(),
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "64\n0\n");
    }

    #[tokio::test]
    async fn child_inherits_only_its_three_pipes() {
        // A descriptor this process holds without FD_CLOEXEC, numbered above
        // the child's RLIMIT_NOFILE of 64, must not reach the child.
        const LEAKED: libc::c_int = 213;
        // SAFETY: plain descriptor calls on a number this test checks is free
        // and then owns until the end of the test.
        unsafe {
            assert_eq!(
                libc::fcntl(LEAKED, libc::F_GETFD),
                -1,
                "fd {LEAKED} is free"
            );
            let fd = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY);
            assert!(fd >= 0);
            assert_eq!(libc::dup2(fd, LEAKED), LEAKED);
            libc::close(fd);
            assert_eq!(libc::fcntl(LEAKED, libc::F_GETFD) & libc::FD_CLOEXEC, 0);
        }
        // The shell itself opens nothing while it tests each descriptor
        // (/dev/fd is /proc/self/fd on Linux), unlike `ls` on its directory.
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "n=0; while [ $n -lt 256 ]; do [ -e /dev/fd/$n ] && echo $n; n=$((n+1)); done",
        ]);
        let output = run_confined(
            command,
            empty(),
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await;
        // SAFETY: closes the descriptor this test opened.
        unsafe { libc::close(LEAKED) };
        let output = output.unwrap();
        let open: std::collections::BTreeSet<i32> = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .map(|fd| fd.parse().unwrap())
            .collect();
        assert!(
            !open.contains(&LEAKED),
            "leaked fd reached the child: {open:?}"
        );
        assert_eq!(
            open,
            [0, 1, 2].into_iter().collect(),
            "only the three pipes"
        );
    }

    #[tokio::test]
    async fn stdin_streams_to_the_child_and_stdout_returns() {
        let input: Vec<u8> = (0..3 * MIB as usize).map(|i| (i % 251) as u8).collect();
        let output = run_confined(
            Command::new("/bin/cat"),
            std::io::Cursor::new(input.clone()),
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, input);
        assert!(output.peak_rss_bytes > 0);
    }

    #[tokio::test]
    async fn child_that_stops_reading_early_is_not_a_failure() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exec 0<&-; echo done"]);
        let output = run_confined(
            command,
            std::io::Cursor::new(vec![0u8; 8 * MIB as usize]),
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"done\n");
    }

    struct FailingInput;
    impl AsyncRead for FailingInput {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            _: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Err(std::io::ErrorKind::ConnectionReset.into()))
        }
    }

    #[tokio::test]
    async fn input_read_failure_kills_and_never_completes() {
        // `cat` would happily exit 0 on the truncated stream it saw.
        let input = std::io::Cursor::new(b"a,b\n1,2\n".to_vec()).chain(FailingInput);
        let outcome = run_confined(
            Command::new("/bin/cat"),
            input,
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await;
        assert_eq!(outcome.unwrap_err(), Killed::InputFailed);
    }

    #[tokio::test]
    async fn signal_exit_reports_crashed() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "kill -SEGV $$"]);
        let outcome = run_confined(
            command,
            empty(),
            &confinement(512 * MIB, Duration::from_secs(10)),
        )
        .await;
        assert_eq!(outcome.unwrap_err(), Killed::Crashed);
    }

    #[tokio::test]
    async fn stderr_beyond_its_bound_is_a_resource_limit() {
        let mut command = Command::new("/usr/bin/perl");
        command.args(["-e", "print STDERR 'x' x (2 * 1024 * 1024); sleep 30;"]);
        let outcome = run_confined(
            command,
            empty(),
            &confinement(512 * MIB, Duration::from_secs(20)),
        )
        .await;
        let killed = outcome.unwrap_err();
        assert_eq!(killed, Killed::ResourceLimit(Bound::Output));
        assert_eq!(killed.reason(), Some("output"));
        assert_eq!(Killed::Deadline.reason(), Some("deadline"));
        assert_eq!(Killed::Crashed.reason(), None);
        assert_eq!(Killed::InputFailed.reason(), None);
    }
}
