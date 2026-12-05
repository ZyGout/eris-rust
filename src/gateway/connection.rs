//! The WebSocket of a shard (what Eris gets from the `ws` package): a task that connects, reads
//! the messages and writes the queued commands, and reports to its listener.
//!
//! A connection reports to its listener with its generation number. A shard ignores the reports
//! of a connection it already dropped, which is what Eris gets by removing its `message` and
//! `close` listeners before closing a socket.

use std::fmt;
use std::pin::Pin;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderName;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::error::{Error, GatewayError};
use crate::rest::HttpAgent;
use crate::rest::request_handler::tls_config;

/// The socket is connecting (`WebSocket.CONNECTING`).
pub const CONNECTING: u8 = 0;
/// The socket is open (`WebSocket.OPEN`).
pub const OPEN: u8 = 1;
/// The socket is closing (`WebSocket.CLOSING`).
pub const CLOSING: u8 = 2;
/// The socket is closed (`WebSocket.CLOSED`).
pub const CLOSED: u8 = 3;

/// The options of the gateway WebSocket (Eris's `ws` client option, which it passes to the `ws`
/// package): the ones that have a meaning for this client. Its `Debug` form shows the header
/// names only: their values can be credentials (a proxy's authorization).
#[derive(Clone, Default)]
pub struct WsOptions {
    /// Connection settings (the `agent` of `ws`): extra root certificates and connect timeout.
    pub agent: Option<HttpAgent>,
    /// How long the WebSocket handshake may take, in milliseconds (`handshakeTimeout`); no limit
    /// of its own when `None` (the shard's `connectionTimeout` still applies).
    pub handshake_timeout: Option<u64>,
    /// Extra headers of the handshake request (`headers`).
    pub headers: Vec<(String, String)>,
}

impl fmt::Debug for WsOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, _)| (name.as_str(), "[REDACTED]"))
            .collect();
        f.debug_struct("WsOptions")
            .field("agent", &self.agent)
            .field("handshake_timeout", &self.handshake_timeout)
            .field("headers", &headers)
            .finish()
    }
}

/// What a connection reports.
pub(crate) trait WsListener: Send + Sync + 'static {
    /// The handshake completed.
    fn on_open(&self, generation: u64);
    /// A message arrived (`binary` for a binary frame).
    fn on_message(&self, generation: u64, data: Vec<u8>, binary: bool);
    /// The socket failed.
    fn on_error(&self, generation: u64, error: Error);
    /// The socket closed, with the close code and reason (1006 and an empty reason when it
    /// closed without a close frame, 1005 for a close frame without code).
    fn on_close(&self, generation: u64, code: Option<u16>, reason: String);
}

enum Command {
    Send(String),
    /// Only the voice connections send binary messages.
    #[cfg_attr(not(feature = "voice"), allow(dead_code))]
    SendBinary(Vec<u8>),
    Close(u16, String),
    Terminate,
}

/// A handle on a connection (Eris's `this.ws`).
#[derive(Clone)]
pub(crate) struct WsHandle {
    /// The generation number the connection reports with.
    pub generation: u64,
    state: Arc<AtomicU8>,
    tx: mpsc::UnboundedSender<Command>,
}

impl std::fmt::Debug for WsHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebSocket")
            .field("ready_state", &self.ready_state())
            .finish()
    }
}

impl WsHandle {
    /// The state (`readyState`): [`CONNECTING`], [`OPEN`], [`CLOSING`] or [`CLOSED`].
    pub fn ready_state(&self) -> u8 {
        self.state.load(Ordering::SeqCst)
    }

    /// Sends a text message (ignored unless the socket is open).
    pub fn send(&self, text: String) {
        if self.ready_state() == OPEN {
            let _ = self.tx.send(Command::Send(text));
        }
    }

    /// Sends a binary message (ignored unless the socket is open).
    #[cfg_attr(not(feature = "voice"), allow(dead_code))]
    pub fn send_binary(&self, data: Vec<u8>) {
        if self.ready_state() == OPEN {
            let _ = self.tx.send(Command::SendBinary(data));
        }
    }

    /// Starts the closing handshake.
    pub fn close(&self, code: u16, reason: &str) {
        self.state.store(CLOSING, Ordering::SeqCst);
        let _ = self.tx.send(Command::Close(code, reason.to_string()));
    }

    /// Drops the connection at once.
    pub fn terminate(&self) {
        self.state.store(CLOSED, Ordering::SeqCst);
        let _ = self.tx.send(Command::Terminate);
    }

