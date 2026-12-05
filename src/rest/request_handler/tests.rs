//! Tests of the request handler against a mock HTTP server.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{Value, json};

use super::*;
use crate::events::Event;
use crate::test_util::{MockResponse, MockServer, client_for, client_with_rest};

fn get(url: &str) -> RestRequest {
    RestRequest::new("GET", url).auth(true)
}

fn events(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn debug_lines(events: &[Arc<Event>]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::Debug { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

// parity: RequestHandler.constructor:base-url-default, RequestHandler.constructor:decode-reasons-default, RequestHandler.constructor:latency-compensation-default, RequestHandler.constructor:domain-default, RequestHandler.constructor:latency-threshold-fallback, RequestHandler.constructor:ratelimiter-offset-fallback, RequestHandler.constructor:request-timeout-fallback, RequestHandler.constructor:user-agent, RequestHandler.constructor:latency-ref-init
#[test]
fn defaults() {
    let c = crate::test_util::client();
    let h = c.request_handler();
    let o = h.options();
    assert_eq!(
        (
            o.base_url.as_str(),
            o.decode_reasons,
            o.disable_latency_compensation,
            o.domain.as_str()
        ),
        ("/api/v10", true, false, "discord.com")
    );
    assert_eq!(
        (o.latency_threshold, o.ratelimiter_offset, o.request_timeout),
        (30000, 0, 15000)
    );
    assert_eq!(
        h.user_agent(),
        format!("DiscordBot (https://github.com/ZyGout/eris-rust, {})", crate::VERSION)
    );
    let offset = crate::Client::new(
        "Bot t",
        crate::ClientOptions {
            rest: RestOptions {
                ratelimiter_offset: 40,
                ..RestOptions::default()
            },
            ..crate::ClientOptions::default()
        },
    )
    .unwrap();
    let l = offset.request_handler().latency_ref();
    assert_eq!(
        (
            l.latency,
            l.raw.len(),
            l.raw[9],
            l.time_offset,
            l.time_offsets.len(),
            l.last_time_offset_check
        ),
        (40, 10, 40, 0, 10, 0)
    );
}

// parity: RequestHandler.[util.inspect.custom]:inspect-like-base, RequestHandler.toString:format, RequestHandler.toJSON:props
#[test]
fn string_debug_and_json_forms() {
    let c = crate::test_util::client();
    let h = c.request_handler();
    assert_eq!(h.to_string(), "[RequestHandler]");
    let d = format!("{h:?}");
    assert!(
        d.starts_with("RequestHandler { options: RestOptions {") && d.contains("global_block: false"),
        "{d}"
    );
    let j = h.to_json();
    for key in [
        "globalBlock",
        "latencyRef",
        "options",
        "ratelimits",
        "readyQueue",
        "userAgent",
    ] {
        assert!(j.get(key).is_some(), "missing {key}");
    }
    assert_eq!(j["options"]["baseURL"], "/api/v10");
}

// parity: RequestHandler.routefy:major-parameters, RequestHandler.routefy:minor-ids, RequestHandler.routefy:reactions-emoji, RequestHandler.routefy:webhook-token, RequestHandler.routefy:delete-old-message, RequestHandler.routefy:delete-new-message, RequestHandler.routefy:delete-message, RequestHandler.routefy:message-age-latency, RequestHandler.routefy:guild-channels-get, RequestHandler.routefy:reaction-modify
#[test]
fn routes() {
    let now = 1_700_000_000_000i64;
    let id_at = |ms: i64| ((ms - Base::DISCORD_EPOCH as i64) as u64) << 22;
    let c = "123456789012345678";
    assert_eq!(
        routefy(&format!("/channels/{c}/messages/{c}"), "GET", 0, now),
        format!("/channels/{c}/messages/:id")
    );
    assert_eq!(
        routefy(&format!("/guilds/{c}/members/{c}"), "GET", 0, now),
        format!("/guilds/{c}/members/:id")
    );
    assert_eq!(routefy(&format!("/users/{c}"), "GET", 0, now), "/users/:id");
    assert_eq!(
        routefy(
            &format!("/channels/{c}/messages/{c}/reactions/%F0%9F%91%8D/{c}"),
            "GET",
            0,
            now
        ),
        format!("/channels/{c}/messages/:id/reactions/:id/:userID")
    );
    let token = "a".repeat(68);
    assert_eq!(
        routefy(&format!("/webhooks/{c}/{token}"), "POST", 0, now),
        format!("/webhooks/{c}/:token")
    );
    let old = id_at(now - 15 * 24 * 3600 * 1000);
    let fresh = id_at(now - 5000);
    let day = id_at(now - 24 * 3600 * 1000);
    assert_eq!(
        routefy(&format!("/channels/{c}/messages/{old}"), "DELETE", 0, now),
        format!("DELETE_OLD/channels/{c}/messages/:id")
    );
    assert_eq!(
        routefy(&format!("/channels/{c}/messages/{fresh}"), "DELETE", 0, now),
        format!("DELETE_NEW/channels/{c}/messages/:id")
    );
    assert_eq!(
        routefy(&format!("/channels/{c}/messages/{day}"), "DELETE", 0, now),
        format!("DELETE/channels/{c}/messages/:id")
    );
    let eleven = id_at(now - 11_000);
    assert_eq!(
        routefy(&format!("/channels/{c}/messages/{eleven}"), "DELETE", 2000, now),
        format!("DELETE_NEW/channels/{c}/messages/:id"),
        "age minus latency"
    );
    assert_eq!(
        routefy(&format!("/guilds/{c}/channels"), "GET", 0, now),
        "/guilds/:id/channels"
    );
    assert_eq!(
        routefy(&format!("/guilds/{c}/channels"), "POST", 0, now),
        format!("/guilds/{c}/channels")
    );
    assert_eq!(
        routefy(&format!("/channels/{c}/messages/{c}/reactions/x/@me"), "PUT", 0, now),
        format!("MODIFY/channels/{c}/messages/:id/reactions")
    );
}

// parity: RequestHandler.request:default-headers, RequestHandler.request:extra-headers, RequestHandler.request:auth-header, RequestHandler.request:https-target, RequestHandler.request:no-body, RequestHandler.request:success-json, RequestHandler.request:route-default, RequestHandler.request:bucket-created-lazily
#[tokio::test]
async fn sends_headers_and_reads_json() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    server.respond_json(json!({ "id": "1" }));
    let mut req = get("/users/@me");
    req.options.headers.push(("X-Extra".into(), "1".into()));
    req.options.headers.push(("Accept-Encoding".into(), "identity".into()));
    let answer = c.request_handler().request(req).await.unwrap();
    assert_eq!(answer, json!({ "id": "1" }));
    let r = server.single();
    assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/api/v10/users/@me"));
    assert_eq!(r.header("user-agent"), Some(c.request_handler().user_agent()));
    assert_eq!(
        (r.header("accept-encoding"), r.header("x-extra")),
        (Some("identity"), Some("1")),
        "extra headers win"
    );
    assert_eq!(r.header("authorization"), Some("Bot test-token"));
    assert!(r.body.is_empty() && r.header("content-type").is_none());
    assert_eq!(c.request_handler().ratelimit("/users/@me").unwrap().state().limit, 1);
    let none = RestRequest::new("GET", "/gateway");
    server.respond(MockResponse::empty(204));
    assert_eq!(c.request_handler().request(none).await.unwrap(), Value::Null);
    assert!(server.requests()[1].header("authorization").is_none());
}

// parity: RequestHandler.request:audit-reason-header, RequestHandler.request:audit-reason-raw-body, RequestHandler.request:audit-reason-decode, RequestHandler.request:audit-reason-decode-error, RequestHandler.request:json-body
#[tokio::test]
async fn audit_log_reasons_and_json_bodies() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let mut rx = c.subscribe();
    let h = c.request_handler();
    h.request(
        RestRequest::new("PATCH", "/guilds/1")
            .auth(true)
            .body(json!({ "name": "x", "reason": "a reason/é" })),
    )
    .await
    .unwrap();
    let r = &server.requests()[0];
    assert_eq!(r.header("x-audit-log-reason"), Some("a%20reason%2F%C3%A9"));
    assert_eq!(
        (r.header("content-type"), r.json()),
        (Some("application/json"), json!({ "name": "x" }))
    );
    let mut raw = RestRequest::new("POST", "/x").body(json!({ "reason": "kept" }));
    raw.options.raw_body = true;
    h.request(raw).await.unwrap();
    let r = &server.requests()[1];
    assert_eq!(
        (r.header("x-audit-log-reason"), r.json()),
        (None, json!({ "reason": "kept" }))
    );
    h.request(RestRequest::new("POST", "/x").body(json!({ "reason": "already%20encoded" })))
        .await
        .unwrap();
    assert_eq!(
        server.requests()[2].header("x-audit-log-reason"),
        Some("already%20encoded"),
        "decoded then encoded once"
    );
    h.request(RestRequest::new("POST", "/x").body(json!({ "reason": "100%" })))
        .await
        .unwrap();
    assert_eq!(
        server.requests()[3].header("x-audit-log-reason"),
        Some("100%25"),
        "a malformed sequence is sent as is"
    );
    assert!(
        events(&mut rx)
            .iter()
            .any(|e| matches!(&**e, Event::Error { error, .. } if error.to_string() == "URI malformed"))
    );
}

// parity: RequestHandler.request:audit-reason-retries, RequestHandler.request:retry-429, RequestHandler.request:short-priority
#[tokio::test]
async fn a_429_is_retried_with_the_reason_header() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let mut rx = c.subscribe();
    server.respond(
        MockResponse::json(429, &json!({ "message": "slow down", "retry_after": 0.05 })).header("retry-after", "0.05"),
    );
    server.respond_json(json!({ "ok": true }));
    let answer = c
        .request_handler()
        .request(
            RestRequest::new("POST", "/channels/1/messages")
                .auth(true)
                .body(json!({ "content": "hi", "reason": "why" })),
        )
        .await
        .unwrap();
    assert_eq!(answer, json!({ "ok": true }));
    let reqs = server.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(
        (reqs[1].header("x-audit-log-reason"), reqs[1].json()),
        (Some("why"), json!({ "content": "hi" }))
    );
    let lines = debug_lines(&events(&mut rx));
    assert!(
        lines
            .iter()
            .any(|l| l
                .starts_with("Unexpected 429 (╯°□°）╯︵ ┻━┻: {\"message\":\"slow down\",\"retry_after\":0.05}\nhi ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("| Reset 50 (") && l.ends_with("| Scope undefined")),
        "{lines:?}"
    );
}

// parity: RequestHandler.request:retry-429-shared
#[tokio::test]
async fn a_shared_429_waits_for_the_body_retry_after() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    server.respond(
        MockResponse::json(429, &json!({ "retry_after": 0.02 }))
            .header("retry-after", "30")
            .header("x-ratelimit-scope", "shared"),
    );
    server.respond_json(json!(1));
    let start = now_ms();
    assert_eq!(c.request_handler().request(get("/x")).await.unwrap(), json!(1));
    assert!(now_ms() - start < 5000, "the body's 20 ms, not the header's 30 s");
    server.respond(
        MockResponse::empty(429)
            .header("retry-after", "1")
            .header("x-ratelimit-scope", "shared")
            .header("content-type", "text/plain"),
    );
    let err = c.request_handler().request(get("/y")).await.unwrap_err();
    assert!(matches!(err, Error::Json(_)), "{err:?}");
}

// parity: RequestHandler.request:retry-502
#[tokio::test]
async fn a_502_is_retried_three_times() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let mut rx = c.subscribe();
    for _ in 0..4 {
        server.respond(MockResponse::empty(502));
    }
    let err = c.request_handler().request(get("/x")).await.unwrap_err();
    assert_eq!(server.requests().len(), 4);
    assert!(matches!(&err, Error::Http(e) if e.code() == 502), "{err:?}");
    let lines = debug_lines(&events(&mut rx));
    for n in 1..=3 {
        assert!(
            lines.contains(&format!("A wild 502 appeared! Thanks CloudFlare! Retry {n}/3")),
            "{lines:?}"
        );
    }
}

// parity: RequestHandler.request:rest-error, RequestHandler.request:http-error, RequestHandler.request:error-json-parse, RequestHandler.request:async-stack, RequestHandler.request:bucket-freed-on-error
#[tokio::test]
async fn errors() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler();
    server.respond(MockResponse::json(
        403,
        &json!({ "message": "Missing Permissions", "code": 50013 }),
    ));
    let err = h.request(get("/channels/1")).await.unwrap_err();
    match &err {
        Error::Rest(e) => {
            assert_eq!(
                (e.code(), e.message(), e.name()),
                (50013, "Missing Permissions", "DiscordRESTError [50013]".to_string())
            );
            assert_eq!(
                (e.request.method.as_str(), e.request.path.as_str(), e.request.status),
                ("GET", "/api/v10/channels/1", 403)
            );
            assert!(matches!(
                e.request.backtrace.status(),
                std::backtrace::BacktraceStatus::Captured
                    | std::backtrace::BacktraceStatus::Disabled
                    | std::backtrace::BacktraceStatus::Unsupported
            ));
        }
        other => panic!("{other:?}"),
    }
    server.respond(MockResponse::json(
        500,
        &json!({ "message": "oops", "code": 0, "errors": ["a"] }),
    ));
    let err = h.request(get("/channels/1")).await.unwrap_err();
    assert!(
        matches!(&err, Error::Http(e) if e.message() == "500 Internal Server Error on GET /api/v10/channels/1\n  errors: a"),
        "{err}"
    );
    server.respond(MockResponse::empty(404).header("content-type", "text/plain"));
    assert!(matches!(
        h.request(get("/channels/1")).await.unwrap_err(),
        Error::Http(_)
    ));
    server.respond(MockResponse {
        status: 400,
        headers: vec![("content-type".into(), "application/json".into())],
        body: b"{oops".to_vec(),
    });
    assert!(matches!(
        h.request(get("/channels/1")).await.unwrap_err(),
        Error::Json(_)
    ));
    server.respond_json(json!(true));
    assert_eq!(
        h.request(get("/channels/1")).await.unwrap(),
        json!(true),
        "the bucket is free after every failure"
    );
}

