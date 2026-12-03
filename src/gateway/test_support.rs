//! Helpers of the gateway tests: a mock gateway WebSocket server, a shard driven without
//! socket, and event collectors.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use crate::client::{Client, ClientOptions};
use crate::events::{Event, ShardEvent};
use crate::gateway::Shard;
use crate::gateway::connection::{OPEN, WsHandle};

/// What a test tells a mock gateway connection to do.
pub(crate) enum MockAction {
    /// Sends a text frame.
    Send(String),
    /// Sends a binary frame.
    #[cfg_attr(not(any(feature = "compression", feature = "voice")), allow(dead_code))]
    Binary(Vec<u8>),
    /// Starts the closing handshake with a code and reason.
    Close(u16, String),
    /// Drops the TCP connection without close frame.
    Drop,
}

/// A connection accepted by a [`MockGateway`].
pub(crate) struct MockSocket {
    /// Text frames received from the client, parsed as JSON.
    pub incoming: mpsc::UnboundedReceiver<Value>,
    /// The close frame received from the client (code and reason), once received.
    pub closed: oneshot::Receiver<Option<(u16, String)>>,
    /// The path and query of the handshake request.
    pub path: String,
    /// The headers of the handshake request.
    pub headers: Vec<(String, String)>,
    actions: mpsc::UnboundedSender<MockAction>,
}

impl MockSocket {
    /// Sends a JSON packet.
    pub fn send(&self, packet: Value) {
        let _ = self.actions.send(MockAction::Send(packet.to_string()));
    }

    /// Sends another action.
    pub fn act(&self, action: MockAction) {
        let _ = self.actions.send(action);
    }

    /// The next packet the client sent (fails after 5 seconds).
    pub async fn recv(&mut self) -> Value {
        tokio::time::timeout(Duration::from_secs(5), self.incoming.recv())
            .await
            .expect("a packet within 5 s")
            .expect("the connection is open")
    }

    /// The next packet of an opcode, skipping the others (heartbeats...).
    pub async fn recv_op(&mut self, op: u64) -> Value {
        loop {
            let packet = self.recv().await;
            if packet["op"] == op {
                return packet;
            }
        }
    }

    /// The close frame of the client (fails after 5 seconds).
    pub async fn close_frame(&mut self) -> Option<(u16, String)> {
        tokio::time::timeout(Duration::from_secs(5), &mut self.closed)
            .await
            .expect("a close frame within 5 s")
            .unwrap_or(None)
    }
}

/// A local WebSocket server playing the Discord gateway: each accepted connection is handed to
/// the test as a [`MockSocket`].
pub(crate) struct MockGateway {
    port: u16,
    sockets: tokio::sync::Mutex<mpsc::UnboundedReceiver<MockSocket>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockGateway {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(stream: tokio::net::TcpStream, sockets: mpsc::UnboundedSender<MockSocket>) {
    let request = Arc::new(Mutex::new((String::new(), Vec::new())));
    let seen = Arc::clone(&request);
    let callback = move |req: &Request, res: Response| {
        let headers = req
            .headers()
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        let path = req.uri().path_and_query().map(|p| p.to_string()).unwrap_or_default();
        *seen.lock().unwrap() = (path, headers);
        Ok(res)
    };
    let Ok(ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
        return;
    };
    let (path, headers) = request.lock().unwrap().clone();
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (act_tx, mut act_rx) = mpsc::unbounded_channel();
    let (closed_tx, closed_rx) = oneshot::channel();
    let _ = sockets.send(MockSocket {
        incoming: in_rx,
        closed: closed_rx,
        path,
        headers,
        actions: act_tx,
    });
    let (mut sink, mut stream) = ws.split();
    let mut closed_tx = Some(closed_tx);
    loop {
        tokio::select! {
            message = stream.next() => match message {
                Some(Ok(Message::Text(t))) => {
                    if let Ok(v) = serde_json::from_str::<Value>(t.as_str()) {
                        let _ = in_tx.send(v);
                    }
                }
                Some(Ok(Message::Binary(b))) => {
                    // Binary messages (the DAVE opcodes of the voice gateway) arrive as their hex.
                    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
                    let _ = in_tx.send(json!({ "binary": hex }));
                }
                Some(Ok(Message::Close(frame))) => {
                    if let Some(tx) = closed_tx.take() {
                        let _ = tx.send(frame.map(|f| (u16::from(f.code), f.reason.as_str().to_string())));
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            },
            action = act_rx.recv() => match action {
                Some(MockAction::Send(text)) => {
                    let _ = sink.send(Message::Text(text.into())).await;
                }
                Some(MockAction::Binary(data)) => {
                    let _ = sink.send(Message::Binary(data.into())).await;
                }
                Some(MockAction::Close(code, reason)) => {
                    let frame = tokio_tungstenite::tungstenite::protocol::CloseFrame {
                        code: code.into(),
                        reason: reason.into(),
                    };
                    let _ = sink.send(Message::Close(Some(frame))).await;
                }
                Some(MockAction::Drop) | None => break,
            },
        }
    }
}

impl MockGateway {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let (socket_tx, socket_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, socket_tx.clone()));
            }
        });
        Self {
            port,
            sockets: tokio::sync::Mutex::new(socket_rx),
            task,
        }
    }

    /// The gateway URL of this server, as `Client::connect` builds it.
    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}/?v=10&encoding=json", self.port)
    }

    /// The port the server listens on.
    #[cfg_attr(not(feature = "voice"), allow(dead_code))]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The next connection (fails after 5 seconds).
    pub async fn accept(&self) -> MockSocket {
        tokio::time::timeout(Duration::from_secs(5), self.sockets.lock().await.recv())
            .await
            .expect("a connection within 5 s")
            .expect("the server runs")
    }
}

