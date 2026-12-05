//! Sends REST requests (Eris's `RequestHandler`): one [`SequentialBucket`] per rate limit route,
//! the global rate limit, audit log reasons, multipart, query strings and JSON bodies, latency
//! and clock offset tracking, 429 and 502 retries, and Discord's errors.

use std::backtrace::Backtrace;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::Read;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Frame, SizeHint};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client as HttpClient;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use regex_lite::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::client::ClientRef;
use crate::error::{Error, Result};
use crate::errors::{DiscordHttpError, DiscordRestError, FailedRequest};
use crate::events::{Event, RawRestEvent};
use crate::rest::endpoints;
use crate::structures::base::Base;
use crate::util::latency::{LatencyRef, now_ms};
use crate::util::multipart_data::{MultipartData, PartData};
use crate::util::sequential_bucket::{Done, SequentialBucket};
use crate::util::uri::{decode_uri_component, encode_uri_component};

/// Options of the REST handler (Eris's `ClientOptions.rest`). Every field has Eris's default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestOptions {
    /// Path prefix of every endpoint (default `/api/v10`).
    #[serde(rename = "baseURL")]
    pub base_url: String,
    /// Whether a reason that looks URI-encoded (`%`, no space) is decoded before being encoded
    /// again (default `true`).
    #[serde(rename = "decodeReasons")]
    pub decode_reasons: bool,
    /// Whether to stop shifting rate limit resets by the measured latency (default `false`).
    #[serde(rename = "disableLatencyCompensation")]
    pub disable_latency_compensation: bool,
    /// Host of the API (default `discord.com`). A value with a scheme (`http://127.0.0.1:8080`)
    /// targets that server as is, for a local proxy or a test server.
    pub domain: String,
    /// Clock offset, in milliseconds, from which a warning is emitted (default 30000).
    #[serde(rename = "latencyThreshold")]
    pub latency_threshold: i64,
    /// Starting latency, in milliseconds, added to rate limit waits (default 0).
    #[serde(rename = "ratelimiterOffset")]
    pub ratelimiter_offset: i64,
    /// How long a request may take, in milliseconds (default 15000).
    #[serde(rename = "requestTimeout")]
    pub request_timeout: u64,
    /// The connection settings of the HTTP client (Eris's `agent`, a Node.js HTTPS agent); the
    /// defaults of hyper when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<HttpAgent>,
}

/// The connection settings of the REST client (Eris's `rest.agent`, which takes a Node.js
/// `https.Agent`): the Node.js agent options that have a meaning for hyper.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct HttpAgent {
    /// Extra trusted root certificates, in DER, added to Mozilla's roots. Node's `ca` replaces
    /// Mozilla's roots instead; adding keeps Discord's own certificates trusted. Certificates
    /// that do not parse are skipped.
    #[serde(skip)]
    pub ca: Vec<Vec<u8>>,
    /// TCP keep-alive interval of the connections, in milliseconds (Node's `keepAlive` and
    /// `keepAliveMsecs`).
    #[serde(rename = "keepAliveMsecs", skip_serializing_if = "Option::is_none")]
    pub keep_alive_msecs: Option<u64>,
    /// How many idle connections are kept per host (Node's `maxFreeSockets`).
    #[serde(rename = "maxFreeSockets", skip_serializing_if = "Option::is_none")]
    pub max_free_sockets: Option<usize>,
    /// How long an idle connection is kept, in milliseconds.
    #[serde(rename = "freeSocketTimeout", skip_serializing_if = "Option::is_none")]
    pub free_socket_timeout: Option<u64>,
    /// How long connecting may take, in milliseconds (Node's `timeout`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

/// The TLS settings of an agent: Mozilla's roots plus the agent's extra roots (shared by the
/// REST client and the gateway WebSocket).
pub(crate) fn tls_config(agent: Option<&HttpAgent>) -> std::sync::Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    if let Some(agent) = agent {
        roots.add_parsable_certificates(
            agent
                .ca
                .iter()
                .map(|der| rustls::pki_types::CertificateDer::from(der.clone())),
        );
    }
    std::sync::Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

impl HttpAgent {
    /// The HTTPS client these settings describe.
    pub(crate) fn build(agent: Option<&HttpAgent>) -> HttpClient<Https, ActiveBody> {
        let default = HttpAgent::default();
        let agent = agent.unwrap_or(&default);
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_keepalive(agent.keep_alive_msecs.map(Duration::from_millis));
        http.set_connect_timeout(agent.timeout.map(Duration::from_millis));
        let tls = (*tls_config(Some(agent))).clone();
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        let mut builder = HttpClient::builder(TokioExecutor::new());
        if let Some(n) = agent.max_free_sockets {
            builder.pool_max_idle_per_host(n);
        }
        if let Some(ms) = agent.free_socket_timeout {
            builder.pool_idle_timeout(Duration::from_millis(ms));
        }
        builder.build(https)
    }
}

