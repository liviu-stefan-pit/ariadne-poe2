//! The local link: how `Ariadne --mcp` (started by an agent) reaches an Ariadne window that is
//! already open, so the agent drives that window and no second copy appears.
//!
//! An open window listens on a named pipe (Windows) or a Unix socket (elsewhere) that only the
//! same user can open. `--mcp` connects per request and sends the [`Request`] as one JSON line;
//! the window answers with one JSON line. No file or token is shared, so it also works when the
//! agent runs in a sandbox with its own view of the user's folders.
//!
//! `ARIADNE_AGENT_LINK` overrides the link's name (tests use their own, so they never touch the
//! user's window); `off` disables it.

use std::io;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio_util::sync::CancellationToken;

use super::{Bridge, Request};

const ENV: &str = "ARIADNE_AGENT_LINK";

/// Longer than the window's own answer timeout, so its message arrives first.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(25);

/// Where the link lives, or `None` when the environment switches it off.
pub fn name() -> Option<String> {
    let id = match std::env::var(ENV) {
        Ok(v) if v == "off" => return None,
        Ok(v) if !v.is_empty() => v,
        _ => std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_default(),
    };
    let id: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    Some(address(&id))
}

#[cfg(windows)]
pub fn address(id: &str) -> String {
    format!(r"\\.\pipe\ariadne-agent-{id}")
}

#[cfg(not(windows))]
pub fn address(id: &str) -> String {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("ariadne-agent-{id}.sock"))
        .to_string_lossy()
        .into_owned()
}

const TAKEN: &str = "Another Ariadne window already answers agents, so this one does not.";

#[cfg(windows)]
mod os {
    use std::io;

    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    pub struct Listener {
        name: String,
        next: NamedPipeServer,
    }

    impl Listener {
        pub fn bind(name: &str) -> Result<Self, String> {
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(name)
                .map_err(|e| match e.kind() {
                    io::ErrorKind::PermissionDenied => super::TAKEN.to_owned(),
                    _ => format!("The agent link did not start: {e}"),
                })?;
            Ok(Self {
                name: name.to_owned(),
                next,
            })
        }

        pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            self.next.connect().await?;
            let next = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&self.name)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }

    /// `None`: no window is listening.
    pub async fn connect(name: &str) -> Option<NamedPipeClient> {
        const PIPE_BUSY: i32 = 231;
        for _ in 0..50 {
            match ClientOptions::new().open(name) {
                Ok(c) => return Some(c),
                Err(e) if e.raw_os_error() == Some(PIPE_BUSY) => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                Err(_) => return None,
            }
        }
        None
    }
}

#[cfg(not(windows))]
mod os {
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use tokio::net::{UnixListener, UnixStream};

    pub struct Listener {
        path: String,
        inner: UnixListener,
    }

    impl Listener {
        pub fn bind(name: &str) -> Result<Self, String> {
            if std::os::unix::net::UnixStream::connect(name).is_ok() {
                return Err(super::TAKEN.to_owned());
            }
            // A socket file nobody answers on is left over from a crash.
            let _ = std::fs::remove_file(name);
            let inner = UnixListener::bind(name)
                .map_err(|e| format!("The agent link did not start: {e}"))?;
            let _ = std::fs::set_permissions(name, std::fs::Permissions::from_mode(0o600));
            Ok(Self {
                path: name.to_owned(),
                inner,
            })
        }

        pub async fn accept(&mut self) -> io::Result<UnixStream> {
            Ok(self.inner.accept().await?.0)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// `None`: no window is listening.
    pub async fn connect(name: &str) -> Option<UnixStream> {
        UnixStream::connect(name).await.ok()
    }
}

/// Window side: answer forwarded requests until `stop` is cancelled. `ready` gets the result of
/// claiming the link (it fails when another window already has it).
pub fn serve(
    bridge: Bridge,
    name: String,
    stop: CancellationToken,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    rt.block_on(async move {
        let mut listener = match os::Listener::bind(&name) {
            Ok(l) => l,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        loop {
            tokio::select! {
                _ = stop.cancelled() => break,
                r = listener.accept() => match r {
                    Ok(stream) => {
                        let (bridge, stop) = (bridge.clone(), stop.clone());
                        tokio::spawn(async move {
                            tokio::select! {
                                _ = stop.cancelled() => {}
                                _ = answer(stream, bridge) => {}
                            }
                        });
                    }
                    Err(e) => {
                        eprintln!("agent link: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                },
            }
        }
    });
}

/// One connection on the window side: a request per line in, an answer per line out.
async fn answer<S: AsyncRead + AsyncWrite>(stream: S, bridge: Bridge) {
    let (r, mut w) = tokio::io::split(stream);
    let mut lines = BufReader::new(r).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let reply: Result<Value, String> = match serde_json::from_str::<Request>(&line) {
            Ok(req) => bridge.call(req).await,
            Err(e) => Err(format!(
                "The open Ariadne window is a different version and did not understand the \
                 request ({e}). Close that window and try again."
            )),
        };
        let mut out = serde_json::to_string(&reply).unwrap_or_default();
        out.push('\n');
        if w.write_all(out.as_bytes()).await.is_err() {
            break;
        }
    }
}

/// `--mcp` side: run `req` in the Ariadne window that is already open. `None` when no window
/// is listening (the caller then opens its own).
pub async fn forward(req: &Request) -> Option<Result<Value, String>> {
    forward_to(&name()?, req).await
}

pub async fn forward_to(name: &str, req: &Request) -> Option<Result<Value, String>> {
    let stream = os::connect(name).await?;
    Some(match exchange(stream, req).await {
        Ok(r) => r,
        Err(e) => Err(format!(
            "The open Ariadne window stopped answering ({e}). Check the result with get_build, \
             then try again."
        )),
    })
}

async fn exchange<S: AsyncRead + AsyncWrite>(
    stream: S,
    req: &Request,
) -> io::Result<Result<Value, String>> {
    let (r, mut w) = tokio::io::split(stream);
    let mut line = serde_json::to_string(req).map_err(io::Error::other)?;
    line.push('\n');
    w.write_all(line.as_bytes()).await?;
    let mut answer = String::new();
    let n = tokio::time::timeout(ANSWER_TIMEOUT, BufReader::new(r).read_line(&mut answer))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no answer in 25 s"))??;
    if n == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the window closed",
        ));
    }
    serde_json::from_str(&answer).map_err(io::Error::other)
}