// parity: RequestHandler.request:success-empty, RequestHandler.request:success-parse-error, RequestHandler.request:gzip-deflate
#[tokio::test]
async fn bodies_text_empty_and_compressed() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler();
    server.respond(MockResponse {
        status: 200,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: b"pong".to_vec(),
    });
    assert_eq!(h.request(get("/a")).await.unwrap(), json!("pong"));
    server.respond(MockResponse::empty(200));
    assert_eq!(h.request(get("/a")).await.unwrap(), Value::Null);
    server.respond(MockResponse {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: b"{".to_vec(),
    });
    assert!(matches!(h.request(get("/a")).await.unwrap_err(), Error::Json(_)));
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(br#"{"z":1}"#).unwrap();
    server.respond(MockResponse {
        status: 200,
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("content-encoding".into(), "gzip".into()),
        ],
        body: gz.finish().unwrap(),
    });
    assert_eq!(h.request(get("/a")).await.unwrap(), json!({ "z": 1 }));
    let mut zl = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    zl.write_all(br#"{"d":2}"#).unwrap();
    server.respond(MockResponse {
        status: 200,
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("content-encoding".into(), "deflate".into()),
        ],
        body: zl.finish().unwrap(),
    });
    assert_eq!(h.request(get("/a")).await.unwrap(), json!({ "d": 2 }));
}