impl Default for RestOptions {
    fn default() -> Self {
        Self {
            base_url: endpoints::BASE_URL.to_string(),
            decode_reasons: true,
            disable_latency_compensation: false,
            domain: "discord.com".to_string(),
            latency_threshold: 30000,
            ratelimiter_offset: 0,
            request_timeout: 15000,
            agent: None,
        }
    }
}

/// A file to upload (Eris's `FileContent`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileContent {
    /// The data. Empty data is uploaded as an empty file, as Eris does with an empty buffer.
    pub file: Bytes,
    /// The file name.
    pub name: String,
    /// The form field to put it in (`files[i]` by default).
    pub field_name: Option<String>,
}

/// The files of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestFiles {
    /// One file: in `field_name`, in `file` for a sticker upload, otherwise in `files[0]`.
    One(FileContent),
    /// Several files, in `files[0]`, `files[1]`... A file of 0 bytes is sent as an empty part,
    /// as Eris sends an empty `Buffer`.
    Many(Vec<FileContent>),
}

/// Per-request options (Eris's `request` options).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequestOptions {
    /// Extra headers, sent over the default ones.
    pub headers: Vec<(String, String)>,
    /// Whether to send the body as is: by default a `reason` in the body becomes the audit log
    /// reason header instead.
    pub raw_body: bool,
}

/// One REST request (the arguments of Eris's `RequestHandler.request`).
#[derive(Debug, Clone, PartialEq)]
pub struct RestRequest {
    /// Uppercase HTTP method.
    pub method: String,
    /// URL of the endpoint (after the base URL).
    pub url: String,
    /// Whether to send the `Authorization` header with the client's token.
    pub auth: bool,
    /// The payload: a JSON body, the query string of a `GET` or `DELETE`, or form fields next to
    /// files.
    pub body: Option<Value>,
    /// Files to upload (the body is then `multipart/form-data`).
    pub file: Option<RequestFiles>,
    /// The rate limit route, computed from the URL when `None`.
    pub route: Option<String>,
    /// Whether the request goes to the head of its route's queue.
    pub short: bool,
    /// Extra options.
    pub options: RequestOptions,
}

impl RestRequest {
    /// A request without body, files or authorization.
    pub fn new(method: &str, url: impl Into<String>) -> Self {
        Self {
            method: method.to_string(),
            url: url.into(),
            auth: false,
            body: None,
            file: None,
            route: None,
            short: false,
            options: RequestOptions::default(),
        }
    }

    /// Sends the `Authorization` header.
    pub fn auth(mut self, auth: bool) -> Self {
        self.auth = auth;
        self
    }

    /// Sets the payload.
    pub fn body(mut self, body: Value) -> Self {
        self.body = Some(body);
        self
    }

    /// Sets the files.
    pub fn file(mut self, file: Option<RequestFiles>) -> Self {
        self.file = file;
        self
    }
}

type Https = HttpsConnector<HttpConnector>;
type ReadyJob = Box<dyn FnOnce() + Send + 'static>;

struct Inner {
    options: RestOptions,
    user_agent: String,
    client: ClientRef,
    ratelimits: Mutex<HashMap<String, Arc<SequentialBucket>>>,
    latency_ref: Arc<Mutex<LatencyRef>>,
    global: Mutex<GlobalBlock>,
    http: HttpClient<Https, ActiveBody>,
}

/// A request body sent in chunks, each one marking the request as active when hyper takes it
/// to write. Eris's `requestTimeout` is Node's socket timeout, which counts the time without
/// activity: a long upload that keeps moving must not time out.
pub(crate) struct ActiveBody {
    chunks: VecDeque<Bytes>,
    remaining: u64,
    activity: Option<Arc<AtomicI64>>,
}

impl ActiveBody {
    const CHUNK: usize = 64 * 1024;

    /// A body of these bytes, marking `activity` (Unix milliseconds) as each chunk goes out.
    pub(crate) fn new(data: Bytes, activity: Option<Arc<AtomicI64>>) -> Self {
        let remaining = data.len() as u64;
        let mut chunks = VecDeque::new();
        let mut rest = data;
        while !rest.is_empty() {
            let chunk = rest.split_to(rest.len().min(Self::CHUNK));
            chunks.push_back(chunk);
        }
        Self {
            chunks,
            remaining,
            activity,
        }
    }

    /// An empty body (GET downloads of the voice player).
    #[cfg_attr(not(feature = "voice"), allow(dead_code))]
    pub(crate) fn empty() -> Self {
        Self::new(Bytes::new(), None)
    }
}