    /// A handle with no connection behind it, in a given state (tests).
    #[cfg(test)]
    pub(crate) fn detached(generation: u64, state: u8) -> (Self, mpsc::UnboundedReceiver<String>) {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(cmd) = rx.recv().await {
                match cmd {
                    Command::Send(text) => {
                        let _ = out_tx.send(text);
                    }
                    Command::SendBinary(data) => {
                        let _ = out_tx.send(format!("binary:{}", hex(&data)));
                    }
                    _ => {}
                }
            }
        });
        (
            Self {
                generation,
                state: Arc::new(AtomicU8::new(state)),
                tx,
            },
            out_rx,
        )
    }
}

/// The bytes in lower-case hexadecimal (the binary messages of a detached handle).
#[cfg(test)]
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Opens a connection to `url` and returns its handle at once; the connection reports to
/// `listener` from its own task.
pub(crate) fn open(url: String, options: WsOptions, generation: u64, listener: Weak<dyn WsListener>) -> WsHandle {
    let state = Arc::new(AtomicU8::new(CONNECTING));
    let (tx, rx) = mpsc::unbounded_channel();
    let task_state = Arc::clone(&state);
    tokio::spawn(run(url, options, generation, listener, task_state, rx));
    WsHandle { generation, state, tx }
}

fn report(listener: &Weak<dyn WsListener>, f: impl FnOnce(&dyn WsListener)) {
    if let Some(l) = listener.upgrade() {
        f(&*l);
    }
}

async fn run(
    url: String,
    options: WsOptions,
    generation: u64,
    listener: Weak<dyn WsListener>,
    state: Arc<AtomicU8>,
    mut rx: mpsc::UnboundedReceiver<Command>,
) {
    let handshake = async {
        match options.handshake_timeout {
            Some(ms) => match tokio::time::timeout(Duration::from_millis(ms), connect(&url, &options)).await {
                Ok(result) => result,
                Err(_) => Err(Error::Gateway(GatewayError::new("Opening handshake has timed out"))),
            },
            None => connect(&url, &options).await,
        }
    };
    // A close, a terminate or a dropped handle abandons the handshake at once, as `ws` aborts
    // its request when it is closed while connecting: the socket and the task end.
    let connected = tokio::select! {
        result = handshake => result,
        closed = abandoned(&mut rx) => {
            state.store(CLOSED, Ordering::SeqCst);
            // `ws` aborts the handshake with this error, which reaches the shard's error
            // listener (Eris keeps it on a socket it closes).
            if closed {
                let error = GatewayError::new("WebSocket was closed before the connection was established");
                report(&listener, |l| l.on_error(generation, Error::Gateway(error)));
            }
            report(&listener, |l| l.on_close(generation, Some(1006), String::new()));
            return;
        }
    };
    let mut socket = match connected {
        Ok(socket) => socket,
        Err(error) => {
            state.store(CLOSED, Ordering::SeqCst);
            report(&listener, |l| l.on_error(generation, error));
            report(&listener, |l| l.on_close(generation, Some(1006), String::new()));
            return;
        }
    };
    // A close or terminate queued during the handshake applies now.
    if state.load(Ordering::SeqCst) == CONNECTING {
        state.store(OPEN, Ordering::SeqCst);
        report(&listener, |l| l.on_open(generation));
    }
    let mut close_frame: Option<(u16, String)> = None;
    loop {
        tokio::select! {
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let data = text.as_str().as_bytes().to_vec();
                    report(&listener, |l| l.on_message(generation, data, false));
                }
                Some(Ok(Message::Binary(data))) => {
                    report(&listener, |l| l.on_message(generation, data.to_vec(), true));
                }
                Some(Ok(Message::Close(frame))) => {
                    state.store(CLOSING, Ordering::SeqCst);
                    close_frame = Some(frame.map_or((1005, String::new()), |f| (u16::from(f.code), f.reason.as_str().to_string())));
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    state.store(CLOSED, Ordering::SeqCst);
                    let (code, reason) = close_frame.take().unwrap_or((1006, String::new()));
                    if code == 1006 && reported_by_ws(&error) {
                        report(&listener, |l| l.on_error(generation, Error::Gateway(GatewayError::new(error.to_string()))));
                    }
                    report(&listener, |l| l.on_close(generation, Some(code), reason));
                    return;
                }
                None => {
                    state.store(CLOSED, Ordering::SeqCst);
                    let (code, reason) = close_frame.take().unwrap_or((1006, String::new()));
                    report(&listener, |l| l.on_close(generation, Some(code), reason));
                    return;
                }
            },
            command = rx.recv() => match command {
                // Eris sends without a callback: a failed send is not reported, the socket's close
                // follows.
                Some(Command::Send(text)) => {
                    let _ = socket.send(Message::Text(text.into())).await;
                }
                Some(Command::SendBinary(data)) => {
                    let _ = socket.send(Message::Binary(data.into())).await;
                }
                Some(Command::Close(code, reason)) => {
                    let frame = CloseFrame {
                        code: CloseCode::from(code),
                        reason: reason.clone().into(),
                    };
                    if close_frame.is_none() {
                        close_frame = Some((code, reason));
                    }
                    if socket.close(Some(frame)).await.is_err() {
                        state.store(CLOSED, Ordering::SeqCst);
                        let (code, reason) = close_frame.take().unwrap_or((1006, String::new()));
                        report(&listener, |l| l.on_close(generation, Some(code), reason));
                        return;
                    }
                }
                Some(Command::Terminate) | None => {
                    state.store(CLOSED, Ordering::SeqCst);
                    report(&listener, |l| l.on_close(generation, Some(1006), String::new()));
                    return;
                }
            },
        }
    }
}

