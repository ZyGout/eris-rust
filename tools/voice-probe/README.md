# Voice feasibility probe

Checks every voice building block of the port for real, on the machine it runs on.
See PLAN.md, section "Voice feasibility study", for the results.

- Transport encryption: `aead_aes256_gcm_rtpsize` and `aead_xchacha20_poly1305_rtpsize` packets sealed in Rust are opened by Node's `crypto` and `@stablelib/xchacha20poly1305` (what Eris uses), and the reverse.
- Opus: `opus-pure` encodes a stream that libopus (through FFmpeg) decodes, and decodes a stream libopus encoded.
- DAVE: a Rust `davey` session and a Node `@snazzah/davey` session (Eris's binding) build one MLS group through a simulated voice-server external sender, then exchange end-to-end encrypted frames both ways and compare verification and privacy codes.
- FFmpeg pipe, UDP send and receive with IP discovery, TLS (rustls with ring) to discord.com, zlib-stream.

Requirements: `node` and `ffmpeg` on PATH, and the `node_modules` of an Eris checkout with its optional dependencies installed.

```sh
ERIS_NODE_MODULES=/path/to/eris/node_modules cargo run --release
```