// parity: RequestHandler.request:query-for-get-delete, RequestHandler.request:query-skip-null, RequestHandler.request:query-arrays-repeat, RequestHandler.request:query-encoding, RequestHandler.request:query-empty-object
#[tokio::test]
async fn query_strings() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler();
    h.request(get("/q").body(json!({ "limit": 50, "skip": null, "ids": ["1", "2"], "q": "a b&c", "f": false })))
        .await
        .unwrap();
    assert_eq!(
        server.requests()[0].path,
        "/api/v10/q?limit=50&ids=1&ids=2&q=a%20b%26c&f=false"
    );
    h.request(RestRequest::new("DELETE", "/q").body(json!({ "nothing": null })))
        .await
        .unwrap();
    assert_eq!(server.requests()[1].path, "/api/v10/q?");
    assert!(server.requests()[1].body.is_empty());
}

// parity: RequestHandler.request:multipart-boundary, RequestHandler.request:multipart-file-array, RequestHandler.request:multipart-field-name, RequestHandler.request:multipart-sticker, RequestHandler.request:multipart-default-field, RequestHandler.request:multipart-invalid, RequestHandler.request:multipart-body-fields
#[tokio::test]
async fn multipart_uploads() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler();
    let file = |name: &str, data: &'static [u8]| FileContent {
        file: Bytes::from_static(data),
        name: name.to_string(),
        field_name: None,
    };
    let files = RequestFiles::Many(vec![file("a.png", b"A"), file("empty.txt", b""), file("c.json", b"{}")]);
    h.request(
        RestRequest::new("POST", "/channels/1/messages")
            .body(json!({ "payload_json": { "content": "x" }, "n": 1 }))
            .file(Some(files)),
    )
    .await
    .unwrap();
    let r = &server.requests()[0];
    let content_type = r.header("content-type").unwrap();
    let boundary = content_type.strip_prefix("multipart/form-data; boundary=").unwrap();
    assert!(boundary.starts_with("----------------Eris"), "{content_type}");
    let t = r.text();
    assert!(t.starts_with(&format!("\r\n--{boundary}\r\n")) && t.ends_with(&format!("\r\n--{boundary}--")));
    assert!(
        t.contains("name=\"files[0]\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\nA"),
        "{t}"
    );
    // A 0-byte file is an empty part (Eris attaches an empty Buffer).
    assert!(
        t.contains("name=\"files[1]\"; filename=\"empty.txt\"") && t.contains("name=\"files[2]\"; filename=\"c.json\""),
        "{t}"
    );
    assert!(
        t.contains("name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{\"content\":\"x\"}")
            && t.contains("name=\"n\"\r\n\r\n1"),
        "{t}"
    );
    let named = FileContent {
        field_name: Some("attachment".into()),
        ..file("x.bin", b"X")
    };
    h.request(RestRequest::new("POST", "/x").file(Some(RequestFiles::One(named))))
        .await
        .unwrap();
    assert!(
        server.requests()[1]
            .text()
            .contains("name=\"attachment\"; filename=\"x.bin\"")
    );
    h.request(RestRequest::new("POST", "/guilds/1/stickers").file(Some(RequestFiles::One(file("s.png", b"S")))))
        .await
        .unwrap();
    assert!(
        server.requests()[2]
            .text()
            .contains("name=\"file\"; filename=\"s.png\"")
    );
    h.request(RestRequest::new("PATCH", "/guilds/1/stickers").file(Some(RequestFiles::One(file("s.png", b"S")))))
        .await
        .unwrap();
    assert!(server.requests()[3].text().contains("name=\"files[0]\""));
    // An empty Buffer is a file for Eris: 0 bytes are sent as an empty part.
    h.request(RestRequest::new("POST", "/x").file(Some(RequestFiles::One(file("empty.txt", b"")))))
        .await
        .unwrap();
    assert!(
        server.requests()[4]
            .text()
            .contains("name=\"files[0]\"; filename=\"empty.txt\"")
    );
}