impl hyper::body::Body for ActiveBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<std::result::Result<Frame<Bytes>, Self::Error>>> {
        let Some(chunk) = self.chunks.pop_front() else {
            return Poll::Ready(None);
        };
        self.remaining -= chunk.len() as u64;
        if let Some(activity) = &self.activity {
            activity.store(now_ms(), Ordering::Relaxed);
        }
        Poll::Ready(Some(Ok(Frame::data(chunk))))
    }

    fn is_end_stream(&self) -> bool {
        self.chunks.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.remaining)
    }
}

/// An error with the causes it wraps (hyper's client error only names its kind, the cause is in
/// its source: a DNS failure, a refused connection, a certificate error...).
fn with_causes(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The global rate limit: whether authenticated requests are held, and the held requests in
/// order (Eris's `globalBlock` and `readyQueue`), under one lock.
#[derive(Default)]
struct GlobalBlock {
    blocked: bool,
    ready_queue: VecDeque<ReadyJob>,
}

/// The REST request handler of a client.
#[derive(Clone)]
pub struct RequestHandler {
    inner: Arc<Inner>,
}

impl fmt::Debug for RequestHandler {
    /// The public fields, as Eris's debug view.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestHandler")
            .field("options", &self.inner.options)
            .field("user_agent", &self.inner.user_agent)
            .field("latency_ref", &self.latency_ref())
            .field("global_block", &self.global_block())
            .field("ratelimits", &self.lock_ratelimits().len())
            .finish()
    }
}

impl fmt::Display for RequestHandler {
    /// `[RequestHandler]`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[RequestHandler]")
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RequestHandler {
    /// A handler for a client.
    pub(crate) fn new(client: ClientRef, options: RestOptions) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = HttpAgent::build(options.agent.as_ref());
        let latency_ref = LatencyRef::with_latency(options.ratelimiter_offset);
        Self {
            inner: Arc::new(Inner {
                user_agent: format!("DiscordBot (https://github.com/ZyGout/eris-rust, {})", crate::VERSION),
                options,
                client,
                ratelimits: Mutex::new(HashMap::new()),
                latency_ref: Arc::new(Mutex::new(latency_ref)),
                global: Mutex::new(GlobalBlock::default()),
                http,
            }),
        }
    }

    /// The options.
    pub fn options(&self) -> &RestOptions {
        &self.inner.options
    }

    /// The `User-Agent` header, `DiscordBot (<repository>, <version>)`.
    pub fn user_agent(&self) -> &str {
        &self.inner.user_agent
    }

    /// A copy of the latency reference.
    pub fn latency_ref(&self) -> LatencyRef {
        lock(&self.inner.latency_ref).clone()
    }

    /// Whether authenticated requests are held by a global rate limit.
    pub fn global_block(&self) -> bool {
        lock(&self.inner.global).blocked
    }

    /// The bucket of a route, once a request used it.
    pub fn ratelimit(&self, route: &str) -> Option<Arc<SequentialBucket>> {
        self.lock_ratelimits().get(route).cloned()
    }

