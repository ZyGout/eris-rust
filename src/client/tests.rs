//! Tests of the client helpers.

use super::*;

fn with_defaults(format: &str, size: u64) -> Client {
    Client::new(
        "Bot t",
        ClientOptions {
            default_image_format: format.to_string(),
            default_image_size: size,
            ..Default::default()
        },
    )
    .unwrap()
}

// parity: Client._formatImage:url, Client._formatImage:format-fallback, Client._formatImage:format-case-kept, Client._formatImage:size-fallback
#[test]
fn format_image() {
    let c = with_defaults("png", 256);
    assert_eq!(
        c.format_image("/icons/1/h", Some("webp"), Some(64)),
        "https://cdn.discordapp.com/icons/1/h.webp?size=64"
    );
    assert_eq!(
        c.format_image("/icons/1/h", Some("PNG"), Some(16)),
        "https://cdn.discordapp.com/icons/1/h.PNG?size=16",
        "case kept"
    );
    assert_eq!(
        c.format_image("/icons/1/h", None, None),
        "https://cdn.discordapp.com/icons/1/h.png?size=256"
    );
    assert_eq!(
        c.format_image("/icons/1/h", Some("bmp"), Some(4096)),
        "https://cdn.discordapp.com/icons/1/h.png?size=4096"
    );
    assert_eq!(
        c.format_image("/icons/1/a_h", Some("tiff"), None),
        "https://cdn.discordapp.com/icons/1/a_h.gif?size=256",
        "animated"
    );
    assert_eq!(
        c.format_image("/icons/1/a_h", None, None),
        "https://cdn.discordapp.com/icons/1/a_h.gif?size=256"
    );
    for size in [8, 100, 8192, 0] {
        assert!(
            c.format_image("/i", Some("jpg"), Some(size)).ends_with("?size=256"),
            "{size}"
        );
    }
}