/// Resolves once the handle asks to close or terminate, or is dropped (nothing can be sent
/// before the socket is open).
/// Waits until the handshake is abandoned: `true` for a close or a terminate, `false` when the
/// handle is dropped.
async fn abandoned(rx: &mut mpsc::UnboundedReceiver<Command>) -> bool {
    loop {
        match rx.recv().await {
            Some(Command::Send(_) | Command::SendBinary(_)) => {}
            Some(Command::Close(..) | Command::Terminate) => return true,
            None => return false,
        }
    }
}

/// Whether `ws` reports this stream error as an `error` event. After the handshake it does not
/// for a socket error or an end of stream without a close frame: it only destroys the socket and
/// closes with 1006 (the shard then reports "Connection reset by peer"). It does for an invalid
/// frame.
fn reported_by_ws(error: &tokio_tungstenite::tungstenite::Error) -> bool {
    use tokio_tungstenite::tungstenite::Error as E;
    use tokio_tungstenite::tungstenite::error::ProtocolError;
    !matches!(
        error,
        E::Io(_) | E::ConnectionClosed | E::AlreadyClosed | E::Protocol(ProtocolError::ResetWithoutClosingHandshake)
    )
}

type Socket = tokio_tungstenite::WebSocketStream<Stream>;

/// The URL with a `/` path when it has none (`wss://host?v=10`, the form of Discord's resume URL),
/// as Node's `ws` sends it.
pub(crate) fn with_root_path(url: &str) -> String {
    let Some(start) = url.find("://").map(|i| i + 3) else {
        return url.to_string();
    };
    match url[start..].find(['/', '?', '#']).map(|i| start + i) {
        None => format!("{url}/"),
        Some(at) if url.as_bytes()[at] != b'/' => format!("{}/{}", &url[..at], &url[at..]),
        Some(_) => url.to_string(),
    }
}

async fn connect(url: &str, options: &WsOptions) -> Result<Socket, Error> {
    let url = with_root_path(url);
    let url = url.as_str();
    let mut request = url
        .into_client_request()
        .map_err(|e| Error::Gateway(GatewayError::new(format!("Invalid gateway URL {url}: {e}"))))?;
    for (name, value) in &options.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name.as_str()), value.parse()) {
            request.headers_mut().insert(name, value);
        }
    }
    let uri = request.uri().clone();
    let secure = match uri.scheme_str() {
        Some("wss") => true,
        Some("ws") => false,
        other => {
            return Err(Error::Gateway(GatewayError::new(format!(
                "Unsupported gateway URL scheme {}",
                other.unwrap_or("")
            ))));
        }
    };
    let host = uri
        .host()
        .unwrap_or("")
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let tcp = TcpStream::connect((host.as_str(), port));
    let tcp = match options.agent.as_ref().and_then(|a| a.timeout) {
        Some(ms) => tokio::time::timeout(Duration::from_millis(ms), tcp)
            .await
            .map_err(|_| Error::Gateway(GatewayError::new("Connection timeout")))??,
        None => tcp.await?,
    };
    let _ = tcp.set_nodelay(true);
    let stream = if secure {
        let connector = tokio_rustls::TlsConnector::from(tls_config(options.agent.as_ref()));
        let name = rustls::pki_types::ServerName::try_from(host.clone())
            .map_err(|e| Error::Gateway(GatewayError::new(format!("Invalid gateway host {host}: {e}"))))?;
        Stream::Tls(Box::new(connector.connect(name, tcp).await?))
    } else {
        Stream::Plain(tcp)
    };
    let (socket, _) = tokio_tungstenite::client_async(request, stream)
        .await
        .map_err(|e| Error::Gateway(GatewayError::new(e.to_string())))?;
    Ok(socket)
}

/// A TCP stream, with TLS or without.
enum Stream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}