    fn lock_ratelimits(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<SequentialBucket>>> {
        lock(&self.inner.ratelimits)
    }

    /// Eris's JSON form: the handler state.
    pub fn to_json(&self) -> Value {
        let ratelimits: Map<String, Value> = self
            .lock_ratelimits()
            .iter()
            .map(|(k, b)| (k.clone(), b.to_json()))
            .collect();
        serde_json::json!({
            "globalBlock": self.global_block(),
            "latencyRef": self.latency_ref(),
            "options": self.inner.options,
            "ratelimits": ratelimits,
            "readyQueue": lock(&self.inner.global).ready_queue.len(),
            "userAgent": self.inner.user_agent,
        })
    }

    /// Holds every authenticated request until [`RequestHandler::global_unblock`].
    pub(crate) fn set_global_block(&self) {
        lock(&self.inner.global).blocked = true;
    }

    /// Clears the global block, then releases the held requests in order.
    pub fn global_unblock(&self) {
        // The flag and the queue change under one lock, so a request that saw the block is
        // always in the queue taken here, and a later one runs at once.
        let held = {
            let mut global = lock(&self.inner.global);
            global.blocked = false;
            std::mem::take(&mut global.ready_queue)
        };
        for job in held {
            job();
        }
    }

    fn emit(&self, event: Event) {
        if let Some(client) = self.inner.client.get() {
            client.emit(event);
        }
    }

    fn debug(&self, message: String) {
        self.emit(Event::Debug {
            message,
            shard_id: None,
        });
    }

    /// The rate limit route of a URL: channel, guild and webhook ids stay, other ids become
    /// `:id`, with separate routes for old and new message deletions and for reactions.
    pub fn routefy(&self, url: &str, method: &str) -> String {
        let latency = lock(&self.inner.latency_ref).latency;
        routefy(url, method, latency, now_ms())
    }

    /// Sends a request through its route's bucket and returns the answer: parsed JSON, the text
    /// as a JSON string, or `null` when empty.
    pub async fn request(&self, request: RestRequest) -> Result<Value> {
        let route = match &request.route {
            Some(r) => r.clone(),
            None => self.routefy(&request.url, &request.method),
        };
        let backtrace = Backtrace::capture();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let short = request.short;
        let call = Arc::new(Call {
            handler: self.clone(),
            route,
            attempts: AtomicU32::new(0),
            request: Mutex::new(request),
            tx: Mutex::new(Some(tx)),
            backtrace: Mutex::new(Some(backtrace)),
        });
        call.queue(short);
        rx.await
            .unwrap_or_else(|_| Err(Error::Request("the request was dropped before it finished".to_string())))
    }
}

/// The rate limit route of a URL (Eris's `routefy`), given the latency and the current time.
pub(crate) fn routefy(url: &str, method: &str, latency: i64, now: i64) -> String {
    use std::sync::OnceLock;
    static IDS: OnceLock<Regex> = OnceLock::new();
    static REACTION: OnceLock<Regex> = OnceLock::new();
    static REACTION_USER: OnceLock<Regex> = OnceLock::new();
    static WEBHOOK_TOKEN: OnceLock<Regex> = OnceLock::new();
    static GUILD_CHANNELS: OnceLock<Regex> = OnceLock::new();
    let ids = IDS.get_or_init(|| Regex::new(r"/([a-z-]+)/(?:[0-9]{17,19})").expect("valid regex"));
    let mut route = ids
        .replace_all(url, |c: &regex_lite::Captures<'_>| {
            let p = &c[1];
            if matches!(p, "channels" | "guilds" | "webhooks") {
                c[0].to_string()
            } else {
                format!("/{p}/:id")
            }
        })
        .into_owned();
    route = REACTION
        .get_or_init(|| Regex::new(r"/reactions/[^/]+").expect("valid regex"))
        .replace_all(&route, "/reactions/:id")
        .into_owned();
    route = REACTION_USER
        .get_or_init(|| Regex::new(r"/reactions/:id/[^/]+").expect("valid regex"))
        .replace_all(&route, "/reactions/:id/:userID")
        .into_owned();
    route = WEBHOOK_TOKEN
        .get_or_init(|| Regex::new(r"^/webhooks/(\d+)/[A-Za-z0-9\-_]{64,}").expect("valid regex"))
        .replace(&route, "/webhooks/$1/:token")
        .into_owned();
    let mut method = method.to_string();
    if method == "DELETE" && route.ends_with("/messages/:id") {
        let message_id = &url[url.rfind('/').map_or(0, |i| i + 1)..];
        if let Ok(id) = message_id.parse::<u64>() {
            let created_at = Base::get_created_at(id) as i64;
            let age = now - latency - created_at;
            if age >= 1000 * 60 * 60 * 24 * 14 {
                method.push_str("_OLD");
            } else if age <= 1000 * 10 {
                method.push_str("_NEW");
            }
        }
        route = format!("{method}{route}");
    } else if method == "GET"
        && GUILD_CHANNELS
            .get_or_init(|| Regex::new(r"/guilds/[0-9]+/channels$").expect("valid regex"))
            .is_match(&route)
    {
        route = "/guilds/:id/channels".to_string();
    }
    if (method == "PUT" || method == "DELETE")
        && let Some(index) = route.find("/reactions")
    {
        route = format!("MODIFY{}", &route[..index + 10]);
    }
    route
}

/// The state of one request across its queueing, retries and answer.
struct Call {
    handler: RequestHandler,
    route: String,
    attempts: AtomicU32,
    request: Mutex<RestRequest>,
    tx: Mutex<Option<tokio::sync::oneshot::Sender<Result<Value>>>>,
    backtrace: Mutex<Option<Backtrace>>,
}

/// What `actual_call` decided once the answer is read.
enum Outcome {
    Finished(Result<Value>),
    RetryAfter(u64),
    Retry502,
}

impl Call {
    fn finish(&self, result: Result<Value>) {
        if let Some(tx) = lock(&self.tx).take() {
            let _ = tx.send(result);
        }
    }

    fn bucket(&self) -> Arc<SequentialBucket> {
        let inner = &self.handler.inner;
        lock(&inner.ratelimits)
            .entry(self.route.clone())
            .or_insert_with(|| SequentialBucket::new(1, Some(Arc::clone(&inner.latency_ref))))
            .clone()
    }

    /// Queues the call in its route bucket, or in the global ready queue while the client is
    /// globally rate limited (authenticated requests only).
    fn queue(self: &Arc<Self>, short: bool) {
        let auth = lock(&self.request).auth;
        let me = Arc::clone(self);
        let enqueue = move || {
            let bucket = me.bucket();
            let call = Arc::clone(&me);
            bucket.queue(
                Box::new(move |done: Done| {
                    tokio::spawn(call.actual_call(done));
                }),
                short,
            );
        };
        let inner = &self.handler.inner;
        // Checking the block and holding the request happen under the same lock as the unblock,
        // so a request cannot be held after the queue was released.
        let enqueue = {
            let mut global = lock(&inner.global);
            if global.blocked && auth {
                global.ready_queue.push_back(Box::new(enqueue));
                None
            } else {
                Some(enqueue)
            }
        };
        if let Some(enqueue) = enqueue {
            enqueue();
        }
    }