/// Every item received so far.
pub(crate) fn drain<T>(rx: &mut mpsc::UnboundedReceiver<T>) -> Vec<T> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.push(e);
    }
    out
}

/// The next item that `f` selects, waiting up to 5 seconds.
pub(crate) async fn wait_for<T, R>(rx: &mut mpsc::UnboundedReceiver<T>, mut f: impl FnMut(&T) -> Option<R>) -> R {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let e = rx.recv().await.expect("the sender is alive");
            if let Some(r) = f(&e) {
                return r;
            }
        }
    })
    .await
    .expect("the event within 5 s")
}

/// A client with options, a shard 0 registered in its shard manager, and its event stream.
pub(crate) fn test_shard_with(options: ClientOptions) -> (Client, Shard, mpsc::UnboundedReceiver<Arc<Event>>) {
    let client = Client::new("Bot test-token", options).expect("valid options");
    let events = client.subscribe();
    let shard = (*client.shards().add(Shard::new(0, &client), false)).clone();
    (client, shard, events)
}

/// A client with the default options, its shard 0 and its event stream.
pub(crate) fn test_shard() -> (Client, Shard, mpsc::UnboundedReceiver<Arc<Event>>) {
    test_shard_with(ClientOptions::default())
}

/// Gives the shard an open socket that records what it sends, without network.
pub(crate) fn attach(shard: &Shard) -> mpsc::UnboundedReceiver<String> {
    let generation = {
        let mut state = shard.inner.state.lock().unwrap();
        state.generation += 1;
        state.generation
    };
    let (handle, sent) = WsHandle::detached(generation, OPEN);
    *shard.inner.ws.lock().unwrap() = Some(handle);
    sent
}

/// The packets sent so far through a socket of [`attach`], parsed.
pub(crate) fn sent(rx: &mut mpsc::UnboundedReceiver<String>) -> Vec<Value> {
    drain(rx)
        .into_iter()
        .map(|s| serde_json::from_str(&s).expect("JSON"))
        .collect()
}

/// Lets spawned tasks run.
pub(crate) async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

/// Makes the client know its bot user (READY's user), id 1.
pub(crate) fn set_bot_user(client: &Client) {
    client.set_user(&json!({ "id": "1", "username": "bot", "discriminator": "0", "bot": true }));
}

/// The client events received so far.
pub(crate) fn all_events(rx: &mut mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    drain(rx)
}

/// The `debug` messages among events.
pub(crate) fn debugs(events: &[Arc<Event>]) -> Vec<(String, Option<u32>)> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::Debug { message, shard_id } => Some((message.clone(), *shard_id)),
            _ => None,
        })
        .collect()
}

/// The `warn` messages among events.
pub(crate) fn warns(events: &[Arc<Event>]) -> Vec<(String, Option<u32>)> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::Warn { message, shard_id } => Some((message.clone(), *shard_id)),
            _ => None,
        })
        .collect()
}

/// The `error` messages among events.
pub(crate) fn errors(events: &[Arc<Event>]) -> Vec<(String, Option<u32>)> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::Error { error, shard_id } => Some((error.to_string(), *shard_id)),
            _ => None,
        })
        .collect()
}

/// The shard events received so far, without the relayed client events.
pub(crate) fn own(rx: &mut mpsc::UnboundedReceiver<ShardEvent>) -> Vec<ShardEvent> {
    drain(rx)
        .into_iter()
        .filter(|e| !matches!(e, ShardEvent::Client(_)))
        .collect()
}

/// Every item up to the first one that `f` accepts, included (waiting up to 5 seconds).
pub(crate) async fn collect_until<T>(rx: &mut mpsc::UnboundedReceiver<T>, mut f: impl FnMut(&T) -> bool) -> Vec<T> {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut out = Vec::new();
        loop {
            let e = rx.recv().await.expect("the sender is alive");
            let done = f(&e);
            out.push(e);
            if done {
                return out;
            }
        }
    })
    .await
    .expect("the event within 5 s")
}