// parity: RequestHandler.request:latency-compensation, RequestHandler.request:raw-rest-event, RequestHandler.request:debug-each-response
#[tokio::test]
async fn latency_raw_rest_and_debug() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let mut rx = c.subscribe();
    {
        let mut l = c.request_handler().inner.latency_ref.lock().unwrap();
        l.raw = std::iter::repeat_n(100, 10).collect();
        l.latency = 100;
    }
    server.respond_json(json!({}));
    c.request_handler()
        .request(get("/users/@me").body(json!({ "content": "hey" })))
        .await
        .unwrap();
    let l = c.request_handler().latency_ref();
    assert!(
        l.latency <= 100 - 10 + 1,
        "one 100 ms sample replaced by a fast one: {}",
        l.latency
    );
    assert_eq!(l.raw.len(), 10);
    let evs = events(&mut rx);
    let raw = evs.iter().find_map(|e| match &**e {
        Event::RawRest(r) => Some(r.clone()),
        _ => None,
    });
    let raw = raw.expect("rawREST");
    assert_eq!(
        (
            raw.method.as_str(),
            raw.url.as_str(),
            raw.auth,
            raw.route.as_str(),
            raw.short,
            raw.status
        ),
        ("GET", "/users/@me", true, "/users/@me", false, 200)
    );
    let lines = debug_lines(&evs);
    assert!(
        lines.iter().any(|d| d.starts_with("hey ")
            && d.contains(" /users/@me 200: ")
            && d.contains("ms avg) | 1/1 left | Reset ")),
        "{lines:?}"
    );
    let disabled = client_with_rest(
        &server,
        RestOptions {
            disable_latency_compensation: true,
            ratelimiter_offset: 7,
            ..RestOptions::default()
        },
    );
    disabled.request_handler().request(get("/a")).await.unwrap();
    assert_eq!(disabled.request_handler().latency_ref().latency, 7);
}

