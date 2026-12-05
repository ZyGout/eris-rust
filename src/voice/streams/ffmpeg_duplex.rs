//! `FFmpegDuplex`: an FFmpeg process whose stdin takes the input and whose stdout gives the
//! output (Eris's `FFmpegDuplex`). Rust has no event streams: the writer and reader halves are
//! the process's stdin and stdout, and the exit is reported by [`FfmpegDuplex::wait`].

use std::fmt;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::oneshot;

use crate::error::{Error, Result};

/// Options of an [`FfmpegDuplex`] (Eris passes the Node stream and spawn options).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FfmpegOptions {
    /// The buffering of the halves (default 0); kept for Eris's default, the pipes of the
    /// process buffer on their own.
    pub high_water_mark: Option<usize>,
}

/// How the process ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FfmpegExit {
    /// The exit code, when the process exited by itself.
    pub code: Option<i32>,
    /// The signal that ended the process (Unix).
    pub signal: Option<i32>,
    /// Whether the process was killed through [`FfmpegDuplex::kill`].
    pub killed: bool,
    /// What the process wrote to stderr.
    pub stderr: String,
}

struct Running {
    /// Which spawn of the duplex it is: an exit acts on its own process only.
    number: u64,
    kill: Option<oneshot::Sender<()>>,
    exited: bool,
}

/// An FFmpeg process with its input and output.
pub struct FfmpegDuplex {
    /// The program (`ffmpeg`, `avconv`, or a path).
    pub command: String,
    high_water_mark: usize,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    running: Arc<Mutex<Option<Running>>>,
    /// The exit of the running process, kept here while awaited, so a cancelled `wait` loses
    /// nothing.
    exit_rx: Option<oneshot::Receiver<FfmpegExit>>,
    exit: Option<FfmpegExit>,
    encoding: Option<String>,
}

impl fmt::Debug for FfmpegDuplex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FfmpegDuplex")
            .field("command", &self.command)
            .field("spawned", &self.spawned())
            .field("exit", &self.exit)
            .finish_non_exhaustive()
    }
}

/// Dropping the duplex kills its process: the task that waits for it owns the child, so the
/// child's own kill-on-drop would only apply once the process exits by itself.
impl Drop for FfmpegDuplex {
    fn drop(&mut self) {
        self.kill();
    }
}

impl FfmpegDuplex {
    /// A duplex for a program, not spawned yet: `kill` and `destroy` do nothing.
    pub fn new(command: impl Into<String>, options: &FfmpegOptions) -> Self {
        Self {
            command: command.into(),
            high_water_mark: options.high_water_mark.unwrap_or(0),
            stdin: None,
            stdout: None,
            running: Arc::new(Mutex::new(None)),
            exit_rx: None,
            exit: None,
            encoding: None,
        }
    }

    /// Creates the duplex and spawns the process in one call (Eris's static `FFmpegDuplex.spawn`).
    pub fn create(command: impl Into<String>, args: &[String], options: &FfmpegOptions) -> Result<Self> {
        let mut duplex = Self::new(command, options);
        duplex.spawn(args)?;
        Ok(duplex)
    }

    /// The buffering of the halves.
    pub fn high_water_mark(&self) -> usize {
        self.high_water_mark
    }

