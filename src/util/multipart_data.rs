//! `multipart/form-data` bodies (Eris's `MultipartData`), for requests that upload files.

use serde_json::Value;

/// The data of one form field.
#[derive(Debug, Clone, PartialEq)]
pub enum PartData {
    /// Binary data (a file): `application/octet-stream` unless the file name gives a type.
    Binary(Vec<u8>),
    /// A JSON value: objects, arrays and `null` are sent as JSON (`application/json`), strings,
    /// numbers and booleans as text.
    Value(Value),
}

/// A `multipart/form-data` body under construction.
#[derive(Debug, Clone)]
pub struct MultipartData {
    /// The boundary between parts: Eris's `----------------Eris` followed by 16 random
    /// characters, so that no part can contain it.
    pub boundary: String,
    bufs: Vec<Vec<u8>>,
}

impl Default for MultipartData {
    fn default() -> Self {
        Self::new()
    }
}

/// A field or file name with `"`, CR and LF percent-encoded, as browsers do, so that it can
/// neither end its header nor start another part.
fn escape(name: &str) -> String {
    name.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A")
}

impl MultipartData {
    /// An empty body with a fresh boundary.
    pub fn new() -> Self {
        let suffix: String = std::iter::repeat_with(fastrand::alphanumeric).take(16).collect();
        Self {
            boundary: format!("----------------Eris{suffix}"),
            bufs: Vec::new(),
        }
    }

    /// Appends a part. `None` data attaches nothing. A file name adds `filename` and, for
    /// png/apng/gif/jpg/jpeg/webp/svg/json/csv names, the matching `Content-Type`.
    pub fn attach(&mut self, field_name: &str, data: Option<PartData>, filename: Option<&str>) {
        let Some(data) = data else { return };
        let mut head = format!(
            "\r\n--{}\r\nContent-Disposition: form-data; name=\"{}\"",
            self.boundary,
            escape(field_name)
        );
        let mut content_type = None;
        if let Some(name) = filename.filter(|n| !n.is_empty()) {
            head.push_str(&format!("; filename=\"{}\"", escape(name)));
            content_type = type_of_name(name);
        }
        let bytes = match (&content_type, data) {
            (Some(t), data) => {
                head.push_str(&format!("\r\nContent-Type: {t}"));
                into_bytes(data)
            }
            (None, PartData::Binary(b)) => {
                head.push_str("\r\nContent-Type: application/octet-stream");
                b
            }
            (None, PartData::Value(v)) if v.is_object() || v.is_array() || v.is_null() => {
                head.push_str("\r\nContent-Type: application/json");
                v.to_string().into_bytes()
            }
            (None, PartData::Value(v)) => text_of(&v).into_bytes(),
        };
        head.push_str("\r\n\r\n");
        self.bufs.push(head.into_bytes());
        self.bufs.push(bytes);
    }

    /// Appends the closing boundary (no trailing line break) and returns the whole body.
    pub fn finish(mut self) -> Vec<u8> {
        self.bufs.push(format!("\r\n--{}--", self.boundary).into_bytes());
        self.bufs.concat()
    }
}

fn type_of_name(name: &str) -> Option<String> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" | "apng" | "gif" | "jpg" | "jpeg" | "webp" => format!("image/{ext}"),
        "svg" => "image/svg+xml".to_string(),
        "json" => "application/json".to_string(),
        "csv" => "text/csv".to_string(),
        _ => return None,
    })
}

fn into_bytes(data: PartData) -> Vec<u8> {
    match data {
        PartData::Binary(b) => b,
        PartData::Value(v) if v.is_object() || v.is_array() || v.is_null() => v.to_string().into_bytes(),
        PartData::Value(v) => text_of(&v).into_bytes(),
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(data: MultipartData) -> String {
        String::from_utf8(data.finish()).unwrap()
    }

    // parity: MultipartData.constructor:fixed-boundary, MultipartData.attach:part-header, MultipartData.attach:header-body-separator, MultipartData.attach:scalar-stringified, MultipartData.finish:closing-boundary
    #[test]
    fn text_fields_and_closing_boundary() {
        let mut d = MultipartData::new();
        let b = d.boundary.clone();
        assert!(b.starts_with("----------------Eris") && b.len() == 36, "{b}");
        assert_ne!(MultipartData::new().boundary, b, "a fresh boundary per body");
        d.attach("content", Some(PartData::Value(json!("hello"))), None);
        d.attach("n", Some(PartData::Value(json!(3))), None);
        assert_eq!(
            text(d),
            format!(
                "\r\n--{b}\r\nContent-Disposition: form-data; name=\"content\"\r\n\r\nhello\r\n--{b}\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\n3\r\n--{b}--"
            )
        );
    }

    // parity: MultipartData.attach:filename-param
    #[test]
    fn names_cannot_break_out_of_their_header() {
        let mut d = MultipartData::new();
        let b = d.boundary.clone();
        d.attach(
            "f\"\r\nX: 1",
            Some(PartData::Binary(b"x".to_vec())),
            Some("a\".png\r\n--injected"),
        );
        let s = text(d);
        assert!(
            s.contains("name=\"f%22%0D%0AX: 1\"; filename=\"a%22.png%0D%0A--injected\""),
            "{s}"
        );
        assert_eq!(s.matches(&format!("--{b}")).count(), 2, "one part and the end");
    }

    // parity: MultipartData.attach:undefined-skipped, MultipartData.attach:object-json, MultipartData.attach:binary-octet-stream
    #[test]
    fn skipped_json_and_binary_parts() {
        let mut d = MultipartData::new();
        d.attach("skipped", None, None);
        d.attach("payload_json", Some(PartData::Value(json!({ "a": 1 }))), None);
        d.attach("file", Some(PartData::Binary(vec![0, 1])), Some("data.bin"));
        let body = d.finish();
        let s = String::from_utf8_lossy(&body);
        assert!(!s.contains("skipped"));
        assert!(s.contains("name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{\"a\":1}"));
        assert!(s.contains(
            "name=\"file\"; filename=\"data.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n\u{0}\u{1}"
        ));
    }

    // parity: MultipartData.attach:filename-param, MultipartData.attach:image-types, MultipartData.attach:json-type, MultipartData.attach:csv-type, MultipartData.attach:unknown-extension
    #[test]
    fn types_from_file_names() {
        for (name, ty) in [
            ("a.PNG", Some("image/png")),
            ("a.apng", Some("image/apng")),
            ("a.gif", Some("image/gif")),
            ("a.jpg", Some("image/jpg")),
            ("a.jpeg", Some("image/jpeg")),
            ("a.webp", Some("image/webp")),
            ("a.svg", Some("image/svg+xml")),
            ("a.json", Some("application/json")),
            ("a.CSV", Some("text/csv")),
            ("a.txt", None),
        ] {
            let mut d = MultipartData::new();
            d.attach("f", Some(PartData::Value(json!("x"))), Some(name));
            let s = text(d);
            assert!(s.contains(&format!("name=\"f\"; filename=\"{name}\"")), "{s}");
            match ty {
                Some(t) => assert!(s.contains(&format!("\r\nContent-Type: {t}\r\n\r\nx")), "{s}"),
                None => assert!(!s.contains("Content-Type"), "{s}"),
            }
        }
    }
}