// parity: RequestHandler.request:clock-offset-check, RequestHandler.request:clock-offset-warn
#[tokio::test]
async fn clock_offset() {
    let server = MockServer::start().await;
    let c = client_with_rest(
        &server,
        RestOptions {
            latency_threshold: 1000,
            ..RestOptions::default()
        },
    );
    let mut rx = c.subscribe();
    let ahead = httpdate::fmt_http_date(std::time::SystemTime::now() + Duration::from_secs(3600));
    server.respond(MockResponse::empty(204).header("date", &ahead));
    c.request_handler().request(get("/a")).await.unwrap();
    let l = c.request_handler().latency_ref();
    assert!(
        l.time_offset > 300_000,
        "one tenth of an hour folded in: {}",
        l.time_offset
    );
    assert!(l.last_time_offset_check > 0);
    server.respond(MockResponse::empty(204).header("date", &ahead));
    c.request_handler().request(get("/a")).await.unwrap();
    assert_eq!(
        c.request_handler().latency_ref().time_offset,
        l.time_offset,
        "checked at most every 5 s"
    );
    c.request_handler()
        .inner
        .latency_ref
        .lock()
        .unwrap()
        .last_time_offset_check = 0;
    server.respond(MockResponse::empty(204).header("date", &ahead));
    c.request_handler().request(get("/a")).await.unwrap();
    let warned = events(&mut rx).iter().any(|e| matches!(&**e, Event::Warn { message, .. } if message.starts_with(&format!("Your clock is {}ms behind Discord's server clock.", l.time_offset))));
    assert!(warned);
}