    async fn actual_call(self: Arc<Self>, done: Done) {
        match self.send().await {
            Outcome::Finished(result) => {
                done.call();
                self.finish(result);
            }
            Outcome::Retry502 => {
                let me = Arc::clone(&self);
                let wait = fastrand::u64(100..2000);
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    me.queue(true);
                });
                done.call();
            }
            Outcome::RetryAfter(delay) => {
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                done.call();
                let mut retry = lock(&self.request).clone();
                retry.route = Some(self.route.clone());
                retry.short = true;
                let result = Box::pin(self.handler.request(retry)).await;
                self.finish(result);
            }
        }
    }

    fn failed(
        &self,
        method: &str,
        path: &str,
        (status, status_message): (u16, String),
        headers: Vec<(String, String)>,
        response: Value,
    ) -> Error {
        let request = FailedRequest {
            method: method.to_string(),
            path: path.to_string(),
            status,
            status_message,
            headers,
            response,
            backtrace: lock(&self.backtrace).take().unwrap_or_else(Backtrace::disabled),
        };
        if request.response.get("code").is_some_and(crate::util::json::is_truthy) {
            Error::Rest(Box::new(DiscordRestError::new(request)))
        } else {
            Error::Http(Box::new(DiscordHttpError::new(request)))
        }
    }

    /// Builds and sends the HTTP request, then reads the answer.
    async fn send(&self) -> Outcome {
        let handler = &self.handler;
        let options = &handler.inner.options;
        let (method, url, auth, body, file, short, extra) = {
            let mut req = lock(&self.request);
            if let Some(reason) = req
                .body
                .as_ref()
                .and_then(|b| b.get("reason"))
                .filter(|r| crate::util::json::is_truthy(r))
                .cloned()
                && !req.options.raw_body
            {
                let mut unencoded = match reason {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                if options.decode_reasons && unencoded.contains('%') && !unencoded.contains(' ') {
                    match decode_uri_component(&unencoded) {
                        Some(decoded) => unencoded = decoded,
                        None => handler.emit(Event::Error {
                            error: std::sync::Arc::new(Error::Invalid("URI malformed".to_string())),
                            shard_id: None,
                        }),
                    }
                }
                let header = encode_uri_component(&unencoded);
                // The reason leaves the body, so retries of this request get it from the headers.
                req.options
                    .headers
                    .retain(|(k, _)| !k.eq_ignore_ascii_case("X-Audit-Log-Reason"));
                req.options.headers.push(("X-Audit-Log-Reason".to_string(), header));
                if let Some(obj) = req.body.as_mut().and_then(Value::as_object_mut) {
                    obj.remove("reason");
                }
            }
            (
                req.method.clone(),
                req.url.clone(),
                req.auth,
                req.body.clone(),
                req.file.clone(),
                req.short,
                req.options.clone(),
            )
        };

        let mut headers: Vec<(String, String)> = vec![
            ("User-Agent".to_string(), handler.inner.user_agent.clone()),
            ("Accept-Encoding".to_string(), "gzip,deflate".to_string()),
        ];
        for (k, v) in &extra.headers {
            headers.retain(|(h, _)| !h.eq_ignore_ascii_case(k));
            headers.push((k.clone(), v.clone()));
        }
        if auth {
            let token = handler.inner.client.get().map(|c| c.token()).unwrap_or_default();
            headers.retain(|(h, _)| !h.eq_ignore_ascii_case("Authorization"));
            headers.push(("Authorization".to_string(), token));
        }

        let mut final_url = url.clone();
        let mut data: Option<Vec<u8>> = None;
        if let Some(file) = &file {
            let mut form = MultipartData::new();
            // Eris assigns headers["Content-Type"], replacing one given in the options.
            headers.retain(|(h, _)| !h.eq_ignore_ascii_case("Content-Type"));
            headers.push((
                "Content-Type".to_string(),
                format!("multipart/form-data; boundary={}", form.boundary),
            ));
            match file {
                RequestFiles::Many(files) => {
                    // An empty Buffer is still a file for Eris (an object is truthy): a 0-byte file
                    // is sent as an empty part.
                    for (i, f) in files.iter().enumerate() {
                        form.attach(
                            &format!("files[{i}]"),
                            Some(PartData::Binary(f.file.to_vec())),
                            Some(&f.name),
                        );
                    }
                }
                RequestFiles::One(f) => {
                    let field = match &f.field_name {
                        Some(name) => name.clone(),
                        None if method == "POST" && url.ends_with("/stickers") => "file".to_string(),
                        None => "files[0]".to_string(),
                    };
                    form.attach(&field, Some(PartData::Binary(f.file.to_vec())), Some(&f.name));
                }
            }
            if let Some(Value::Object(fields)) = &body {
                for (k, v) in fields {
                    form.attach(k, Some(PartData::Value(v.clone())), None);
                }
            }
            data = Some(form.finish());
        } else if let Some(body) = &body {
            if method == "GET" || method == "DELETE" {
                final_url.push('?');
                final_url.push_str(&query_string(body));
            } else {
                data = Some(body.to_string().into_bytes());
                headers.retain(|(h, _)| !h.eq_ignore_ascii_case("Content-Type"));
                headers.push(("Content-Type".to_string(), "application/json".to_string()));
            }
        }

        let path = format!("{}{}", options.base_url, final_url);
        let target = if options.domain.contains("://") {
            format!("{}{path}", options.domain)
        } else {
            format!("https://{}{path}", options.domain)
        };
        let mut builder = hyper::Request::builder().method(method.as_str()).uri(&target);
        for (k, v) in &headers {
            builder = builder.header(k.as_str(), v.as_str());
        }
        // Node writes `Content-Length: 0` when a POST, PUT or PATCH ends without a body (those
        // methods would otherwise be chunked); hyper sends no length at all for an empty body.
        if matches!(method.as_str(), "POST" | "PUT" | "PATCH")
            && data.as_ref().is_none_or(Vec::is_empty)
            && !headers.iter().any(|(h, _)| h.eq_ignore_ascii_case("Content-Length"))
        {
            builder = builder.header("Content-Length", "0");
        }
        let started = now_ms();
        // When anything last moved: chunks of the request body taken to be written, the
        // response's head, each frame of its body.
        let activity = Arc::new(AtomicI64::new(started));
        let request_body = ActiveBody::new(Bytes::from(data.unwrap_or_default()), Some(Arc::clone(&activity)));
        let http_request = match builder.body(request_body) {
            Ok(r) => r,
            Err(e) => return Outcome::Finished(Err(Error::Request(e.to_string()))),
        };

        // The head first: Eris samples the latency, emits rawREST and checks the clock on Node's
        // `response` event, before the body streams in.
        let exchange = async {
            let response = match handler.inner.http.request(http_request).await {
                Ok(r) => r,
                Err(e) => return Err(Error::Request(with_causes(&e))),
            };
            activity.store(now_ms(), Ordering::Relaxed);
            Ok((response, now_ms() - started))
        };
        // Node's socket timeout: it fires once nothing moved for requestTimeout ms, and 0
        // disables it.
        let timeout_ms = i64::try_from(options.request_timeout).unwrap_or(i64::MAX);
        let watchdog = || async {
            if timeout_ms == 0 {
                return std::future::pending::<()>().await;
            }
            loop {
                let last = activity.load(Ordering::Relaxed);
                let wait = last.saturating_add(timeout_ms) - now_ms();
                if wait <= 0 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(u64::try_from(wait).unwrap_or(0))).await;
            }
        };
        let timed_out = || {
            Outcome::Finished(Err(Error::Timeout(format!(
                "Request timed out (>{}ms) on {method} {url}",
                options.request_timeout
            ))))
        };
        let (response, latency) = tokio::select! {
            result = exchange => match result {
                Err(e) => return Outcome::Finished(Err(e)),
                Ok(v) => v,
            },
            () = watchdog() => return timed_out(),
        };
        let (parts, mut incoming) = response.into_parts();
        let header = |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok());
        let status = parts.status.as_u16();
        // Node's `statusMessage` is the phrase of the status line: hyper keeps a non-standard
        // one (Cloudflare's "Origin Error"...) in an extension, the standard one is implied.
        let status_message = parts
            .extensions
            .get::<hyper::ext::ReasonPhrase>()
            .map(|p| String::from_utf8_lossy(p.as_bytes()).into_owned())
            .or_else(|| parts.status.canonical_reason().map(str::to_string))
            .unwrap_or_default();
        let response_headers: Vec<(String, String)> = parts
            .headers
            .iter()
            .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();

        if !options.disable_latency_compensation {
            let mut l = lock(&handler.inner.latency_ref);
            l.raw.push_back(latency);
            let oldest = l.raw.pop_front().unwrap_or(0);
            l.latency = l.latency - oldest / 10 + latency / 10;
        }

        handler.emit(Event::RawRest(Box::new(RawRestEvent {
            method: method.clone(),
            url: url.clone(),
            auth,
            body: body.clone(),
            file: file.clone(),
            route: self.route.clone(),
            short,
            status,
            headers: response_headers.clone(),
            latency,
        })));

        let header_now = header("date")
            .and_then(|d| httpdate::parse_http_date(d).ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
        {
            let mut l = lock(&handler.inner.latency_ref);
            if l.last_time_offset_check < now_ms() - 5000 {
                l.last_time_offset_check = now_ms();
                // Without a usable Date header, Eris's offset is NaN: no warning, and it counts
                // as 0 in the average (`~~(NaN / 10)`), which decays toward 0.
                let measured = header_now.map(|h| h + 500 - l.last_time_offset_check);
                let time_offset = measured.unwrap_or(0);
                if l.time_offset - l.latency >= options.latency_threshold
                    && measured.is_some_and(|t| t - l.latency >= options.latency_threshold)
                {
                    let message = format!(
                        "Your clock is {}ms behind Discord's server clock. Please check your connection and system time.",
                        l.time_offset
                    );
                    drop(l);
                    handler.emit(Event::Warn {
                        message,
                        shard_id: None,
                    });
                    l = lock(&handler.inner.latency_ref);
                }
                let oldest = l.time_offsets.pop_front().unwrap_or(0);
                l.time_offset = l.time_offset - oldest / 10 + time_offset / 10;
                l.time_offsets.push_back(time_offset);
            }
        }

        let read = async {
            let mut bytes = Vec::new();
            while let Some(frame) = incoming.frame().await {
                activity.store(now_ms(), Ordering::Relaxed);
                match frame {
                    Ok(frame) => {
                        if let Ok(data) = frame.into_data() {
                            bytes.extend_from_slice(&data);
                        }
                    }
                    Err(_) => return Err(Error::Request(format!("Request aborted by server on {method} {url}"))),
                }
            }
            Ok(Bytes::from(bytes))
        };
        let bytes = tokio::select! {
            result = read => match result {
                Ok(b) => b,
                Err(e) => return Outcome::Finished(Err(e)),
            },
            () = watchdog() => return timed_out(),
        };
        let text = match decode_body(&bytes, header("content-encoding")) {
            Ok(t) => t,
            Err(e) => return Outcome::Finished(Err(e)),
        };

        let now = now_ms();
        let bucket = self.bucket();
        let latency_avg = lock(&handler.inner.latency_ref).latency;
        // Eris skips an empty header and stores `+header` as is: a NaN limit never makes the
        // bucket wait, and a fractional one lets ceil(limit) requests through per window
        // (`remaining` counts down while above 0).
        if let Some(limit) = header("x-ratelimit-limit").filter(|l| !l.is_empty()) {
            let limit = js_number(limit);
            bucket.update(|s| {
                s.limit = if limit.is_nan() {
                    u64::MAX
                } else if limit <= 0.0 {
                    0
                } else {
                    // Saturates: Infinity is u64::MAX.
                    limit.ceil() as u64
                }
            });
        }
        let state = bucket.state();
        if method != "GET"
            && (header("x-ratelimit-remaining").is_none() || header("x-ratelimit-limit").is_none())
            && state.limit != 1
        {
            handler.debug(format!(
                "Missing ratelimit headers for SequentialBucket({}/{}) with non-default limit\n{status} {}: {method} {} | {}\nx-ratelimit-remaining = {}\nx-ratelimit-limit = {}\nx-ratelimit-reset = {}\nx-ratelimit-global = {}",
                state.remaining,
                state.limit,
                header("content-type").unwrap_or("undefined"),
                self.route,
                header("cf-ray").unwrap_or("undefined"),
                header("x-ratelimit-remaining").unwrap_or("undefined"),
                header("x-ratelimit-limit").unwrap_or("undefined"),
                header("x-ratelimit-reset").unwrap_or("undefined"),
                header("x-ratelimit-global").unwrap_or("undefined"),
            ));
        }
        let remaining = match header("x-ratelimit-remaining") {
            None => 1,
            Some(v) => {
                let n = js_number(v);
                if n.is_finite() { n as i64 } else { 0 }
            }
        };
        bucket.update(|s| s.remaining = remaining);

        let retry_after = header("x-ratelimit-reset-after")
            .filter(|v| !v.is_empty())
            .or(header("retry-after"))
            .map_or(f64::NAN, js_number)
            * 1000.0;
        let global = header("x-ratelimit-global").is_some_and(|v| !v.is_empty());
        if retry_after >= 0.0 {
            let wait = if retry_after == 0.0 { 1.0 } else { retry_after };
            if global {
                handler.set_global_block();
                let h = handler.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(wait as u64)).await;
                    h.global_unblock();
                });
            } else {
                // Saturating: an absurd reset-after header must not overflow (and panic).
                bucket.update(|s| s.reset = (wait as i64).saturating_add(now));
            }
        } else if let Some(reset) = header("x-ratelimit-reset") {
            let reset_seconds = js_number(reset);
            let mut reset_time = reset_seconds * 1000.0;
            if self.route.ends_with("/reactions/:id")
                && header_now.is_some_and(|h| reset_seconds * 1000.0 - h as f64 == 1000.0)
            {
                reset_time = (now + 250) as f64;
            }
            let value = (reset_time - latency_avg as f64).max(now as f64);
            bucket.update(|s| s.reset = if value.is_finite() { value as i64 } else { 0 });
        } else {
            bucket.update(|s| s.reset = now);
        }

        let state = bucket.state();
        let content = match &body {
            Some(b) => format!("{} ", js_display(b.get("content"))),
            None => String::new(),
        };
        if status != 429 {
            handler.debug(format!(
                "{content}{now} {} {status}: {latency}ms ({latency_avg}ms avg) | {}/{} left | Reset {} ({}ms left)",
                self.route,
                state.remaining,
                state.limit,
                state.reset,
                state.reset - now
            ));
        }

        if status >= 300 {
            if status == 429 {
                let mut delay = retry_after;
                if header("x-ratelimit-scope") == Some("shared") {
                    match serde_json::from_str::<Value>(&text) {
                        Ok(v) => delay = v.get("retry_after").and_then(Value::as_f64).unwrap_or(f64::NAN) * 1000.0,
                        Err(e) => return Outcome::Finished(Err(Error::Json(e))),
                    }
                }
                handler.debug(format!(
                    "{} 429 (╯°□°）╯︵ ┻━┻: {text}\n{content} {now} {} {status}: {latency}ms ({latency_avg}ms avg) | {}/{} left | Reset {} ({}ms left) | Scope {}",
                    if global { "Global" } else { "Unexpected" },
                    self.route,
                    state.remaining,
                    state.limit,
                    js_float(delay),
                    state.reset - now,
                    header("x-ratelimit-scope").unwrap_or("undefined"),
                ));
                let delay = if delay.is_finite() && delay > 0.0 {
                    delay as u64
                } else {
                    0
                };
                return Outcome::RetryAfter(delay);
            }
            if status == 502 {
                let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
                if attempt < 4 {
                    handler.debug(format!("A wild 502 appeared! Thanks CloudFlare! Retry {attempt}/3"));
                    return Outcome::Retry502;
                }
            }
            let response = match parse_answer(&text, header("content-type")) {
                Ok(v) => v,
                Err(e) => return Outcome::Finished(Err(e)),
            };
            return Outcome::Finished(Err(self.failed(
                &method,
                &path,
                (status, status_message),
                response_headers,
                response,
            )));
        }
        Outcome::Finished(parse_answer(&text, header("content-type")))
    }
}

