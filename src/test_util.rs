//! Helpers of the unit tests: clients and a mock HTTP server that records requests.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde_json::Value;

use crate::client::{Client, ClientOptions};
use crate::rest::RestOptions;
use crate::util::uri::decode_uri_component;

/// A client with the default options.
pub(crate) fn client() -> Client {
    Client::new("Bot test-token", ClientOptions::default()).expect("default options are valid")
}

/// A client whose REST requests go to a mock server.
pub(crate) fn client_for(server: &MockServer) -> Client {
    client_with_rest(server, RestOptions::default())
}

/// A client whose REST requests go to a mock server, with other REST options.
pub(crate) fn client_with_rest(server: &MockServer, rest: RestOptions) -> Client {
    let options = ClientOptions {
        rest: RestOptions {
            domain: server.domain(),
            ..rest
        },
        ..ClientOptions::default()
    };
    Client::new("Bot test-token", options).expect("valid options")
}

/// A request the mock server received.
#[derive(Debug, Clone)]
pub(crate) struct RecordedRequest {
    pub method: String,
    /// Path and query string.
    pub path: String,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The path without the query string.
    pub fn route(&self) -> &str {
        self.path.split('?').next().unwrap_or("")
    }

    /// The decoded query pairs, in order.
    pub fn query(&self) -> Vec<(String, String)> {
        let Some((_, q)) = self.path.split_once('?') else {
            return Vec::new();
        };
        q.split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (
                    decode_uri_component(k).unwrap_or_default(),
                    decode_uri_component(v).unwrap_or_default(),
                )
            })
            .collect()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// An answer of the mock server.
#[derive(Debug, Clone)]
pub(crate) struct MockResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl MockResponse {
    /// A JSON answer.
    pub fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            headers: vec![("content-type".to_string(), "application/json".to_string())],
            body: value.to_string().into_bytes(),
        }
    }

    /// An empty answer.
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Adds a header.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

struct Shared {
    requests: Vec<RecordedRequest>,
    responses: VecDeque<MockResponse>,
}

/// A local HTTP server that records every request and answers with the queued responses, then
/// with `204 No Content`.
pub(crate) struct MockServer {
    port: u16,
    shared: Arc<Mutex<Shared>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockServer {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let shared = Arc::new(Mutex::new(Shared {
            requests: Vec::new(),
            responses: VecDeque::new(),
        }));
        let state = Arc::clone(&shared);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let service = service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                        let state = Arc::clone(&state);
                        async move {
                            let (parts, body) = req.into_parts();
                            let body = body.collect().await.map(|b| b.to_bytes().to_vec()).unwrap_or_default();
                            let recorded = RecordedRequest {
                                method: parts.method.to_string(),
                                path: parts.uri.path_and_query().map(|p| p.to_string()).unwrap_or_default(),
                                headers: parts
                                    .headers
                                    .iter()
                                    .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
                                    .collect(),
                                body,
                            };
                            let answer = {
                                let mut s = state.lock().unwrap();
                                s.requests.push(recorded);
                                s.responses.pop_front().unwrap_or_else(|| MockResponse::empty(204))
                            };
                            let mut builder = hyper::Response::builder().status(answer.status);
                            for (k, v) in &answer.headers {
                                builder = builder.header(k.as_str(), v.as_str());
                            }
                            Ok::<_, Infallible>(builder.body(Full::new(Bytes::from(answer.body))).unwrap())
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Self { port, shared, task }
    }

    /// The `domain` REST option that targets this server.
    pub fn domain(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Queues an answer.
    pub fn respond(&self, response: MockResponse) {
        self.shared.lock().unwrap().responses.push_back(response);
    }

    /// Queues a JSON answer with status 200.
    pub fn respond_json(&self, value: Value) {
        self.respond(MockResponse::json(200, &value));
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.shared.lock().unwrap().requests.clone()
    }

    /// The only request received.
    pub fn single(&self) -> RecordedRequest {
        let r = self.requests();
        assert_eq!(r.len(), 1, "expected one request, got {r:#?}");
        r.into_iter().next().unwrap()
    }
}