#[tokio::test]
async fn a_malformed_limit_header_never_blocks_the_route() {
    // Eris skips an empty header and stores `+header`: NaN never makes the bucket wait, 0.5 lets
    // one request through per window.
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler();
    for (route, value, limit) in [
        ("/l1", "", 1),
        ("/l2", "abc", u64::MAX),
        ("/l3", "0.5", 1),
        ("/l4", "2.5", 3),
    ] {
        server.respond(MockResponse::empty(204).header("x-ratelimit-limit", value));
        h.request(get(route)).await.unwrap();
        assert_eq!(h.ratelimit(route).unwrap().state().limit, limit, "{value:?}");
    }
    // The NaN route keeps answering.
    server.respond(MockResponse::empty(204));
    tokio::time::timeout(std::time::Duration::from_secs(2), h.request(get("/l2")))
        .await
        .expect("not blocked")
        .unwrap();
}

// parity: RequestHandler.request:ratelimit-limit-header, RequestHandler.request:remaining-header, RequestHandler.request:reset-after, RequestHandler.request:route-reset, RequestHandler.request:reset-absolute, RequestHandler.request:reset-now, RequestHandler.request:missing-headers-debug
#[tokio::test]
async fn rate_limit_headers() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let mut rx = c.subscribe();
    let h = c.request_handler();
    server.respond(
        MockResponse::empty(204)
            .header("x-ratelimit-limit", "5")
            .header("x-ratelimit-remaining", "4")
            .header("x-ratelimit-reset-after", "2.5"),
    );
    let before = now_ms();
    h.request(get("/r1")).await.unwrap();
    let s = h.ratelimit("/r1").unwrap().state();
    assert_eq!((s.limit, s.remaining), (5, 4));
    assert!(s.reset >= before + 2500 && s.reset <= now_ms() + 2500);
    server.respond(
        MockResponse::empty(204)
            .header("x-ratelimit-remaining", "abc")
            .header("x-ratelimit-reset", &format!("{}", (now_ms() + 60_000) / 1000)),
    );
    h.request(get("/r2")).await.unwrap();
    let s = h.ratelimit("/r2").unwrap().state();
    assert_eq!(s.remaining, 0, "non-numeric remaining");
    assert!(s.reset > now_ms() + 50_000);
    server.respond(MockResponse::empty(204));
    let t = now_ms();
    h.request(get("/r3")).await.unwrap();
    let s = h.ratelimit("/r3").unwrap().state();
    assert_eq!(s.remaining, 1, "missing remaining");
    assert!(s.reset >= t && s.reset <= now_ms());
    server.respond(MockResponse::empty(204).header("x-ratelimit-limit", "3"));
    h.request(RestRequest::new("POST", "/r4")).await.unwrap();
    server.respond(MockResponse::empty(204));
    h.request(RestRequest::new("POST", "/r4")).await.unwrap();
    let lines = debug_lines(&events(&mut rx));
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Missing ratelimit headers for SequentialBucket(")
                && l.contains("x-ratelimit-limit = undefined")),
        "{lines:?}"
    );
}

// parity: RequestHandler.request:reactions-reset-quirk
#[tokio::test]
async fn reaction_routes_reset_after_250_ms() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let date_secs = (now_ms() / 1000) + 1;
    let date = httpdate::fmt_http_date(std::time::UNIX_EPOCH + Duration::from_secs(date_secs as u64));
    server.respond(
        MockResponse::empty(204)
            .header("date", &date)
            .header("x-ratelimit-reset", &(date_secs + 1).to_string()),
    );
    let url = "/channels/123456789012345678/messages/123456789012345678/reactions/x";
    let before = now_ms();
    c.request_handler().request(get(url)).await.unwrap();
    let route = c.request_handler().routefy(url, "GET");
    assert!(route.ends_with("/reactions/:id"), "{route}");
    let s = c.request_handler().ratelimit(&route).unwrap().state();
    assert!(
        s.reset >= before + 250 && s.reset <= now_ms() + 250,
        "{} vs {before}",
        s.reset
    );
}