/// The answer: JSON when the content type is exactly `application/json`, otherwise the text;
/// `null` when empty.
fn parse_answer(text: &str, content_type: Option<&str>) -> Result<Value> {
    if text.is_empty() {
        return Ok(Value::Null);
    }
    if content_type == Some("application/json") {
        return serde_json::from_str(text).map_err(Error::Json);
    }
    Ok(Value::String(text.to_string()))
}

/// The body as text, decompressed when the content encoding names gzip or deflate.
fn decode_body(bytes: &[u8], encoding: Option<&str>) -> Result<String> {
    let mut out = Vec::new();
    match encoding {
        Some(e) if e.contains("gzip") => {
            flate2::read::GzDecoder::new(bytes).read_to_end(&mut out)?;
        }
        Some(e) if e.contains("deflate") => {
            flate2::read::ZlibDecoder::new(bytes).read_to_end(&mut out)?;
        }
        _ => out.extend_from_slice(bytes),
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// The query string of a `GET` or `DELETE` body: null values skipped, arrays repeating the key.
fn query_string(body: &Value) -> String {
    let mut qs = String::new();
    if let Some(obj) = body.as_object() {
        for (key, value) in obj {
            match value {
                Value::Null => {}
                Value::Array(list) => {
                    for v in list {
                        qs.push_str(&format!(
                            "&{}={}",
                            encode_uri_component(key),
                            encode_uri_component(&js_display(Some(v)))
                        ));
                    }
                }
                v => qs.push_str(&format!(
                    "&{}={}",
                    encode_uri_component(key),
                    encode_uri_component(&js_display(Some(v)))
                )),
            }
        }
    }
    qs.get(1..).unwrap_or("").to_string()
}

/// A JSON value as JavaScript's template strings write it (`undefined` when absent).
fn js_display(v: Option<&Value>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Array(list)) => list.iter().map(|x| js_display(Some(x))).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
        Some(other) => other.to_string(),
    }
}

/// JavaScript's `Number(string)`: trimmed, empty is 0, invalid is NaN.
fn js_number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// A number as JavaScript writes it (`1000`, `1.5`, `NaN`).
fn js_float(f: f64) -> String {
    if f.is_nan() {
        "NaN".to_string()
    } else if f.fract() == 0.0 && f.abs() < 1e21 {
        format!("{}", f as i64)
    } else {
        f.to_string()
    }
}

#[cfg(test)]
mod tests;