    /// Whether the process runs (spawned and not exited yet).
    pub fn spawned(&self) -> bool {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|r| !r.exited)
    }

    /// Starts the process with its arguments (Eris's `spawn`). A spawn failure (FFmpeg not found)
    /// is returned with its reason. The process is killed if the duplex is dropped. A duplex
    /// runs one process at a time: a spawn while the previous one runs, killed or not, until it
    /// exited, is refused (the halves and the exit of one duplex cannot belong to two processes).
    pub fn spawn(&mut self, args: &[String]) -> Result<&mut Self> {
        let previous = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|r| (r.number, r.exited));
        if previous.is_some_and(|(_, exited)| !exited) {
            return Err(Error::Voice(format!("{} is already running", self.command)));
        }
        let number = previous.map_or(1, |(n, _)| n + 1);
        let mut child = Command::new(&self.command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::Voice(format!("Failed to start {}: {e}", self.command)))?;
        self.stdin = child.stdin.take();
        self.stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let (kill_tx, kill_rx) = oneshot::channel::<()>();
        let (exit_tx, exit_rx) = oneshot::channel();
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = Some(Running {
            number,
            kill: Some(kill_tx),
            exited: false,
        });
        self.exit_rx = Some(exit_rx);
        self.exit = None;
        let running = Arc::clone(&self.running);
        tokio::spawn(async move {
            let collect = async {
                let mut buf = Vec::new();
                if let Some(e) = stderr.as_mut() {
                    let _ = e.read_to_end(&mut buf).await;
                }
                buf
            };
            let mut killed = false;
            let wait = async {
                tokio::select! {
                    status = child.wait() => status,
                    // A kill, or its sender gone with the duplex's state.
                    _ = kill_rx => {
                        killed = true;
                        let _ = child.start_kill();
                        child.wait().await
                    }
                }
            };
            let (status, stderr) = tokio::join!(wait, collect);
            let mut exit = FfmpegExit {
                killed,
                stderr: String::from_utf8_lossy(&stderr).into_owned(),
                ..FfmpegExit::default()
            };
            if let Ok(status) = status {
                exit.code = status.code();
                #[cfg(unix)]
                {
                    use std::os::unix::process::ExitStatusExt;
                    exit.signal = status.signal();
                }
            }
            // After the exit, kill and destroy do nothing.
            if let Some(r) = running
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_mut()
                .filter(|r| r.number == number)
            {
                r.kill = None;
                r.exited = true;
            }
            let _ = exit_tx.send(exit);
        });
        Ok(self)
    }

    /// Stops the process (Eris's `kill`): it is terminated at once (`SIGKILL` on Unix,
    /// `TerminateProcess` on Windows), where Eris sends `SIGTERM` and `SIGKILL` 2 seconds later
    /// (tokio's child offers no other signal; FFmpeg's output is discarded anyway). Does nothing
    /// before `spawn` or after the exit.
    pub fn kill(&mut self) {
        let kill = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .and_then(|r| r.kill.take());
        if let Some(kill) = kill {
            let _ = kill.send(());
        }
    }

    /// Same as [`FfmpegDuplex::kill`] (Eris's `destroy`).
    pub fn destroy(&mut self) {
        self.kill();
    }

    /// Does nothing (Eris's `noop`, what `kill` and `destroy` become after the exit); returns
    /// whether the process exited, from when killing it does nothing.
    pub fn noop(&self) -> bool {
        self.exit.is_some()
    }

    /// Writes input to the process (Eris's `write`). A failure (the process stopped reading) is
    /// ignored, as Eris ignores the errors of stdin. Before `spawn`, nothing is kept (Eris
    /// buffers it): spawn first.
    pub async fn write(&mut self, chunk: &[u8]) {
        if let Some(stdin) = &mut self.stdin
            && stdin.write_all(chunk).await.is_err()
        {
            self.stdin = None;
        }
    }

    /// Ends the input (Eris's `end`): closes stdin after writing the last chunk, if any.
    pub async fn end(&mut self, chunk: Option<&[u8]>) {
        if let Some(chunk) = chunk {
            self.write(chunk).await;
        }
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.shutdown().await;
        }
    }

    /// Reads output of the process (Eris's `read`); 0 at the end. A read error ends the output, as
    /// Eris ignores the errors of stdout.
    pub async fn read(&mut self, buf: &mut [u8]) -> usize {
        match &mut self.stdout {
            Some(stdout) => stdout.read(buf).await.unwrap_or(0),
            None => 0,
        }
    }

    /// Takes the reader half, to read the output elsewhere (Eris's `pipe`).
    pub fn take_reader(&mut self) -> Option<impl AsyncRead + Send + Unpin + use<>> {
        self.stdout.take()
    }

    /// Takes the writer half, to feed the input elsewhere.
    pub fn take_writer(&mut self) -> Option<impl AsyncWrite + Send + Unpin + use<>> {
        self.stdin.take()
    }

    /// Eris's `setEncoding`: the output stays bytes; the encoding is recorded for the reader to
    /// decode with ([`FfmpegDuplex::encoding`]).
    pub fn set_encoding(&mut self, encoding: &str) {
        self.encoding = Some(encoding.to_owned());
    }

    /// The encoding given to [`FfmpegDuplex::set_encoding`].
    pub fn encoding(&self) -> Option<&str> {
        self.encoding.as_deref()
    }

    /// Waits for the process to exit and reports it: `Ok` for an exit code of 0 or a kill, an
    /// error `Command failed: <stderr>` otherwise (Eris emits it as `error`, then `close`; the
    /// code, signal and `killed` it attaches to the error are in [`FfmpegDuplex::exit`]).
    pub async fn wait(&mut self) -> Result<()> {
        if self.exit.is_none() {
            let Some(rx) = self.exit_rx.as_mut() else {
                return Ok(());
            };
            // Awaited in place: if this future is dropped, the next wait still gets the exit.
            let exit = rx.await.ok();
            self.exit_rx = None;
            self.exit = exit;
        }
        match &self.exit {
            Some(exit) if !exit.killed && (exit.code != Some(0) || exit.signal.is_some()) => {
                Err(Error::Voice(format!("Command failed: {}", exit.stderr)))
            }
            _ => Ok(()),
        }
    }

    /// How the process ended, once [`FfmpegDuplex::wait`] returned.
    pub fn exit(&self) -> Option<&FfmpegExit> {
        self.exit.as_ref()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A command of the platform that copies stdin to stdout, and one that fails.
    pub(crate) fn cat() -> (String, Vec<String>) {
        if cfg!(windows) {
            (
                "powershell".into(),
                vec!["-NoProfile".into(), "-Command".into(), "$input | Write-Output".into()],
            )
        } else {
            ("cat".into(), vec![])
        }
    }

    fn failing() -> (String, Vec<String>) {
        if cfg!(windows) {
            ("cmd".into(), vec!["/C".into(), "echo boom 1>&2 & exit 3".into()])
        } else {
            ("sh".into(), vec!["-c".into(), "echo boom >&2; exit 3".into()])
        }
    }

    fn sleeper() -> (String, Vec<String>) {
        if cfg!(windows) {
            (
                "powershell".into(),
                vec!["-NoProfile".into(), "-Command".into(), "Start-Sleep 30".into()],
            )
        } else {
            ("sleep".into(), vec!["30".into()])
        }
    }

    // parity: FFmpegDuplex.constructor:high-water-mark-default, FFmpegDuplex.constructor:options-default, FFmpegDuplex.destroy:before-spawn, FFmpegDuplex.kill:before-spawn, FFmpegDuplex.noop:noop, FFmpegDuplex.[util.inspect.custom]:debug
    #[tokio::test]
    async fn before_spawn() {
        let mut d = FfmpegDuplex::new("ffmpeg", &FfmpegOptions::default());
        assert_eq!(d.high_water_mark(), 0);
        assert!(!d.spawned());
        d.kill();
        d.destroy();
        assert!(!d.noop(), "not exited");
        assert!(d.wait().await.is_ok());
        assert!(format!("{d:?}").starts_with("FfmpegDuplex { command: \"ffmpeg\", spawned: false"));
    }

    // parity: FFmpegDuplex.constructor:halves, FFmpegDuplex.constructor:event-delegation, FFmpegDuplex.write:writer, FFmpegDuplex.end:writer, FFmpegDuplex.read:reader, FFmpegDuplex.pipe:reader, FFmpegDuplex.setEncoding:reader, FFmpegDuplex.unpipe:reader, FFmpegDuplex.unpipe:no-kill, FFmpegDuplex.spawn:spawn, FFmpegDuplex.spawn:pipes, FFmpegDuplex.spawn:success, FFmpegDuplex.spawn:returns, FFmpegDuplex.spawn:options-default, FFmpegDuplex.spawn~2:create, FFmpegDuplex.spawn:cleanup
    #[tokio::test]
    async fn pipes_through_the_process() {
        let (cmd, args) = cat();
        let mut d = FfmpegDuplex::create(cmd, &args, &FfmpegOptions::default()).unwrap();
        assert!(d.spawned());
        d.set_encoding("utf8");
        assert_eq!(d.encoding(), Some("utf8"));
        d.write(b"hello ").await;
        d.end(Some(b"world\n")).await;
        let mut out = Vec::new();
        let mut buf = [0u8; 64];
        loop {
            let n = d.read(&mut buf).await;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&out).contains("hello world"));
        assert!(d.wait().await.is_ok());
        assert_eq!(d.exit().unwrap().code, Some(0));
        assert!(d.noop(), "exited");
        // After the exit, kill does nothing; taking the reader (unpiping) never kills.
        d.kill();
        assert!(d.take_reader().is_some());
        assert!(d.wait().await.is_ok());
    }

    // parity: FFmpegDuplex.spawn:stderr, FFmpegDuplex.spawn:failure, FFmpegDuplex.spawn:stdio-errors
    #[tokio::test]
    async fn failure() {
        let (cmd, args) = failing();
        let mut d = FfmpegDuplex::create(cmd, &args, &FfmpegOptions::default()).unwrap();
        // Writing to a process that does not read is ignored.
        d.write(&[0u8; 200_000]).await;
        let err = d.wait().await.unwrap_err();
        assert!(err.to_string().starts_with("Command failed: boom"), "{err}");
        let exit = d.exit().unwrap();
        assert_eq!((exit.code, exit.killed), (Some(3), false));
    }

    #[tokio::test]
    async fn a_cancelled_wait_loses_nothing_and_one_process_runs_at_a_time() {
        let (cmd, args) = sleeper();
        let mut d = FfmpegDuplex::create(cmd.clone(), &args, &FfmpegOptions::default()).unwrap();
        // A second spawn while the first runs is refused.
        assert!(d.spawn(&args).is_err());
        // A wait cut short keeps the exit for the next one.
        let cut = tokio::time::timeout(std::time::Duration::from_millis(50), d.wait()).await;
        assert!(cut.is_err(), "still running");
        d.kill();
        // Killed but not exited yet: still one process, so another spawn waits for its exit.
        assert!(d.spawn(&args).is_err());
        assert!(d.wait().await.is_ok());
        assert!(d.exit().unwrap().killed);
        assert!(!d.spawned(), "exited");
        // Once it exited, the duplex can run another process, whose exit is its own.
        let (fcmd, fargs) = failing();
        d.command = fcmd;
        d.spawn(&fargs).unwrap();
        assert!(
            d.wait()
                .await
                .unwrap_err()
                .to_string()
                .starts_with("Command failed: boom")
        );
        assert!(!d.exit().unwrap().killed);
    }

    // parity: FFmpegDuplex.spawn:killed, FFmpegDuplex.spawn:kill
    #[tokio::test]
    async fn kill() {
        let (cmd, args) = sleeper();
        let mut d = FfmpegDuplex::create(cmd, &args, &FfmpegOptions::default()).unwrap();
        d.kill();
        let started = std::time::Instant::now();
        assert!(d.wait().await.is_ok());
        assert!(started.elapsed().as_secs() < 10);
        assert!(d.exit().unwrap().killed);
    }

    // parity: FFmpegDuplex.spawn:kill
    #[tokio::test]
    async fn dropping_kills_the_process() {
        // The process waits for input that never comes: only a kill ends it.
        let (cmd, args) = cat();
        let mut d = FfmpegDuplex::create(cmd, &args, &FfmpegOptions::default()).unwrap();
        let _writer = d.take_writer().expect("stdin");
        let mut reader = d.take_reader().expect("stdout");
        drop(d);
        let mut buf = Vec::new();
        let read = tokio::time::timeout(std::time::Duration::from_secs(10), reader.read_to_end(&mut buf)).await;
        assert!(read.is_ok(), "the output ends: the process was killed");
    }

    // parity: FFmpegDuplex.spawn:spawn-error
    #[tokio::test]
    async fn spawn_error() {
        let err = FfmpegDuplex::create("eris-no-such-program", &[], &FfmpegOptions::default()).unwrap_err();
        assert!(
            err.to_string().starts_with("Failed to start eris-no-such-program: "),
            "{err}"
        );
    }
}