// parity: RequestHandler.request:global-ratelimit, RequestHandler.request:global-block-auth-only, RequestHandler.globalUnblock:release-in-order, RequestHandler.globalUnblock:flag-cleared-first
#[tokio::test]
async fn global_rate_limit_holds_authenticated_requests() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler().clone();
    server.respond(
        MockResponse::empty(204)
            .header("x-ratelimit-global", "true")
            .header("retry-after", "0.2"),
    );
    h.request(get("/first")).await.unwrap();
    assert!(h.global_block());
    let start = now_ms();
    let unauth = h.request(RestRequest::new("GET", "/open")).await;
    assert!(
        unauth.is_ok() && now_ms() - start < 150,
        "unauthenticated requests are not held"
    );
    let (a, b) = tokio::join!(h.request(get("/held/a")), h.request(get("/held/b")));
    assert!(a.is_ok() && b.is_ok());
    assert!(now_ms() - start >= 150, "held until the global retry-after");
    assert!(!h.global_block());
    let paths: Vec<String> = server.requests().iter().map(|r| r.path.clone()).collect();
    assert_eq!(&paths[2..], ["/api/v10/held/a", "/api/v10/held/b"], "released in order");
    h.set_global_block();
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    for n in 0..3 {
        let (o, h2) = (Arc::clone(&order), h.clone());
        lock(&h.inner.global).ready_queue.push_back(Box::new(move || {
            assert!(!h2.global_block(), "cleared before draining");
            o.lock().unwrap().push(n);
        }));
    }
    h.global_unblock();
    assert_eq!(*order.lock().unwrap(), vec![0, 1, 2]);
}

/// A request that sees the global block while the block is lifted is still released: the check
/// and the hold happen under the lock of the unblock.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_held_while_the_block_lifts_is_released() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    let h = c.request_handler().clone();
    for round in 0..200 {
        h.set_global_block();
        let requester = {
            let h = h.clone();
            tokio::spawn(async move { h.request(get(&format!("/race/{round}"))).await })
        };
        let unblocker = {
            let h = h.clone();
            tokio::spawn(async move { h.global_unblock() })
        };
        unblocker.await.unwrap();
        let sent = tokio::time::timeout(Duration::from_secs(5), requester).await;
        assert!(sent.is_ok(), "request {round} stayed held after the unblock");
    }
    assert_eq!(server.requests().len(), 200);
}

// parity: RequestHandler.request:timeout
#[tokio::test]
async fn timeouts() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let _silent = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((s, _)) = listener.accept().await {
            held.push(s);
        }
    });
    let server = MockServer::start().await;
    let c = crate::Client::new(
        "Bot t",
        crate::ClientOptions {
            rest: RestOptions {
                domain: format!("http://127.0.0.1:{port}"),
                request_timeout: 100,
                ..RestOptions::default()
            },
            ..crate::ClientOptions::default()
        },
    )
    .unwrap();
    drop(server);
    let err = c.request_handler().request(get("/slow")).await.unwrap_err();
    assert_eq!(err.to_string(), "Request timed out (>100ms) on GET /slow");
}

/// A server that answers every request with a chunked JSON body, `delay_ms` before the head and
/// between each of the `chunks` chunks.
async fn slow_server(delay_ms: u64, chunks: usize) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let pause = || tokio::time::sleep(std::time::Duration::from_millis(delay_ms));
                pause().await;
                let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ntransfer-encoding: chunked\r\n\r\n";
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(b"1\r\n[\r\n").await;
                for i in 0..chunks {
                    pause().await;
                    let part = if i == 0 { "1".to_string() } else { ",1".to_string() };
                    let _ = socket
                        .write_all(format!("{:x}\r\n{part}\r\n", part.len()).as_bytes())
                        .await;
                }
                let _ = socket.write_all(b"1\r\n]\r\n0\r\n\r\n").await;
            });
        }
    });
    port
}

fn client_on(port: u16, request_timeout: u64) -> crate::Client {
    crate::Client::new(
        "Bot t",
        crate::ClientOptions {
            rest: RestOptions {
                domain: format!("http://127.0.0.1:{port}"),
                request_timeout,
                ..RestOptions::default()
            },
            ..crate::ClientOptions::default()
        },
    )
    .unwrap()
}

