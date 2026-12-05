//! Tests of the REST errors.

use serde_json::json;

use super::*;

fn failed(status: u16, response: Value) -> FailedRequest {
    FailedRequest {
        method: "POST".to_string(),
        path: "/api/v10/channels/1/messages".to_string(),
        status,
        status_message: "Bad Request".to_string(),
        headers: vec![("x-ratelimit-limit".to_string(), "5".to_string())],
        response,
        backtrace: Backtrace::disabled(),
    }
}

// parity: DiscordHTTPError.constructor:code-is-status, DiscordHTTPError.constructor:message-format, DiscordHTTPError.constructor:message-field-errors, DiscordHTTPError.get:name:name-is-class, DiscordHTTPError.get:headers:headers-from-body
#[test]
fn http_error_message() {
    let e = DiscordHttpError::new(failed(
        400,
        json!({ "message": "m", "code": 1, "content": ["too long", 5], "nested": { "a": ["x"] } }),
    ));
    assert_eq!((e.code(), e.name()), (400, "DiscordHTTPError"));
    assert_eq!(
        e.message(),
        "400 Bad Request on POST /api/v10/channels/1/messages\n  content: too long\n  content: 5"
    );
    assert_eq!(
        e.headers(),
        &[("x-ratelimit-limit".to_string(), "5".to_string())],
        "the real response headers"
    );
    let plain = DiscordHttpError::new(failed(502, Value::Null));
    assert_eq!(plain.message(), "502 Bad Request on POST /api/v10/channels/1/messages");
}

// parity: DiscordHTTPError.constructor:non-enumerable, DiscordHTTPError.constructor:stack-chaining, DiscordRESTError.constructor:non-enumerable, DiscordRESTError.constructor:stack-chaining
#[test]
fn errors_display_name_and_message() {
    let http = DiscordHttpError::new(failed(502, Value::Null));
    assert_eq!(
        http.to_string(),
        "DiscordHTTPError: 502 Bad Request on POST /api/v10/channels/1/messages"
    );
    let rest = DiscordRestError::new(failed(403, json!({ "message": "Missing Permissions", "code": 50013 })));
    assert_eq!(rest.to_string(), "DiscordRESTError [50013]: Missing Permissions");
    assert_eq!(
        rest.request.response["code"], 50013,
        "the body stays on the request field"
    );
    assert_eq!(
        rest.request.backtrace.status(),
        std::backtrace::BacktraceStatus::Disabled
    );
}

// parity: DiscordHTTPError.flattenErrors:skip-message-code, DiscordHTTPError.flattenErrors:arrays-only, DiscordHTTPError.flattenErrors:prefix
#[test]
fn http_flatten_errors() {
    let body = json!({ "message": ["no"], "code": ["no"], "a": ["1", "2"], "b": { "c": ["x"] }, "d": "scalar" });
    assert_eq!(DiscordHttpError::flatten_errors(&body, ""), vec!["a: 1", "a: 2"]);
    assert_eq!(DiscordHttpError::flatten_errors(&body, "p."), vec!["p.a: 1", "p.a: 2"]);
    assert!(DiscordHttpError::flatten_errors(&json!([1]), "").is_empty());
}

// parity: DiscordRESTError.constructor:code-from-body, DiscordRESTError.constructor:message-default, DiscordRESTError.constructor:errors-object, DiscordRESTError.get:name:name-format, DiscordRESTError.get:headers:headers-from-body
#[test]
fn rest_error_message() {
    let body = json!({
        "code": 50035, "message": "Invalid Form Body",
        "errors": { "content": { "_errors": [{ "code": "BASE_TYPE_MAX_LENGTH", "message": "Too long" }] } }
    });
    let e = DiscordRestError::new(failed(400, body));
    assert_eq!((e.code(), e.name()), (50035, "DiscordRESTError [50035]".to_string()));
    assert_eq!(e.message(), "Invalid Form Body\n  content: Too long");
    assert_eq!(e.headers().len(), 1);
    for (code, expected) in [
        (json!("12"), 12),
        (json!(0), -1),
        (json!("x"), -1),
        (Value::Null, -1),
        (json!(true), 1),
    ] {
        assert_eq!(
            DiscordRestError::new(failed(400, json!({ "code": code }))).code(),
            expected
        );
    }
    assert_eq!(DiscordRestError::new(failed(400, json!({}))).message(), "Unknown error");
}

// parity: DiscordRESTError.constructor:errors-object-empty, DiscordRESTError.constructor:fallback-flatten-body
#[test]
fn rest_error_without_field_errors() {
    let empty = DiscordRestError::new(failed(400, json!({ "message": "m", "errors": { "x": 1 } })));
    assert_eq!(empty.message(), "m\n  ", "the indent stays");
    let fallback = DiscordRestError::new(failed(400, json!({ "message": "m", "ids": ["bad"] })));
    assert_eq!(fallback.message(), "m\n  ids: bad");
    let none = DiscordRestError::new(failed(400, json!({ "message": "m", "x": 1 })));
    assert_eq!(none.message(), "m");
}

// parity: DiscordRESTError.flattenErrors:skip-message-code, DiscordRESTError.flattenErrors:direct-errors, DiscordRESTError.flattenErrors:field-errors, DiscordRESTError.flattenErrors:array-field, DiscordRESTError.flattenErrors:recurse-objects, DiscordRESTError.flattenErrors:scalars-ignored
#[test]
fn rest_flatten_errors() {
    let errors = json!({
        "message": ["no"], "code": ["no"],
        "_errors": [{ "message": "top" }],
        "name": { "_errors": [{ "message": "Required" }] },
        "ids": ["a", "b"],
        "embeds": { "0": { "title": { "_errors": [{ "message": "Too long" }] } } },
        "files": { "1": { "name": { "_errors": [{ "message": "x" }] }, "_errors": [{ "message": "bad file" }] } },
        "flag": 3
    });
    assert_eq!(
        DiscordRestError::flatten_errors(&errors, ""),
        vec![
            "top",
            "name: Required",
            "ids: a",
            "ids: b",
            "embeds.0.title: Too long",
            "files.1: bad file"
        ],
        "a field with _errors stops the recursion"
    );
    assert_eq!(
        DiscordRestError::flatten_errors(&json!({ "_errors": [{ "message": "m" }] }), "p."),
        vec!["p.: m"]
    );
}

#[test]
fn errors_follow_javascript_key_order_and_text() {
    // for...in visits integer keys first, in ascending order; an array is walked by index.
    let errors = json!({ "name": ["n"], "10": ["ten"], "2": ["two"], "02": ["not an index"] });
    assert_eq!(
        DiscordRestError::flatten_errors(&errors, ""),
        vec!["2: two", "10: ten", "name: n", "02: not an index"]
    );
    assert_eq!(
        DiscordHttpError::flatten_errors(&errors, ""),
        vec!["2: two", "10: ten", "name: n", "02: not an index"]
    );
    assert_eq!(
        DiscordRestError::flatten_errors(&json!([{ "a": ["x"] }, ["y"]]), ""),
        vec!["0.a: x", "1: y"]
    );
    // A missing message is `undefined`; nulls inside a list join as empty strings; 1.0 is 1.
    assert_eq!(
        DiscordRestError::flatten_errors(&json!({ "f": { "_errors": [{}] }, "g": [[1.0, null, 2]] }), ""),
        vec!["f: undefined", "g: 1,,2"]
    );
}