#[tokio::test]
async fn the_timeout_counts_time_without_activity() {
    // Six steps of 80 ms (480 ms in all) under a 200 ms timeout: Node's socket timeout only
    // fires after 200 ms without anything moving, so the request succeeds.
    let port = slow_server(80, 5).await;
    let answer = client_on(port, 200)
        .request_handler()
        .request(get("/slow"))
        .await
        .unwrap();
    assert_eq!(answer, serde_json::json!([1, 1, 1, 1, 1]));
    // A 300 ms silence fails it.
    let port = slow_server(300, 1).await;
    let err = client_on(port, 200)
        .request_handler()
        .request(get("/slow"))
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "Request timed out (>200ms) on GET /slow");
    // 0 disables the timeout, as socket.setTimeout(0) does.
    let answer = client_on(port, 0)
        .request_handler()
        .request(get("/slow"))
        .await
        .unwrap();
    assert_eq!(answer, serde_json::json!([1]));
}

#[tokio::test]
async fn a_body_that_stalls_after_the_head_still_counts_the_response() {
    // Eris emits rawREST once the head arrives (Node's `response` event): a timeout while the
    // body streams only fails the request.
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let head =
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ntransfer-encoding: chunked\r\n\r\n1\r\n[\r\n";
            let _ = socket.write_all(head.as_bytes()).await;
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
    let client = client_on(port, 200);
    let mut events = client.subscribe();
    let err = client.request_handler().request(get("/slow")).await.unwrap_err();
    assert_eq!(err.to_string(), "Request timed out (>200ms) on GET /slow");
    let mut statuses = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let crate::events::Event::RawRest(raw) = &*event {
            statuses.push(raw.status);
        }
    }
    assert_eq!(statuses, vec![200]);
}

// parity: RequestHandler.request:https-target
#[tokio::test]
async fn an_agent_configures_the_connections() {
    let server = MockServer::start().await;
    let agent = HttpAgent {
        ca: vec![b"not a certificate".to_vec()],
        keep_alive_msecs: Some(1000),
        max_free_sockets: Some(2),
        free_socket_timeout: Some(5000),
        timeout: Some(3000),
    };
    let options = RestOptions {
        domain: server.domain(),
        agent: Some(agent),
        ..Default::default()
    };
    let c = client_with_rest(&server, options);
    server.respond_json(json!({ "ok": true }));
    let answer = c.request_handler().request(get("/gateway")).await.unwrap();
    assert_eq!(answer, json!({ "ok": true }), "an unparsable certificate is skipped");
    assert_eq!(server.single().path, "/api/v10/gateway");
    assert_eq!(
        c.request_handler().to_json()["options"]["agent"],
        json!({ "keepAliveMsecs": 1000, "maxFreeSockets": 2, "freeSocketTimeout": 5000, "timeout": 3000 })
    );
    assert!(
        crate::test_util::client().request_handler().to_json()["options"]
            .get("agent")
            .is_none(),
        "no agent by default"
    );
}

#[tokio::test]
async fn errors_carry_the_servers_reason_phrase() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    // Cloudflare's 520 has no standard phrase: Node's statusMessage is the one sent.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let _ = socket
                .write_all(b"HTTP/1.1 520 Origin Error\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}")
                .await;
        }
    });
    let c = client_on(port, 2000);
    let err = c.request_handler().request(get("/x")).await.unwrap_err();
    assert!(err.to_string().contains("520 Origin Error on GET /api/v10/x"), "{err}");
}

#[tokio::test]
async fn a_given_content_type_is_replaced_not_doubled() {
    let server = MockServer::start().await;
    let c = client_for(&server);
    server.respond_json(serde_json::json!({}));
    let mut request = RestRequest::new("POST", "/x").body(serde_json::json!({ "a": 1 }));
    request
        .options
        .headers
        .push(("content-type".into(), "text/plain".into()));
    c.request_handler().request(request).await.unwrap();
    let sent = server.single();
    assert_eq!(sent.header("content-type"), Some("application/json"));
    assert_eq!(
        sent.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .count(),
        1
    );
}

#[tokio::test]
async fn an_answer_without_date_still_counts_in_the_clock_offset() {
    // Eris's offset is NaN then: no warning, and the average takes it as 0, decaying toward 0.
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n{}")
                .await;
        }
    });
    let client = client_on(port, 0);
    {
        let mut l = client.request_handler().inner.latency_ref.lock().unwrap();
        l.time_offset = 300;
        l.time_offsets = std::iter::repeat_n(1000, 10).collect();
    }
    client.request_handler().request(get("/nodate")).await.unwrap();
    let l = client.request_handler().latency_ref();
    assert!(l.last_time_offset_check > 0);
    assert_eq!((l.time_offset, l.time_offsets.back().copied()), (300 - 100, Some(0)));
}
