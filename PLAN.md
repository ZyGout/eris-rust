# Plan: porting @zygout/eris to Rust

Source: `@zygout/eris` 0.21.1, branch `dev`, commit `4e7d4871ea3188bc08f398dd28e99a2b7c405c36` (read only).
Target: a native Rust crate with the same reach (REST, gateway, cache, interactions, command framework, voice with DAVE) and the same spirit: light, few dependencies, one client.

This document was the stop point before any crate code was written. Everything above the "Design" heading is measured; the design below was approved on 2026-12-02 with the decisions of section 12.

## 1. Where things stand

| Step | Output | State |
|---|---|---|
| Inventory, extracted by AST (TypeScript compiler API 5.9.3 from the source's `node_modules`) | `tools/extract/extract.js` → `parity/inventory.json`, 17,635 entries with stable ids | done |
| Manual review list of the inventory (what the script cannot resolve statically) | 111 items, each with a status in `parity/review.toml` | done: all 111 `covered`, each pointing to the registry cases that specify it |
| Behavior registry, function by function | `parity/registry/lib/**/*.js.toml`: 79 files, 1,007 functions and 454 nested callbacks, timers and handlers, 3,520 edge cases (8 added with the command framework and 9 with voice, for divergences and security limits found while porting them) | done: every function read in full, 0 problems in the coverage check |
| Exclusions (deprecated, browser, ETF only) | `parity/excluded.toml`, one line per item with its reason | done: 511 entries and 75 registry cases, plus 17 deprecated-flagged entries kept with one behavior excluded |
| Voice feasibility study | section 7, `tools/voice-probe` | done: 19 of 19 checks pass on Windows, and in CI on Linux and Windows (`voice-probe` job) |

Re-running the extractor overwrites `inventory.json` only; the registry, `review.toml` and `excluded.toml` are written by hand (or by checked scripts) and are validated against the inventory by `cargo xtask parity`.

## 2. Inventory counts against your estimates

| What | Your estimate (regex) | Extraction | Explanation |
|---|---|---|---|
| index.d.ts classes | 68 | 68 | equal |
| index.d.ts interfaces | 374 | 374 | 369 interfaces + 5 event interfaces |
| index.d.ts type aliases | 174 | 174 | equal |
| Client public methods | 263 | 262 | your regex `^  name(...) {` also matches the constructor; 262 public + constructor = 263. Client.js also has 16 `_private` methods and 3 getters, all inventoried |
| Client documented options | 40 | 40 | the 40 `@arg options.*` tags: 28 top-level options, 4 under `allowedMentions`, 8 under `rest` (54 `option` entries in all, with ShardManager, RequestHandler and CommandClient options and every default value) |
| Endpoints | 187 | 187 | 165 functions + 22 constants (21 of them CDN paths) |
| Top-level constants | 103 | 103 | 100 groups + 3 scalars; 704 values |
| Gateway events dispatched in Shard.js | 77 | 79 | the regex misses `case "RESUMED":` (it falls through into READY, no brace) and `case "VOICE_STATE_UPDATE": {` (a comment follows the brace). 80 `dispatch` entries = 79 named cases + `default` |
| Documented events | 118 (96 Client, 15 VoiceConnection, 3 Shard, 3 SharedStream, 1 VoiceDataStream) | 118, same split | equal |
| Files in lib/ | 81 | 81 | Constants.js and rest/Endpoints.js hold only data (covered by the constant and endpoint entries), so the registry has 79 files |
| Methods and functions | about 980 | 1,007 (+454 nested) | 849 methods, 71 constructors, 68 getters, 15 functions, 4 static methods; the regex misses getters, statics and module functions. The 454 nested ones (190 callbacks, 175 array callbacks, 40 event handlers, 28 timers, 19 nested functions, 2 object functions) carry behavior and are in the registry too |
| `@arg` tags | 3,360 | 3,360 | equal |
| `@prop` tags | 1,170 | 1,170 | equal |

Entries by kind: `js.jsdoc_arg` 3360, `js.param_access` 1808, `dts.field` 1789, `js.function` 1461, `dts.param` 1363, `js.jsdoc_prop` 1170, `dts.constant` 807, `dts.method` 779, `dts.property` 740, `const.value` 704, `js.field_assign` 546, `dts.interface` 369, `js.require` 329, `js.emit` 297, `js.rest_call` 254, `dts.event_arg` 193, `endpoint` 187, `dts.type` 174, `js.throw` 152, `js.jsdoc_event` 118, `dts.event` 117, `const.group` 100, `js.module_export` 80, `dispatch` 80, `js.class` 77, `export.cjs` 73, `export.esm` 72, `dts.class` 68, `const.element` 56, `option` 54, `dts.constructor` 46, `opcode` 42, `dts.type_literal` 36, `closecode` 33, `dts.param_field` 27, `js.defaults` 15, `dts.import` 9, `dts.type_field` 9, `dts.property_field` 7, `const.late_assignment` 7, `js.static_prop` 6, `dts.event_interface` 5, `httpstatus` 5, `dts.const` 3, `const.scalar` 3, `js.field_default` 3, `dts.function` 1, `dts.export` 1. Manual review: 111.

The 111 manual-review items: 34 REST bodies passed through from a parameter or built dynamically, 18 REST bodies built by an expression, 8 URLs composed around an endpoint (query strings, token or not), 4 URLs that do not come from Endpoints (2 in Client.js, the 2 retries of RequestHandler), 2 calls with a non-literal HTTP method (the same 2 retries), 45 dynamic property accesses (key tables, array indexes, byte reads). For REST items the registry entry of the function lists every body or query field in snake_case; six entries were completed during this review (createInteractionResponse, editWebhookMessage and getMessages had no explicit field list; createMessage, editMessage and createThread lacked their `eris-extra-keys` case).

## 3. Crate name

Chosen: **`eris-rust`** (library name `eris_rust`), free on crates.io on 2026-12-02, same name as the GitHub repository.

- `eris` is taken (0.0.1 "A Minimal Discord API", last updated 2019).
- `eris-rs` / `eris_rs` is taken (an unrelated storage encoding).

Nothing is published to crates.io without an explicit go-ahead.

# Design (proposal)

## 4. Repository and module layout

One crate, as Eris is one package, plus an `xtask` helper in the same workspace.

```
Cargo.toml              workspace + the eris-rust package
src/
  lib.rs                re-exports; #![forbid(unsafe_code)]
  client/               Client (cheap clone handle), ClientOptions, the REST methods of Client.js grouped by area
  rest/                 RequestHandler, route buckets, latency and clock-offset tracking, multipart (MultipartData),
                        Endpoints, error decoding
  gateway/              Shard, ShardManager, identify/resume/heartbeat, send buckets, dispatch (one handler per event),
                        zlib-stream (feature)
  cache/                Cache, Collection, channelGuildMap/threadGuildMap/guildShardMap/dmChannelMap
  structures/           one module per lib/structures file; Channel and Interaction enums
  events.rs             Event enum and one payload struct per event
  constants.rs          every group and value of Constants.js
  error.rs              the public Error type
  util/                 Bucket, SequentialBucket, snowflake ids, timestamps, image URL helpers
  voice/                (feature "voice") VoiceConnection, VoiceConnectionManager, SharedStream, Piper, VoiceDataStream,
                        streams (DCA, Ogg, WebM, PCM/Opus, volume, FFmpeg), DAVE glue
  command/              (feature "command") CommandClient, Command
  guides.rs             (documentation only) the guides, one module per file of docs/guides/, compiled as doctests
examples/               Eris's ten examples as Rust bots (voice and command ones behind their feature)
docs/guides/            the twelve guides, in Markdown, included by src/guides.rs
xtask/                  cargo xtask parity | gen | extract
tests/                  generated/ (REST requests, events, constants), support/ (mock HTTP and WebSocket servers,
                        simulated voice server), one file per area for the registry cases
parity/                 inventory.json, registry/, review.toml, excluded.toml, milestones.toml, status/, fixtures/, calls.toml
tools/extract/          the AST extractor (Node, TypeScript compiler API)
tools/voice-probe/      the feasibility probe (standalone, not in the workspace)
```

## 5. Cargo features

| Feature | Enables | Extra dependencies |
|---|---|---|
| (none, default) | Client, REST, gateway with sharding, cache, structures, interactions and components | base only |
| `compression` | `compress: true` (zlib-stream on the gateway); without the feature the option does not exist, so it cannot be set by mistake | none: `flate2` is already a base dependency because REST answers can be gzip or deflate encoded (Eris sends `Accept-Encoding: gzip,deflate`) |
| `voice` | voice connections, playback, receive, DAVE | `davey`, `opus-pure`, `aes-gcm`, `chacha20poly1305`, tokio `net`/`process` parts |
| `command` | CommandClient and Command | none |

A bot without `voice` compiles no audio or voice-crypto crate (TLS for HTTPS and WSS is not voice crypto).

## 6. Dependencies kept, and why

All measured on this Windows machine (Rust 1.98.1 stable, MSVC toolchain): none needs cmake, nasm, OpenSSL or any library installed by hand. `ring` compiles a little C and assembly with the C compiler that the MSVC toolchain already requires for linking; on Linux it uses the system C compiler.

| Crate | Version (date) | Role | Why this one |
|---|---|---|---|
| tokio | 1.54.1 (2026-10-21) | runtime, timers, TCP/UDP, processes | your decision |
| hyper + hyper-util + http-body-util | 1.13.0 (2026-11-23), 0.1.21, 0.1.5 | REST client | low level: the rate limiter, multipart, retries and latency tracking of RequestHandler are ported as is, so reqwest's extra layers are not needed |
| hyper-rustls (ring) | 0.27.10 (2026-09-20) | HTTPS | tested against discord.com |
| tokio-tungstenite (handshake only) + tokio-rustls (ring) + futures-util | 0.30.0 (2026-07-11), 0.26.6, 0.3.34 | gateway and voice WebSocket | the shard opens the TCP stream and its TLS itself (same roots and extra certificates as REST), then hands it to tokio-tungstenite, so its TLS features and their webpki-roots 0.26 are not pulled; tested against the real gateway (HELLO received) |
| rustls (ring provider) + webpki-roots | 0.23.47, 1.0.12 | TLS | the default aws-lc-rs provider needs cmake and nasm on Windows; ring does not |
| serde + serde_json | 1.0.229, 1.0.154 | payloads | |
| bitflags | 2.13.2 | permissions, intents, flags | your design default |
| flate2 (miniz_oxide backend) | 1.1.11 | gzip/deflate REST answers, zlib-stream | pure Rust backend; zlib-stream with a shared context and sync flush tested |
| httpdate | 1.0.3 (2023-08-13, stable and complete) | the `Date` header used for clock-offset correction | tiny, no dependencies |
| fastrand | 2.5.0 (2026-07-19) | 502 retry jitter, random response picks of Command | tiny, no dependencies |
| regex-lite | 0.1 | the route and mention patterns of RequestHandler and Message | no Unicode tables, small |
| regex (`unicode-gencat` and `unicode-script` only) | 1.13.2 | the check of chat input command names, `^[-_\p{L}\p{N}\p{sc=Deva}\p{sc=Thai}]{1,32}$` | regex-lite has no Unicode classes; only the general category and script tables are compiled |

Voice (feature `voice`):

| Crate | Version (date) | Role |
|---|---|---|
| davey | 0.2.0 (2026-11-02), MIT | DAVE: MLS group, key ratchets, frame encryption, transitions, verification codes |
| opus-pure | 0.2.6 (2026-11-30), BSD-3-Clause | Opus encoder and decoder, pure Rust, no dependencies |
| aes-gcm | 0.11.1 (2026-08-21) | `aead_aes256_gcm_rtpsize` |
| chacha20poly1305 | 0.11.0 (2026-06-28) | `aead_xchacha20_poly1305_rtpsize` |

Timestamps (ISO 8601 from Discord) are parsed by a small, fully tested function rather than a date crate: Eris only turns them into milliseconds.

Development only: `openmls` 0.8, `openmls_basic_credential` 0.5, `openmls_rust_crypto` 0.5 to play the voice server's external sender in DAVE tests; mock servers reuse hyper and tokio-tungstenite.

Rejected, with the reason:

- `opus` 0.4 / `audiopus_sys` / `opusic-sys`: building the bundled libopus needs cmake, which is not installed here (your constraint: no manual installation).
- `opus1` 0.3: requires Rust 1.98 exactly (no margin), younger than opus-pure.
- reqwest 0.13: more dependencies for features the port does not use.
- native-tls / OpenSSL: a system library on Linux.
- flate2's zlib-ng backend: needs cmake.

## 7. Voice feasibility study

Every check ran for real on this Windows machine with `tools/voice-probe` (`cargo run --release`, node 24.2.0 and FFmpeg with libopus on PATH). Node-side checks use the `node_modules` of the Eris checkout, read only.

| Brick | Crate(s) | Maintenance | Native dependencies | Windows build | Check, against what | Result |
|---|---|---|---|---|---|---|
| Transport encryption, `aead_aes256_gcm_rtpsize` | aes-gcm 0.11 (RustCrypto) | active org, release 2026-08 | none | yes | 8 packets sealed in Rust (RTP header with and without extension as additional data, 4-byte nonce suffix, counter up to 2^32-1) opened by Node `crypto` (what Eris uses); 6 Node packets opened in Rust; tampered header rejected | pass |
| Transport encryption, `aead_xchacha20_poly1305_rtpsize` | chacha20poly1305 0.11 | release 2026-06 | none | yes | same, against `@stablelib/xchacha20poly1305` (what Eris uses) | pass |
| Opus encode | opus-pure 0.2.6 | release 2026-11-30, 410k recent downloads | none | yes | 2 s stereo 440/660 Hz, 20 ms frames at 64 kbit/s, written to Ogg, decoded by libopus through FFmpeg: 440 Hz share 1.000 left, 660 Hz 1.000 right | pass |
| Opus decode | opus-pure | | | | an Ogg Opus file encoded by libopus (FFmpeg) decoded in Rust: 101 packets, 440 Hz share 0.990; Eris's silence frame F8 FF FE decodes to 960 zero samples; s16 encode of one 3840-byte chunk | pass |
| DAVE / MLS | davey 0.2.0 (same crate as `@snazzah/davey` 0.2.0, which Eris loads; that package is its Node binding) | release 2026-11-02, active | none (openmls with RustCrypto) | yes | a Rust session and a Node `@snazzah/davey` session form one MLS group through a simulated voice-server external sender (proposal, commit, welcome, transition 0); Node decrypts a Rust frame, Rust decrypts a Node frame; verification codes and voice privacy codes are identical on both sides; the silence frame passes through unencrypted; a transition to protocol 0 executes and enables passthrough | pass |
| FFmpeg pipeline | tokio::process | | FFmpeg at run time, as in Eris | yes | 1 s of PCM read from FFmpeg's stdout | pass |
| UDP send and receive | tokio::net::UdpSocket | | none | yes | 50 frames: PCM → Opus → AES-GCM RTP packet → UDP → decrypt → decode; 74-byte IP discovery request and answer (address up to the zero byte, port big-endian) | pass |
| Gateway stack | rustls (ring), tokio-tungstenite, hyper-rustls, flate2 | | none | yes | TLS 1.3 to discord.com, `GET /api/v10/gateway` 200, HELLO (op 10) received from the real gateway, zlib-stream round trip | pass |

Eris's DAVE calls and their davey equivalents, all present in davey 0.2.0: `new DAVESession` → `DaveSession::new`, `reinit`, `reset`, `setExternalSender` → `set_external_sender`, `getSerializedKeyPackage` → `create_key_package`, `processProposals` → `process_proposals` (APPEND/REVOKE, recognized users), `processWelcome`, `processCommit`, `prepareTransition`, `executeTransition`, `setPassthroughMode`, `canPassthrough`, `encryptOpus` → `encrypt_opus`, `decrypt`, `getVerificationCode`, `voicePrivacyCode`, `ready` → `is_ready`, `DAVE_PROTOCOL_VERSION` (1).

Conclusion: DAVE can be implemented in full with davey, as the protocol specifies and as VoiceConnection.js handles it. The session logic of VoiceConnection.js (binary opcodes 21 to 31, transitions, epoch 1 re-initialisation, downgrade and upgrade with the 10 s passthrough, decryption-failure tolerance of 36 with recovery through `DAVE_MLS_INVALID_COMMIT_WELCOME`) is ported on top of it and tested against a simulated voice server that plays the external sender with openmls.

Verified since, and where:

- Linux build: CI builds, lints and tests the `voice` feature on `ubuntu-latest` and `windows-latest` with FFmpeg installed, and the `voice-probe` job runs the interop checks above against Node `@snazzah/davey` 0.2.0, `@stablelib/xchacha20poly1305` and FFmpeg on both.
- Epoch changes with three members, revocation and recovery: the simulated voice server of the test suite (`src/voice/voice_connection/tests/dave.rs`) plays the external sender with openmls. A third member joins an established group, then a member is revoked and can no longer decrypt the bot's audio. Invalid transitions and decryption failures recover through `DAVE_MLS_INVALID_COMMIT_WELCOME`.
- A real voice channel, on 2026-12-03: `tests/live_voice.rs` (ignored) with your test bot. The bot joins an end-to-end encrypted call (DAVE protocol 1, `aead_aes256_gcm_rtpsize`), plays through FFmpeg, PCM encoded in Rust and a shared stream, moves (Discord closes the voice gateway with 4014 or 4022 and gives another server, and the connection reconnects) and leaves. Alone in a call, the bot's DAVE group stays pending: Discord only forms it when another member joins, so the audio frames are dropped until then, as in Eris. With `DISCORD_INTERACTIVE=1`, a person joined: the group formed through Discord's proposals and welcome, with transition 0. The bot received, decrypted and decoded that person's voice, then played the tones to them end-to-end encrypted.

## 8. Design

### 8.1 Client

`Client` is a cheap clone handle (`Arc` inside) owning the REST handler, the shard manager and the cache. `Client::new(token, ClientOptions)` then `client.connect().await`. Every Client.js method keeps its name in snake_case (`createMessage` → `create_message`) and returns `Result<_, Error>`. JavaScript overloads and positional legacy arguments become one options struct per method (`GetMessagesOptions { limit, before, after, around }`), each field documented with its Eris name.

### 8.2 Events

One `Event` enum, one variant per Eris event (the 96 Client events, same names in UpperCamelCase: `messageCreate` → `Event::MessageCreate`), each with a payload struct. Update events carry the old state exactly as Eris passes it (`oldMessage`, `oldGuild`, `oldMember`... are the old-field structs of index.d.ts), as `Option` when it depends on the cache. Unknown dispatch types arrive as `Event::Unknown { packet, shard_id }` and never close the shard; `RawWs`, `RawRest`, `Debug`, `Warn`, `Error` keep Eris's diagnostics.

Delivery: `client.subscribe()` returns a receiver of `Arc<Event>`; each subscriber gets every event in order (unbounded fan-out, nothing dropped, several subscribers allowed, like several listeners on an EventEmitter; dropping the receiver is `off`). `shard.subscribe()` gives a shard's `ShardEvent`s: its own `Ready`, `Resume` and `Disconnect`, plus every event it emits for the client as `ShardEvent::Client`. Voice connections (15), shared streams (3) and voice data streams (1) get the same `subscribe()`.

### 8.3 Cache and concurrency

The cache is shared by all shards and all user tasks. Model:

- Each cached collection is a `Collection<Id, T>`: a cheap clone handle around a `std::sync::RwLock<IndexMap<Id, Arc<T>>>`, with Eris's methods (`get`, `add`, `update`, `remove`, `find`, `filter`, `map`, `random`, `some`, `every`, `reduce`, and the `limit` used for `messageLimit`).
- Reads return `Arc<T>` snapshots. Lock guards never leave the `Collection` methods, so no lock can be held across an `.await`: the API has no way to return one, and `std::sync` guards are not `Send`, so code that tried would not compile in a spawned task. A compile-fail doc test checks it.
- Writes (only the dispatch handlers and the REST methods that update the cache, as in Eris) replace an entity's `Arc` with an updated copy. Nested collections (a guild's members, channels, roles) are handles, so updating a guild copies its own fields only.
- The id maps (`channelGuildMap`, `threadGuildMap`, `guildShardMap`, `dmChannelMap`) are maps in the same model.

### 8.4 Structures

Plain structs with public fields named after Eris's properties in snake_case, built from Discord payloads (serde) and updated by `update` methods that follow Eris's partial updates. `to_json()` returns the same shape as Eris's `toJSON()`. Getters (`created_at`, `jump_link`, `clean_content`, `avatar_url`, `mention`...) are methods.

Methods that call REST keep Eris's form: `message.delete(reason).await`. Like Eris's `_client`, every structure built by the client carries a client handle, a `Weak` reference to the client's shared state:

- no reference cycle (client → cache → structure holds no strong reference back), so dropping the last `Client` frees everything;
- the handle is skipped by serde, `Debug`, `PartialEq` and `to_json()`;
- structures are built from payloads by constructors that take the client, as in Eris (`Message::new(data, &client)`), not by plain deserialization;
- calling a REST method after the client is gone, or on a structure built without a client, returns `Error::ClientDropped` instead of panicking.

### 8.5 Hierarchies

`Channel` and `Interaction` are enums with one variant per Eris class (`Channel::Text(TextChannel)`, `Channel::Voice(...)`, ..., `Channel::Unknown(...)`, as `Channel.from` decides; `Interaction::Ping`, `Command`, `Component`, `Autocomplete`, `ModalSubmit`, `Unknown`). Common fields are reachable without a match through methods on the enum (`id()`, `kind()`, `guild_id()`, `name()`...); textable channels share their methods through a trait.

### 8.6 Identifiers, flags and constants

- `GuildId`, `ChannelId`, `UserId`, `MessageId`, `RoleId`... are newtypes over `u64`, serialized as JSON strings and read from strings or numbers. Tests check both directions.
- `Permission` bit fields are bitflags over `u64`, serialized as strings. Intents are bitflags.
- Constants become enums. Every enum read from Discord has an `Unknown(raw)` variant that keeps the raw value. Unknown fields are ignored, and an unknown type never fails deserialization.

### 8.7 Errors

There is a single public `Error` enum:

- `Rest(DiscordRestError)`: Discord's JSON code and message, the flattened field errors, and the method, URL and status.
- `Http(DiscordHttpError)`
- `RateLimited`
- `Gateway`: the close code and its reason.
- `Voice`
- `Timeout`
- `Io`
- `Json`
- `Closed`

Eris's own error messages are kept word for word wherever the registry records them.

### 8.8 Options

`ClientOptions`, `RestOptions`, `CommandClientOptions` and per-method options are structs that implement `Default`, with the same defaults as Eris. Builder methods cover the long ones.

### 8.9 Divergences from Eris

The registry records every place where the port does not do what Eris does. Each record says what Eris does and what the port does instead, and there are three tables:

- **Appendix A: 137 divergences.** Most are Eris crashes (a TypeError on an uncached object, an infinite loop on a malformed IP discovery answer, NaN values, unhandled rejections) that the port turns into an `Error` or a `None`. The others follow the current Discord API where Eris contradicts it, as you asked.
- **Appendix B: 104 notes on Rust mappings.** These are places where a JavaScript mechanism has no direct equivalent, such as `undefined`, `util.inspect`, `EventEmitter` streams or optional npm packages.
- **Appendix C: 17 functions that send only Discord's keys.** In these functions Eris sends the caller's whole camelCase object along with the snake_case keys; the port sends only the snake_case keys.

### 8.10 Porting conventions (as built)

- **Structures** (`src/structures/<eris_file>.rs`) are declared with `structure!` (struct, `Clone`, a `Debug` that hides absent `Option`s and the client handle) and `display_id!` (`[Name id]`). Eris inheritance is a `base` field plus `inherits!` (`Deref`/`DerefMut` to the parent), so inherited fields read the same way (`text_channel.name`).
- **Payloads** are read from `serde_json::Value` with `util::json` (`has`, `string`, `uint`, `id`, `timestamp`, `typed`...), mirroring Eris's `data.x !== undefined` tests: `new(data, ...)` then `update(data)`, each field changing only when present. Unknown fields are ignored; a value of an unexpected type reads as absent.
- **Names**: Eris properties in `snake_case`, `ID` becoming `_id`, `type` becoming `kind`; Eris getters become methods of the same name (`avatarURL` -> `avatar_url()`); a getter that needs the client returns `Result` (`Error::ClientDropped` without client).
- **References**: where Eris keeps another object (`message.channel`, `member.guild`), the port keeps its id and offers a method that reads the cache.
- **Timestamps** are Unix milliseconds (`u64`); one Eris would parse to `NaN` is `None`.
- **Caches**: `util::collection::Collection` with the `Cached`/`FromPayload` traits (`FromPayload::build` is Eris's constructor and may fail like it); `ToJson` gives Eris's `toJSON` form.
- **Data types** of `index.d.ts` that are not classes live in `src/types/<domain>.rs`: raw Discord objects keep Discord's keys, objects Eris converts serialize with Eris's keys.
- **URLs**: every argument of a REST or client path is one path segment (`/`, `\`, `?`, `#` and dot segments are percent-encoded, and so are the `%` of an argument whose percent-decoding is a dot segment, which a normalizing server or proxy would otherwise resolve), so a string argument such as an invite code or a reaction cannot lead a request to another endpoint; Eris inserts them as given. Encoded reserved characters (`%2F`...) stay as they are: Discord reads them as data, and the reaction and identity arguments are encoded on purpose.
- **Tests** sit next to the code (`#[cfg(test)] mod tests`) or in `tests/`; each one names what it proves in a `// parity: <function>:<case>` comment. `crate::test_util::client()` gives a client with default options.
- **Gateway**: a `Shard` is a handle whose state sits behind one lock; every entry point (a user call, a message or a close of its WebSocket, a timer) runs Eris's logic with the lock held, as Eris's single thread does, and what calls back into the shard (the shard manager's queue) runs once it is released. The ready, connecting, status and session flags the shard manager reads are kept outside the lock. Timers carry a number and do nothing once their slot holds another one (Eris's `clearTimeout` and `clearInterval`); dropping a timer cancels it. A WebSocket reports with a generation number, and the reports of a socket the shard dropped are ignored (Eris removes its listeners). The dispatch handlers (`src/gateway/dispatch/`) change cached objects in place through `Collection::modify` and `Client::modify_channel`, and the events carry `Arc` snapshots; what Eris passes as `{ id }` for an uncached object is a `PossiblyUncached` value.
- **Gateway tests**: `gateway::test_support` has a mock gateway (a local WebSocket server whose connections the test drives), a socket-less shard that records what it sends, and the event collectors; the dispatch tests start from one cache (`gateway/dispatch/tests/world.rs`) and feed the fixtures of `parity/fixtures/events/`. `tests/live_gateway.rs` (ignored) runs against Discord with `DISCORD_TOKEN`.
- **Voice** (`src/voice/`, feature `voice`):
  - A `VoiceConnection` is a handle whose state sits behind one lock, like a shard. Its WebSocket, UDP socket, timers and player report into it, and it emits its events once the lock is released. Events go through an `Emitter`: streams for the user, plus synchronous hooks where Eris attaches listeners between its own objects.
  - UDP packets are sent from a non-blocking clone of the socket. Only datagrams from the voice server's address are read.
  - Transport encryption: `aes-gcm` and `chacha20poly1305`. DAVE: `davey`, whose calls on received MLS data run under `catch_unwind`, since a malformed message can trip a debug assertion in its TLS codec.
  - The `Piper` runs one task per playback: the source (file, URL through the client's HTTP agent, byte stream or Opus packets), FFmpeg through `tokio::process` when needed, then the demuxers. The demuxers are synchronous push parsers with size limits. Backpressure goes through Eris's `BaseTransformer` callback.
  - `VoiceConnectionManager` settles joins from the connection's events. The shard hands `VOICE_SERVER_UPDATE`, the bot's own voice state and deleted guilds to it only after releasing its lock, because voice connections send on the shard.
  - `SharedStream` drives the counters and frames of several connections.
  - Tests run against a simulated voice server: the mock gateway, a UDP socket that answers IP discovery and opens the RTP packets, and an openmls external sender. `tests/live_voice.rs` (ignored) joins, plays, moves and leaves with `DISCORD_TOKEN`. With `DISCORD_INTERACTIVE=1` it first waits for someone to join, so the DAVE group forms, then receives their voice and plays to them.
- **Command framework** (`src/command/`, feature `command`): `CommandClient` wraps a `Client` and dereferences to it. It subscribes to the client's events when it is built inside a Tokio runtime (otherwise at `connect`) and handles them in one task, as Eris's listeners: the first `shardPreReady` at once, each `messageCreate` and reaction event in a task of its own. `Command` is a cheap clone handle whose options are fixed when it is built; aliases and subcommands are added through the registration methods, and a subcommand keeps a weak link to its parent. Generators, requirements, replies and the `preCommand` and `postCheck` hooks are `Send + Sync` closures returning futures; `postExecution` and `postCommand` are plain functions, since Eris does not await them. The typed options make Eris's checks of JavaScript types unnecessary. Eris's `msg.prefix` and `msg.command` ride on a `CommandMessage` next to the shared `Arc<Message>`, whose clones share the command as Eris's properties belong to one object. The replies and deletions Eris does not await are spawned, and their failures are emitted as `error`. Timers start when they are created and are cancelled by number, as the gateway's. Tests (`src/command/tests/`) run on a small cache with the mock HTTP server; `tests/live_commands.rs` (ignored) runs against Discord with `DISCORD_TOKEN`, the bot sending its own commands.

## 9. Exclusions

Only your three categories are excluded. Everything excluded stays in the inventory and is listed one by one in `parity/excluded.toml`:

| Category | Inventory entries | Registry cases |
|---|---|---|
| deprecated | 447 | 74 |
| browser (BrowserWebSocket) | 62 | 1 |
| etf (erlpack) | 2 | 0 |

- **Deprecated entries.** The 447 entries cover:
  - the 245 entries flagged deprecated by the extractor (index.d.ts `@deprecated`, JSDoc `[DEPRECATED]`), with their parameters;
  - 12 functions deprecated as a whole, with all their nested code, and `emitDeprecation` (section 12), with its export and the 3 requires that load it;
  - 2 endpoints used only by those functions (`GUILD_MEMBER_NICK`, `OAUTH2_USERINFO`);
  - the top-level `agent`, `latencyThreshold` and `ratelimiterOffset` client options (moved under `rest`) and the `forceQueueing` handler option;
  - `OpenIDUserInfo` and its fields, which only type the result of the deprecated `getOpenIDUserInfo`;
  - the `shardPreReady` listener of the `RequestHandler` constructor, only reachable through `forceQueueing`, which only the deprecated `(client, forceQueueing)` constructor sets (`RequestHandlerOptions` has no such option);
  - the code that only fills a deprecated property (`Guild.nsfw`, `Invite.stageInstance`, `Message.interaction`, `Message.stickers`, `ApplicationCommand.dmPermission` and `.defaultPermission`): its assignments, the payload reads that feed them and the nested functions that build them, named one by one, with the documented sub-properties of those properties and the two interfaces whose only use is to type them (`InviteStageInstance`, `MessageInteraction`).
- **Constants.** A deprecated constant that is an alias keeps its current name with the same value. A deprecated value with no current name (`InteractionResponseTypes.PREMIUM_REQUIRED`, `AutoModerationTriggerTypes.HARMFUL_LINK`...) still deserializes, as `Unknown(raw)`.
- **Entries flagged but ported.** For 17 entries the flag concerns only one behavior. The entry is ported and only that behavior is excluded:
  - 14 "options may be a number (deprecated behavior)" arguments;
  - the top-level `requestTimeout`, whose REST fallback is excluded while it still times gateway requests;
  - `cleanContent`, which loses only the deprecated zero-width-space escaping;
  - the `token` argument, where nothing is removed because "prefix-less tokens are deprecated" has no code path of its own.
- **getInvite.** index.d.ts marks only the `withCounts: true` overloads deprecated, while the JSDoc does not mark `withCounts`. The overload signatures are excluded, and `with_counts` is kept.

## 10. Parity control: `cargo xtask parity`

Files:

| File | Contents |
|---|---|
| `parity/inventory.json` | generated by `tools/extract/extract.js`, never edited by hand |
| `parity/registry/` | the behavior of every function, one edge case per line |
| `parity/review.toml` | the 111 manual-review statuses |
| `parity/excluded.toml` | exclusions, each with its reason |
| `parity/milestones.toml` | the milestone of every entry and case: ordered regex rules on an anchor (the entry's top-level function, class, file or d.ts name), entry rules on the id for the few entries whose anchor, shared with their class, does not tell (`Message.command` and `.prefix`, set by the command framework; the webhook methods index.d.ts declares on `TextChannel` and `VoiceChannel` but the JavaScript classes lack), plus a few case-level rules; `current` names the last finished milestone |
| `parity/status/*.toml` | `[[done]]` records: the inventory `ids` they finish, the `rust` symbols that implement them, and the `tests` that prove them (`<test target>::<test path>`) |

Hand-written tests name what they cover in a `// parity: <ref>` comment just above the test function, where `<ref>` is a registry case (`<function>:<case>`, the function being a full id or the unique part after `#`), `dispatch:<EVENT>` or `endpoint:<NAME>`. One test may cover several references, and one reference may be covered by several tests.

The command:

1. Builds the test binaries of the crate (`cargo test --no-run --all-features`) and runs each of them, reading libtest's result line for every test. An ignored or filtered test counts as absent. The CI also runs the test suite on the feature combinations.
2. Builds an index of the crate's items with `syn` (modules, types, fields, variants, methods, constants, `bitflags!` flags, and what the crate's own declaring macros define: `structure!` fields and client handle, `snowflakes!` id types, `display_id!` string forms), so it does not need nightly rustdoc JSON. `cargo xtask symbols` prints the index.
3. Fails, with exact counts per category, when:
   - the parity data is inconsistent (a function without registry entry or a nested function without description, an unknown id in a status or exclusion file, a category other than deprecated, browser or etf, a manual-review item without a `covered` status);
   - an entry or case has no milestone;
   - a test fails, does not build, or a marker names something that does not exist or is attached to no test that ran;
   - a `done` record names a Rust symbol that does not exist, names no test when its kind needs one, or names a test that did not pass in this run;
   - the code (`src/`, `tests/`, `examples/`, `xtask/src/`) contains the unfinished-work macros or marker word, or a function with an empty body;
   - in scope: an inventory entry that is neither excluded nor done, a registry case that is neither excluded nor covered by a passing test, a gateway event without a passing deserialization test, or an endpoint without a passing test (a mock-server request test, whose body uses `MockServer` or the `mock()` helper that starts one, except for the URL-only endpoints of section 12).
4. Prints the remaining counts per milestone and category, whatever the scope.

Scope: `--scope current` (the default) checks the milestones up to `current`; `--scope m3` or `--scope all` check further. A milestone is committed only with zero problems in its scope; the remaining counts of the later milestones are printed every time. "Partial" is not a status.

Generated tests come with the milestones that need them (`cargo xtask gen`, with a check that the generated files are up to date), so that the expectations come from the inventory and not from the hand that writes the code:

- **Constants** (models milestone): every value of Constants.js, compared with the Rust constant.
- **Interactions** (`src/structures/interaction/`): `Interaction` is an enum of the six kinds Eris's `Interaction.from` builds; each kind holds the common fields in `base` (`InteractionBase`, Eris's `Interaction`) and dereferences to it. `acknowledged` is an atomic flag, so an interaction shared behind an `Arc` can be answered from any task. The responses Eris repeats in each class are written once on `InteractionBase` (`responses.rs`); each kind has the methods of its Eris class, each a one-line call with that class's error messages. The resolved users and members go through the user and member caches as in Eris, the resolved data is kept in maps keyed by id, and a channel of the resolved data is built with `Channel.from`'s rules plus `_resolveChannel`'s (copied overwrites, permissions).
- **Components** (`src/types/component.rs`): one `Component` enum read and written with its `type`, used by every message, webhook and interaction content; a component of an unknown type, or in a shape the port cannot read, is kept as raw JSON, so nothing Discord sends is lost. Command options, choices and permissions (`src/types/application_command.rs`) have Discord's keys, which is what Eris's `formatCommandOption` converts to.
- **REST** (REST milestone, written by hand rather than generated): for every method that calls an endpoint, a test calls the Rust method against the local mock HTTP server and checks the HTTP method, the path with its parameters, the query string, every body key in snake_case, the audit-log reason header and multipart where they apply; each test names the registry cases and endpoints it proves in `// parity:` markers, and the endpoint check accepts only a test that runs the mock server (URL-only endpoints get exact URL tests). The request shapes vary too much (multipart, raw bodies, query strings built by hand, token or bot authorization, retries) for a `calls.toml` table to describe them without restating the code, so the planned generator was dropped; the registry cases keep the expectations independent of the code. The structure methods that delegate to a Client method are tested the same way, by the request they send.
- **Events** (gateway milestone): for every dispatched event, a realistic payload fixture (`parity/fixtures/events/`, with unknown fields and unknown types) is fed through the dispatcher; the test checks that every payload field reaches the typed event and the cache effect stated in the registry.

## 11. Milestones (one Conventional Commit each, parity passing in scope)

0. **Scaffolding.**
   - Workspace, `cargo xtask parity` with the checks above and its own unit tests, CI on Windows and Linux, the Claude review workflow.
   - LICENSE: MIT, keeping "Copyright (c) 2016-2021 abalabahaha" and the Eris contributors next to the port's own line (it is a derived work).
   - The inventory, the registry, the exclusions, the milestone rules, this plan, and `tools/` (extractor and voice probe).
1. **Models and constants.** Ids, flags, constants, every structure and its JSON shape, the Channel and Interaction enums, event payload types, deserialization tests, the generated constants test. The index.d.ts data types that only a REST method returns or takes, or only the gateway builds, land with that milestone (rules in `milestones.toml`): the type is finished when the code that produces it is.
2. **REST and rate limits.**
   - The mock HTTP server.
   - RequestHandler: global block, buckets, latency threshold and compensation, ratelimiter offset, clock offset, retries after 429 and 502, multipart, audit-log reason, rawBody, restMode and Bearer tokens.
   - Every Client REST method and every structure method that calls one.
   - Mock-server request tests for every endpoint and registry case (written by hand, see section 10).
3. **Gateway, sharding and cache.**
   - The mock WebSocket server.
   - Shard: identify, resume, heartbeat and missing ACK, reconnect and resume limits, invalid session, send buckets, max_concurrency and shardConcurrency, guildCreateTimeout, getAllUsers, requestGuildMembers, disableEvents.
   - ShardManager, every dispatch handler with its cache effect, zlib-stream.
   - Then a real run against Discord with your test bot: I will ask for the token then, read only from `DISCORD_TOKEN` and never written to a tracked file (`tests/live_gateway.rs`, ignored by default).
   - `INTERACTION_CREATE` and its `interactionCreate` event come with the interactions, `VOICE_SERVER_UPDATE` and the client's `voiceConnections` with voice (rules in `milestones.toml`): the gateway ignores both packets until then.
4. **Interactions and components, V2 included.**
   - The six interaction kinds and their responses, `INTERACTION_CREATE`, the typed components (V2 and modal components included), the application command methods of the client, of `Guild` and of `ApplicationCommand`, and `createInteractionResponse` with its callback response.
   - Mock-server tests for every response of every kind, and a real run with the test bot (`tests/live_interactions.rs`, ignored): commands created, edited and deleted, then a slash command, a button and a modal used by hand.
5. **Command framework.**
   - `CommandClient` (prefixes and guild prefixes with `@mention`, argument splitting, the help command, reaction buttons and their expiry) and `Command` (generators, requirements, cooldowns, hooks, subcommands and aliases), behind the `command` feature.
   - Mock-server tests for every registry case, and a real run with the test bot (`tests/live_commands.rs`, ignored): commands by prefix and by mention, the help command, an error message, a cooldown and reaction buttons, sent by the bot itself; with `DISCORD_INTERACTIVE=1`, a button pressed by hand.
6. **Voice.**
   - UDP and IP discovery, both encryption modes, Opus, the FFmpeg, Ogg, WebM, DCA and volume pipeline, SharedStream, receive, seedVoiceConnections.
   - DAVE with transitions, epochs and recovery against the simulated voice server.
   - A real voice test with your bot (`tests/live_voice.rs`, ignored): two temporary voice channels, a join, playback through FFmpeg, PCM encoded in Rust and a shared stream, a move and a leave. With `DISCORD_INTERACTIVE=1`, a person joins: the DAVE group forms, the bot receives their voice and plays to them.
7. **Documentation.** The 10 examples ported, the 12 guides rewritten for the crate, and a migration guide from Eris JS.
   - As built: `examples/` holds the ten examples under their names in snake_case (`play_file` only plays files of a music folder, where Eris's plays any path or URL a user types). The guides are Markdown files in `docs/guides/`, published as the modules of `eris_rust::guides` (built only for rustdoc and the doctests). Every code block in them, the crate's front page and the README compiles in the doctests, and their links are checked by `cargo doc` with warnings denied.
   - Eris's "Migrating from Eris" guide, about moving from Eris 0.18 to the fork, became the migration guide from Eris JS: the same bot in both languages, the naming and option rules, events as a stream, errors, the cache, and what changed since Eris 0.18.
   - No inventory entry belongs to it: `m7` in `milestones.toml` has none, and `cargo xtask parity` checks the examples and guides for placeholders like the rest of the code.
8. **Blind audit.**
   - Re-run the extraction. Then fresh subagents read the code: one per lib/ file, plus the guides and the examples. Each gets only the JavaScript and the Rust, and looks for what the Rust does not do.
   - Fix what they find, and repeat until a pass finds nothing.
   - Then the report: control counts per category, and what ran against real Discord, against mock servers only, or not at all.
   - As built, pass 1: the extraction gives the same 17,635 entries. 69 auditors (one per part of a lib/ file, 3 for the guides and 2 for the examples) reported 218 findings:
     - 154 fixed in the code, each with a test, and 17 in the guides and examples;
     - 29 already deliberate: the registry records them, or now does (the stage instance privacy key, the guild id of REST members);
     - 16 accepted and documented where the code makes the choice (a library name in IDENTIFY, whole-millisecond Opus frames, SIGKILL without SIGTERM, a subcommand's weak parent...);
     - 1 out of scope (`getOpenIDUserInfo`, deprecated) and 1 limitation kept: `rest.agent` cannot go through a forward proxy.
     - The main themes: JSON forms write a key once Eris would have it (`null` included), string forms of every channel and interaction, Eris's single thread kept where tasks run in parallel (shard connections, bucket callbacks, voice pipelines and shared streams), Node's socket timeout and error messages for REST requests, and Node's WebSocket errors for the gateway.

CI (GitHub Actions, `windows-latest` and `ubuntu-latest`):

- `cargo fmt --check`;
- `cargo clippy -D warnings` and `cargo doc` with warnings denied;
- `cargo test` on the feature sets (none and all from the start; `compression`, `voice` and `command` alone once they exist);
- `cargo xtask parity`;
- the examples must build (documentation milestone): `cargo clippy --all-targets` and `cargo test` compile them, and the doctests compile the guides.

A separate job runs the Node interop checks of the voice probe, installing `@snazzah/davey` 0.2.0 and FFmpeg (voice milestone).

## 12. Decisions (2026-12-02)

1. **Crate name:** `eris-rust`.
2. **Commits:** each milestone goes through a pull request on `ZyGout/eris-rust` (branch, CI, Claude review, squash-merge), so `main` gets one Conventional Commit per milestone.
3. **`lib/util/emitDeprecation.js`:** excluded with the deprecated category. It only prints deprecation warnings, and its 14 call sites are all in excluded functions or excluded registry cases (checked one by one), so it would never fire.
4. **Endpoints that send no request:** the 21 CDN paths and the widget image URL are tested through the exact URL returned by the helper that uses them (every format, size and animated-hash branch); the 4 endpoints that no Eris function uses (`CHANNEL_PERMISSIONS`, `ORIGINAL_INTERACTION_RESPONSE`, `WEBHOOK_SLACK`, `ACHIEVEMENT_ICON`) are ported as path builders with exact-path tests. All other endpoints need a mock-server request test.
5. **REST methods on structures:** Eris's form is kept (`message.delete(reason)`), through a weak client handle (section 8.4).

## Appendix A. Divergences from Eris recorded in the registry

137 cases, generated from the registry (each case says what Eris does and what the Rust port does instead). Most are crashes or silent corruptions in Eris (a TypeError on an uncached object, a NaN, an infinite loop, an unhandled rejection) where the port returns an error or `None`; the rest follow the current Discord API where Eris contradicts it.

| File | Function | Case | Behavior |
|---|---|---|---|
| `Client.js` | `Client.addMessageReaction` | `encode` | a reaction that is not already URI-encoded (equal to its decoded form) is URI-component-encoded; Eris sends an already encoded one as is, so a / in it can lead the request to another endpoint, while the Rust port decodes it and encodes it again as a whole, which gives the same URL for valid reactions; security |
| `Client.js` | `Client.createThread` | `reason-with-file` | with a file, reason stays inside payload_json, so Eris sends no X-Audit-Log-Reason header and the reason is lost; the Rust port sends the header in both cases |
| `Client.js` | `Client.deleteWebhook` | `empty-token` | an empty token is falsy, so Eris uses the webhook route with the bot authorization; the Rust port keeps a given token on the token route without authorization, which Discord refuses, so a token taken from a user never becomes the bot's rights over the webhook |
| `Client.js` | `Client.editChannel` | `body` | applied_tags, archived, auto_archive_duration, available_tags, bitrate, default_auto_archive_duration, default_forum_layout, default_reaction_emoji, default_sort_order, default_tag_setting, default_thread_rate_limit_per_user, flags, icon, invitable, locked, name, nsfw, parent_id, position, rate_limit_per_user, rtc_region, topic, user_limit, video_quality_mode, permission_overwrites from the camelCase options; index.d.ts also declares type (EditNewsChannelOptions.type, to turn a text channel into an announcement channel or back), which Eris leaves out, while the Rust port sends it |
| `Client.js` | `Client.editChannelPosition` | `guild-not-cached` | Eris throws a TypeError when the channel's guild is not cached; the Rust port returns an error |
| `Client.js` | `Client.editGuildMember` | `response` | resolves with a Member bound to the cached guild (or without guild: its guild image URLs and REST methods then throw; the Rust member keeps the guild id, so they work) |
| `Client.js` | `Client.editGuildWelcomeScreen` | `welcome-channels-absent` | Eris throws a TypeError when welcomeChannels is absent; the Rust port omits welcome_channels |
| `Client.js` | `Client.editRolePosition` | `guild-not-cached` | Eris throws a TypeError when the guild is not cached; the Rust port returns an error |
| `Client.js` | `Client.editStageInstance` | `body` | options sent as given (topic, and privacyLevel as index.d.ts's StageInstanceOptions name it, which Discord ignores, so Eris cannot change the privacy level; the Rust port sends privacy_level, as createStageInstance does) |
| `Client.js` | `Client.executeSlackWebhook` | `query-format` | Eris appends "?" + "&wait=true..." (a leading & after ?); the Rust port builds ?wait=true&thread_id=<id> (equivalent query) |
| `Client.js` | `Client.executeWebhook` | `query-format` | Eris appends "?" + "&wait=true..." (a leading & after ?); the Rust port builds the same parameters without the empty one |
| `Client.js` | `Client.getGuildAuditLog` | `threads` | threads are merged into the cached guild's thread collection; Eris throws a TypeError when the guild is not cached, the Rust port builds them with Channel.from instead |
| `Client.js` | `Client.getGuildAuditLog` | `integrations-uncached-guild` | Eris throws a TypeError for an integration with a user when the guild is not cached; the Rust port binds the integration to the guild id |
| `Client.js` | `Client.getGuildIntegrations` | `uncached-guild` | Eris throws a TypeError for an integration with a user when the guild is not cached; the Rust port binds it to the guild id |
| `Client.js` | `Client.getGuildScheduledEventUsers` | `member` | an entry member gets id = user id and is merged into the cached guild's members, or built as a standalone Member when the guild is not cached; Eris builds the member before caching the user, so in a cached guild a member whose user is not cached yet rejects with "User associated with Member not found", while the Rust port caches the user first |
| `Client.js` | `Client.getGuildSoundboardSounds` | `response` | resolves with a SoundboardSound per sound (Discord wraps them in { items }; Eris maps the response directly, the Rust port reads items) |
| `Client.js` | `Client.getPruneCount` | `include-roles-format` | Eris passes includeRoles as an array, which the query builder repeats per id; Discord documents a comma-delimited list, which the Rust port sends |
| `Client.js` | `Client.getRESTGuildMember` | `response` | resolves with a Member bound to the cached guild (or without guild: its guild image URLs and REST methods then throw; the Rust member keeps the guild id, so they work) |
| `Client.js` | `Client.getRESTGuildMembers` | `response` | resolves with a Member per member, bound to the cached guild (or without guild: its guild image URLs and REST methods then throw; the Rust member keeps the guild id, so they work) |
| `Client.js` | `Client.getRESTGuildRole` | `rust-guild-id` | the Rust Role keeps the requested guild id |
| `Client.js` | `Client.getRESTGuildRoles` | `response` | resolves with a Role per role, built without guild (Eris roles then throw on iconURL; the Rust roles keep the guild id and the client) |
| `Client.js` | `Client.getSelfGuildMember` | `response` | resolves with a Member bound to the cached guild (or without guild: its guild image URLs and REST methods then throw; the Rust member keeps the guild id, so they work) |
| `Client.js` | `Client.searchGuildMembers` | `response` | resolves with a Member per member, bound to the cached guild (or without guild: its guild image URLs and REST methods then throw; the Rust member keeps the guild id, so they work) |
| `Client.js` | `Client.validateDiscoverySearchTerm` | `query` | ?term=<term> appended with encodeURI (not component encoding), so &, =, # and / in the term pass as is: a term can add query parameters or cut the URL; the Rust port encodes it as a URI component, so it stays one query value; security |
| `Client.js` | `Client._formatCommand` | `other-types-name` | user and message command names are not lowercased or checked (Rust: an edit gives the type of the command in kind, which only picks the name rules and is not sent, and ApplicationCommand::edit fills it from the command, where Eris checks the new name of a user or message command as a chat input name) |
| `command/Command.js` | `Command.constructor` | `button-array` | an array response picks one of its strings or functions at random, a function called with no argument; any other item throws "Invalid reaction button response generator (index <button>:<item>)" (Rust: a function of the list gets the message, arguments and user like a single function, its type needs them) |
| `command/Command.js` | `Command.constructor` | `generator-array` | an array generator picks one of its strings or functions at random, a function called with no argument; any other item throws "Invalid command response generator (index <i>)" (Rust: a function of the list gets the message and arguments like a single function, its type needs them) |
| `command/Command.js` | `Command.cooldownExclusionCheck` | `uncached-channel` | Eris checks the guild only for a cached guild channel; the Rust port reads the guild from the message |
| `command/Command.js` | `Command.permissionCheck` | `role-names-validation` | Eris checks the member's names instead of the requirement, so a non-array requirement is iterated as is; the Rust requirement is a list, or a function giving one, so it is always checked as a list |
| `command/Command.js` | `Command.permissionCheck` | `no-member` | a guild message without member (webhook) counts as having no role (Eris throws a TypeError) |
| `command/Command.js` | `Command.permissionCheck` | `role-names-uncached` | a role of the member missing from the guild cache makes Eris throw a TypeError; the Rust port leaves it out of the names |
| `command/Command.js` | `Command.permissionCheck` | `uncached-channel` | Eris takes a guild message whose channel is not cached (no guilds intent, a thread missing from the cache) for a direct message, so dmOnly, the permissions and the roles are not checked and anyone may run a restricted command; the Rust port reads the guild from the message and fails a permission requirement it cannot compute, and a role requirement since such a message has no member; security |
| `command/Command.js` | `Command.process` | `fire-and-forget` | deletions and check replies are not awaited; Eris leaves their failures unhandled, the Rust port emits them as error |
| `command/Command.js` | `Command.process` | `prototype-names` | Eris looks subcommands up in plain objects, so a first argument such as constructor or toString finds an Object.prototype function and the command fails with a TypeError; the Rust port runs the command itself |
| `command/Command.js` | `Command.registerSubcommand` | `duplicate-lowercase` | Eris checks duplicates before lowercasing, so a case-insensitive label can replace an existing lowercase subcommand; the Rust port rejects it |
| `command/Command.js` | `Command.unregisterSubcommand` | `alias-of-removed-subcommand` | an alias whose subcommand was already unregistered makes Eris throw a TypeError; the Rust port removes the alias mapping |
| `command/CommandClient.js` | `CommandClient.checkPrefix` | `uncached-channel` | Eris uses the guild prefix only for a cached guild channel; the Rust port reads the guild from the message, so the guild prefix applies in every channel of the guild |
| `command/CommandClient.js` | `CommandClient.onMessageCreate` | `button-reactions-unawaited` | button reactions are added without waiting; Eris leaves a failure unhandled, the Rust port emits it as error |
| `command/CommandClient.js` | `CommandClient.onMessageCreate` | `error-hooks` | a postExecution or postCommand hook that throws in the error path makes Eris's handler reject unhandled; the Rust port emits the error as error |
| `command/CommandClient.js` | `CommandClient.registerCommand` | `partial-aliases` | Eris maps the aliases one by one, so an invalid alias leaves the earlier ones mapped to a command that is not registered; the Rust port validates every alias first |
| `command/CommandClient.js` | `CommandClient.resolveCommand` | `prototype-names` | Eris looks labels up in plain objects, so a label such as constructor or toString finds an Object.prototype function and the message handler fails with a TypeError; the Rust port finds no command |
| `command/CommandClient.js` | `CommandClient.unregisterCommand` | `alias-of-removed-command` | an alias whose command was already unregistered makes Eris throw a TypeError; the Rust port removes the alias mapping |
| `command/CommandClient.js` | `CommandClient.unregisterCommand` | `alias-not-listed` | when the alias is missing from its command's aliases list (an alias of a case-insensitive command is mapped lowercased while the list keeps the given casing), Eris's splice(-1, 1) removes the last alias of the list; the Rust port removes only a matching entry |
| `command/CommandClient.js` | `CommandClient.unwatchMessage` | `timer` | Eris leaves the expiry timer running, so a cancelled message has its reactions removed again later; the Rust port cancels the timer |
| `errors/DiscordHTTPError.js` | `DiscordHTTPError.get:headers` | `headers-from-body` | returns response.headers, i.e. a `headers` field of the parsed body (usually undefined), although the JSDoc says 'the headers of the response'; the Rust error exposes the real response headers |
| `errors/DiscordRESTError.js` | `DiscordRESTError.get:headers` | `headers-from-body` | returns response.headers from the parsed body (usually undefined), although documented as the response headers |
| `gateway/Shard.js` | `Shard.hardReset` | `clear` | ws, heartbeatInterval and guildCreateTimeout null (Eris nulls guildCreateTimeout without clearing it, so a pending wait can still mark the shard ready after a hard reset; the Rust port cancels it) |
| `gateway/Shard.js` | `Shard.reset` | `members-pending` | pending member requests are settled; Eris resolves them with the received count instead of the member list, the Rust port resolves with the members received so far |
| `gateway/Shard.js` | `Shard.reset` | `soundboard-pending` | Eris drops pending soundboard requests without settling them, and their timers later throw; the Rust port resolves them with the partial map |
| `gateway/Shard.js` | `Shard.wsEvent` | `AUTO_MODERATION_RULE_UPDATE-missing-guild` | an uncached guild emits debug "Missing guild <id> in AUTO_MODERATION_RULE_DELETE" (Eris names the wrong event; the Rust port names AUTO_MODERATION_RULE_UPDATE) and no event |
| `gateway/Shard.js` | `Shard.wsEvent` | `AUTO_MODERATION_RULE_UPDATE-uncached` | Eris throws a TypeError (reported as error) when the rule is not cached; the Rust port caches the rule and emits it with no old rule |
| `gateway/Shard.js` | `Shard.wsEvent` | `TYPING_START-member-missing` | Eris throws a TypeError (reported as error) when a cached guild's typing payload has no member; the Rust port passes no member |
| `gateway/Shard.js` | `Shard.wsEvent` | `MESSAGE_REACTION_ADD-existing-me` | when the reactor is the bot, me becomes true and, for a burst reaction, me_burst too; Eris also sets me for a burst reaction, the Rust port sets only me_burst for a burst reaction |
| `gateway/Shard.js` | `Shard.wsEvent` | `MESSAGE_REACTION_REMOVE-me` | otherwise, when the bot removed it, me becomes false and, for a burst reaction, me_burst too; Eris also clears me for a burst reaction, the Rust port clears only me_burst then |
| `gateway/Shard.js` | `Shard.wsEvent` | `MESSAGE_POLL_VOTE_ADD-no-poll` | Eris throws a TypeError (reported as error) for a cached message without poll; the Rust port leaves it unchanged |
| `gateway/Shard.js` | `Shard.wsEvent` | `MESSAGE_POLL_VOTE_REMOVE-no-poll` | Eris throws a TypeError (reported as error) for a cached message without poll; the Rust port leaves it unchanged |
| `gateway/Shard.js` | `Shard.wsEvent` | `GUILD_DELETE-maps` | the guild leaves guildShardMap; when it was cached, its channels leave channelGuildMap (Eris leaves its threads in threadGuildMap; the Rust port removes them too) |
| `gateway/Shard.js` | `Shard.wsEvent` | `GUILD_BAN_ADD-event` | the banned user updates the user cache and guildBanAdd(guild, user) is emitted; Eris passes undefined for an uncached guild, the Rust port passes the guild id placeholder |
| `gateway/Shard.js` | `Shard.wsEvent` | `GUILD_ROLE_UPDATE-uncached` | Eris caches an uncached role from the payload first, so oldRole holds the new values; the Rust port caches it and passes no old role |
| `gateway/Shard.js` | `Shard.wsEvent` | `CHANNEL_CREATE-missing-guild` | Eris throws a TypeError (reported as error) when the guild is not cached, its "Received CHANNEL_CREATE for channel in missing guild <id>" debug being unreachable; the Rust port emits that debug and no event |
| `gateway/Shard.js` | `Shard.wsEvent` | `CHANNEL_UPDATE-not-guild` | Eris throws a ReferenceError (reported as error) for a non-guild channel, reading oldType before it is declared; the Rust port warns "Unexpected CHANNEL_UPDATE for channel <id> with type <type>" and continues with no old channel |
| `gateway/Shard.js` | `Shard.wsEvent` | `CHANNEL_PINS_UPDATE-no-pins` | Eris stores NaN when last_pin_timestamp is null or absent (last pin removed); the Rust port stores none |
| `gateway/Shard.js` | `Shard.wsEvent` | `THREAD_CREATE-missing-guild` | Eris throws a TypeError (reported as error) when the guild is not cached, its "Received THREAD_CREATE for channel in missing guild <id>" debug being unreachable; the Rust port emits that debug and no event |
| `gateway/Shard.js` | `Shard.wsEvent` | `THREAD_UPDATE-uncached-missing-guild` | Eris throws a TypeError (reported as error) when neither the thread nor its guild is cached; the Rust port emits debug "Missing guild <id> in THREAD_UPDATE" and no event |
| `gateway/Shard.js` | `Shard.wsEvent` | `THREAD_LIST_SYNC-deleted-channels` | with channel_ids (parent channels being synced), Eris treats them as thread ids, so it reports the parent ids as deleted placeholders and keeps stale threads; the Rust port removes the cached threads of those parents that are not in the synced list |
| `gateway/Shard.js` | `Shard.wsEvent` | `THREAD_LIST_SYNC-active` | every synced thread updates or fills the guild's threads; Eris does not map new ones in threadGuildMap nor unmap deleted ones, the Rust port keeps threadGuildMap in sync |
| `gateway/Shard.js` | `Shard.wsEvent` | `THREAD_LIST_SYNC-members` | each thread member of the bot is updated in its thread's members; Eris looks it up by thread id and never finds an existing entry, the Rust port looks it up by user id |
| `gateway/Shard.js` | `Shard.wsEvent` | `THREAD_MEMBERS_UPDATE-added-no-member` | Eris throws a TypeError (reported as error) for an added member without guild member; the Rust port caches the thread member alone |
| `gateway/ShardManager.js` | `ShardManager.tryConnect` | `eris-skip-bug` | Eris removes shards from the queue while iterating it, so the shard after each connected one is skipped until the next pass; the Rust port checks every queued shard in each pass (timing only) |
| `structures/ExtendedUser.js` | `ExtendedUser.toJSON` | `props` | adds email, flags, locale, mfaEnabled, verified; Eris lists 'premium' instead of premiumType, so premiumType is never serialized (the Rust serialization includes premiumType) |
| `structures/ForumChannel.js` | `ForumChannel.constructor` | `default-layout-create-only` | defaultForumLayout is read from default_forum_layout in the constructor only; Eris never updates it on CHANNEL_UPDATE. The Rust port also updates it when present in an update |
| `structures/Guild.js` | `Guild.constructor` | `voice-state-error` | Eris catches an error thrown while applying a voice state, emits error with the shard id and continues with the next one; in the Rust port applying a voice state to a cached member cannot fail, so every voice state is applied and no error is emitted |
| `structures/Guild.js` | `Guild.update` | `welcome-screen` | welcome_screen -> welcomeScreen { description, welcomeChannels: [{ channelID, description, emojiID, emojiName }] }; Eris reads channelID from channel, which Discord does not send, the Rust port reads channel_id, then channel |
| `structures/Guild.js` | `Guild.update` | `welcome-screen-null` | Eris throws a TypeError on welcome_screen null; the Rust port gives None |
| `structures/Guild.js` | `Guild.deleteDiscoverySubcategory` | `eris-bug-add` | Eris calls addGuildDiscoverySubcategory instead, so the subcategory is added rather than removed; the Rust port calls the delete endpoint |
| `structures/Guild.js` | `Guild.permissionsOf` | `uncached-member` | Eris throws a TypeError for an id whose member is not cached; the Rust port returns an error |
| `structures/GuildAuditLogEntry.js` | `GuildAuditLogEntry.constructor` | `message-non-text-channel` | Eris throws a TypeError when the cached guild channel has no message cache (e.g. a category); the Rust port gives { id } |
| `structures/GuildAuditLogEntry.js` | `GuildAuditLogEntry.get:target` | `emoji` | below 70 return the guild emoji with id targetID; Eris throws a TypeError when the guild is not cached, the Rust port gives None |
| `structures/GuildAuditLogEntry.js` | `GuildAuditLogEntry.get:target` | `stage-instance` | below 90 Eris looks up guild.threads (a bug: stage instances are not threads, so it is almost always undefined, and throws when the guild is not cached); the Rust port looks up the guild stage instances |
| `structures/GuildIntegration.js` | `GuildIntegration.update` | `enabled-always` | Eris sets enabled even when absent (it becomes undefined on a partial payload); the Rust port keeps the previous value when absent |
| `structures/GuildIntegration.js` | `GuildIntegration.update` | `enable-emoticons-truthy` | Eris stores enable_emoticons only when true (false is never stored); the Rust port stores both values |
| `structures/GuildScheduledEvent.js` | `GuildScheduledEvent.constructor` | `creator` | creator merged into the client user cache, null when absent; Eris passes this.client (undefined) as the user's client, so the creator's URL getters throw; the Rust port binds the client |
| `structures/GuildScheduledEvent.js` | `GuildScheduledEvent.update` | `end-time` | scheduled_end_time parsed when present; Eris turns null into NaN, the Rust port gives None |
| `structures/GuildScheduledEvent.js` | `GuildScheduledEvent.delete` | `eris-bug-guild-id` | Eris passes this.guildID, which is never set (undefined), so the request goes to /guilds/undefined/...; the Rust port uses the event's guild id |
| `structures/GuildScheduledEvent.js` | `GuildScheduledEvent.edit` | `eris-bug-guild-id` | Eris passes this.guildID, which is never set (undefined); the Rust port uses the event's guild id |
| `structures/GuildTextableChannel.js` | `GuildTextableChannel.unsendMessage` | `eris-bug-this-client` | Eris calls deleteMessage with this = this.client (undefined) instead of this._client, so unsendMessage throws in JS; the Rust port deletes the message as documented |
| `structures/Invite.js` | `Invite.constructor` | `channel-cached-guild` | when the guild is cached, the invite channel is merged into that guild's channel collection; Eris adds an uncached partial channel to the cache (as a GuildChannel without guild_id); the Rust port updates a cached channel but keeps an uncached one as a partial invite channel without inserting it |
| `structures/MediaChannel.js` | `MediaChannel.createInvite` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/MediaChannel.js` | `MediaChannel.createThread` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/MediaChannel.js` | `MediaChannel.createWebhook` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/MediaChannel.js` | `MediaChannel.getArchivedThreads` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/MediaChannel.js` | `MediaChannel.getInvites` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/MediaChannel.js` | `MediaChannel.getWebhooks` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/Member.js` | `Member.update` | `user-null-update` | a nested user payload on a member whose user is null throws in Eris (TypeError); the Rust port creates the user instead |
| `structures/Member.js` | `Member.get:voiceState` | `empty-id-bug` | Eris builds the empty state with { id } while VoiceState reads user_id, so its id is undefined; the Rust empty state carries the member id |
| `structures/Message.js` | `Message.constructor` | `member-without-author` | in a cached guild channel, a member payload without author makes Eris throw a TypeError (it reads author.id); the Rust port ignores that member payload, so member is null |
| `structures/Message.js` | `Message.update` | `content-without-mentions` | content present without a mentions array makes Eris throw a TypeError; the Rust port treats the missing array as no mentions |
| `structures/Message.js` | `Message.update` | `poll-null` | poll null makes Eris throw a TypeError (it reads poll.expiry); the Rust port stores no poll |
| `structures/Message.js` | `Message.get:channelMentions` | `memoized` | the list is computed on first access and never refreshed, even after the content is updated (Eris quirk kept; the Rust port recomputes from the current content) |
| `structures/Permission.js` | `Permission.get:json` | `cached` | Eris computes the map once and caches it, so later changes to allow/deny are not reflected; the Rust port recomputes it from the current bits on every call |
| `structures/PublicThreadChannel.js` | `PublicThreadChannel.toJSON` | `eris-bug-no-return` | Eris forgets to return the super.toJSON result, so toJSON returns undefined; the Rust serialization includes appliedTags with the thread fields |
| `structures/Role.js` | `Role.update` | `tags-null-true` | Discord sends the boolean tags as null when true; Eris converts only the first null one (available_for_purchase, else guild_connections, else premium_subscriber) because of an else-if chain; the Rust port converts each present null tag to true and leaves absent ones false (follows Discord) |
| `structures/SoundboardSound.js` | `SoundboardSound.constructor` | `id-from-sound-id` | Discord identifies sounds by sound_id; Eris copies it to id only in the gateway handlers, so sounds from REST have an undefined id. The Rust port always reads sound_id |
| `structures/SoundboardSound.js` | `SoundboardSound.constructor` | `fields-on-create` | Eris never calls update() in the constructor, so a new sound has no name, volume, emoji, available or user (the gateway update path fills them later); the Rust port deserializes every field at creation |
| `structures/SoundboardSound.js` | `SoundboardSound.send` | `default-sound` | on a default sound (no guild) Eris throws a TypeError; Discord accepts default sounds without source_guild_id, so the Rust port sends them without it |
| `structures/TextChannel.js` | `TextChannel.createThread` | `eris-bug-this-client` | Eris calls it with this = this.client (undefined) instead of this._client, so the method throws in JS; the Rust port performs the documented call |
| `structures/ThreadMember.js` | `ThreadMember.constructor` | `uncached-guild` | Eris throws when the thread's guild is not cached; the Rust port leaves guildMember empty instead |
| `structures/VoiceState.js` | `VoiceState.update` | `request-to-speak` | request_to_speak_timestamp parsed to a timestamp when present; Eris turns null into NaN, the Rust port gives None |
| `util/MultipartData.js` | `MultipartData.constructor` | `fixed-boundary` | the boundary is the constant ----------------Eris, so a part whose data contains it can end the part and inject others; the Rust port appends 16 random characters to it for each body; security |
| `util/MultipartData.js` | `MultipartData.attach` | `filename-param` | a filename adds ; filename="name" to Content-Disposition; Eris inserts field and file names as is, so a quote or a line break in them can inject headers or parts, while the Rust port percent-encodes ", CR and LF in both, as browsers do; security |
| `voice/Piper.js` | `Piper.encode` | `opus-packets-string` | Eris throws a TypeError for format "opusPackets" with a string source; the Rust port emits error "Invalid source type" and returns false |
| `voice/Piper.js` | `Piper.encode` | `missing-converter` | Eris throws "Invalid converter command" when no converter exists without inlineVolume; the Rust port emits error "FFmpeg/avconv was not found on this system. Playback of this audio format is impossible" and returns false |
| `voice/Piper.js` | `Piper.encode` | `pcm-no-libopus` | Eris passes raw PCM through FFmpeg without its input format when libopus is missing, which FFmpeg cannot probe; the Rust port encodes the PCM directly |
| `voice/Piper.js` | `Piper.setVolume` | `validation` | Eris only rejects an invalid level when a volume transformer exists (and otherwise throws later, inside encode); the Rust port rejects it at once with "Invalid volume level: <volume>" |
| `voice/streams/DCAOpusTransformer.js` | `DCAOpusTransformer.process` | `negative-length` | Eris reads the length as signed, so a negative length moves backwards and loops on empty packets; the Rust port fails the stream with an invalid packet length error |
| `voice/streams/DCAOpusTransformer.js` | `DCAOpusTransformer._transform` | `unsupported-version` | another "DCA" version emits error "Unsupported DCA version: <4 header bytes>"; Eris then keeps parsing the header as packets and re-checks the header on each chunk, the Rust port fails the stream |
| `voice/streams/FFmpegDuplex.js` | `FFmpegDuplex.spawn` | `spawn-error` | Eris replaces a spawn error (e.g. FFmpeg not found) by "Command failed: <stderr>" without its reason; the Rust port reports the spawn error itself |
| `voice/streams/FFmpegDuplex.js` | `FFmpegDuplex.spawn` | `kill` | kill and destroy stop the process with options.killSignal or SIGTERM, then SIGKILL after 2 s if it is still running (Windows has no signals: the process is terminated at once); the Rust port kills at once (SIGKILL, or TerminateProcess on Windows), since the standard library sends no other signal, and has no killSignal option |
| `voice/streams/OggOpusTransformer.js` | `OggOpusTransformer.process` | `spanning-packet` | a packet continued on the next page (last lacing value 255) is not skipped by Eris, so the next page fails with "Invalid OGG magic string"; the Rust port joins it with its continuation on the next page |
| `voice/streams/OggOpusTransformer.js` | `OggOpusTransformer._transform` | `error` | a page error is emitted as error; Eris keeps the bad bytes and fails again on every chunk, the Rust port fails the stream |
| `voice/streams/VolumeTransformer.js` | `VolumeTransformer._transform` | `single-byte` | Eris drops a lone byte when the whole input is 1 byte, shifting every later sample; the Rust port keeps it for the next chunk |
| `voice/streams/WebmOpusTransformer.js` | `WebmOpusTransformer.getVIntLength` | `invalid` | a zero first byte emits debug Error "VInt length 9 \| <hex>" and gives null; the Rust port then fails the stream with that error, where Eris waits for more data and keeps buffering |
| `voice/streams/WebmOpusTransformer.js` | `WebmOpusTransformer.getVIntLength` | `past-end` | Eris reads past the data when a chunk ends exactly after a tag id and emits the invalid debug spuriously; the Rust port only waits for more data |
| `voice/streams/WebmOpusTransformer.js` | `WebmOpusTransformer.process` | `simple-block-before-tracks` | Eris throws (stream error) on a SimpleBlock before the audio track is known; the Rust port skips it |
| `voice/streams/WebmOpusTransformer.js` | `WebmOpusTransformer.readTag` | `unknown-size` | Eris recognises the unknown (live) size only in 8-byte form; the Rust port recognises it at every length |
| `voice/streams/WebmOpusTransformer.js` | `WebmOpusTransformer.readTag` | `large-size` | Eris accumulates sizes with 32-bit shifts, so sizes of 8 MiB or more are corrupted; the Rust port uses 64-bit sizes |
| `voice/VoiceConnection.js` | `VoiceConnection.get:volume` | `shared` | Eris throws a TypeError on a shared connection (no piper); the Rust port returns none |
| `voice/VoiceConnection.js` | `VoiceConnection.connect` | `debug-connection` | emits debug "Connection: <data JSON>"; Eris includes the voice token, the Rust port prints it redacted |
| `voice/VoiceConnection.js` | `VoiceConnection.connect` | `invalid-json` | Eris throws out of the socket handler on invalid JSON (uncaught); the Rust port emits error and ignores the message |
| `voice/VoiceConnection.js` | `VoiceConnection.connect` | `ip-discovery-malformed` | Eris loops forever on an answer without zero byte; the Rust port rejects it with Error "Voice IP discovery failed" and disconnects |
| `voice/VoiceConnection.js` | `VoiceConnection.disconnect` | `cancel-retry` | a final disconnect cancels a pending reconnect; Eris still reconnects 500 ms later a connection that was left, the Rust port does not |
| `voice/VoiceConnection.js` | `VoiceConnection.sendWS` | `debug` | emits debug with the JSON sent; Eris includes the token of IDENTIFY and RESUME, the Rust port redacts it |
| `voice/VoiceConnection.js` | `VoiceConnection.setSpeaking` | `payload` | sends SPEAKING (op 5) { speaking, delay, ssrc }; Eris sends a boolean as given, the Rust port sends the integer flags |
| `voice/VoiceConnection.js` | `VoiceConnection.setVolume` | `shared` | Eris throws a TypeError on a shared connection; the Rust port returns an error "Cannot set volume on shared voice connection" |
| `voice/VoiceConnection.js` | `VoiceConnection.stopPlaying` | `never-played` | Eris does not initialise ended, so the first stop without playback (e.g. a disconnect) still emits end; the Rust port emits end only after a playback |
| `voice/VoiceConnection.js` | `VoiceConnection._onUDPMessage` | `pcm-no-decoders` | Eris throws a TypeError for PCM receive on an opusOnly or shared connection (no decoder map); the Rust port creates the decoders anyway |
| `voice/VoiceConnectionManager.js` | `VoiceConnectionManager.join` | `second-join` | Eris overwrites a pending join of the same guild, so the first join's timer later deletes the second's entry (the first is rejected after 10 s and the second can only time out); the Rust port makes both joins wait for the same connection |

## Appendix B. Other Rust-side notes in the registry

104 cases where the registry states how a JavaScript mechanism maps to Rust (an Option for undefined, Debug for util.inspect, an argument taken by value, a cargo feature for an optional package), plus small crash fixes. Listed so nothing Rust-specific is hidden in the registry.

| File | Function | Case | Behavior |
|---|---|---|---|
| `Client.js` | `sleep` | `delay` | resolves after ms milliseconds (tokio sleep in Rust) |
| `Client.js` | `formatCommandOption` | `keys` | channelTypes, descriptionLocalizations, fileTypes, maxLength, maxValue, minLength, minValue and nameLocalizations become channel_types, description_localizations, file_types, max_length, max_value, min_length, min_value and name_localizations (Rust: ApplicationCommandOption already has Discord's keys, so formatting is serializing it) |
| `Client.js` | `Client.constructor` | `compress-unavailable` | compress is forced to false when no zlib implementation is available (Rust: compress requires the compression cargo feature; without it the option is rejected at compile time) |
| `Client.js` | `Client.constructor` | `token-hidden` | the token is stored as a non-enumerable property (Rust: not printed by Debug) |
| `Client.js` | `Client.bulkEditCommands` | `application-required` | uses the cached application id (Rust: returns an error before ready instead of throwing a TypeError) |
| `Client.js` | `Client.connect` | `invalid-token` | a non-string token rejects with Error 'Invalid token "<token>"' (Rust: the token is a String, so this cannot happen) |
| `Client.js` | `Client.createRole` | `response-uncached` | otherwise resolves with a Role without guild (Rust: the Role keeps the guild id, as the other REST roles) |
| `Client.js` | `Client.deleteCommand` | `missing-id` | a missing command id throws "You must provide an id of the command to delete." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.deleteGuildCommand` | `missing-guild` | a missing guild id throws "You must provide an id of the guild which the command is in." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.deleteGuildCommand` | `missing-id` | a missing command id throws "You must provide an id of the command to delete." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.deleteMessages` | `caller-array` | Eris consumes the caller's array with splice; the Rust port takes the ids by value |
| `Client.js` | `Client.editCommand` | `missing-id` | a missing command id throws "You must provide an id of the command to edit." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.editCommandPermissions` | `missing-guild` | a missing guild id throws "You must provide an id of the guild whose permissions you want to edit." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.editCommandPermissions` | `missing-command` | a missing command id throws "You must provide an id of the command whose permissions you want to edit." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.editGuildCommand` | `missing-id` | a missing command id throws "You must provide an id of the command to edit." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.editRoleConnectionMetadataRecords` | `key-absent` | records without key are not checked (Rust: key is a required field of ApplicationRoleConnectionMetadata, so every record is checked) |
| `Client.js` | `Client.getBotGateway` | `bot-prefix` | a token without the "Bot " prefix gets it permanently before the request (Rust: the client keeps its token behind a lock, so the prefixed token is used by every later request) |
| `Client.js` | `Client.getChannel` | `invalid-id` | a falsy id throws "Invalid channel ID: <id>" (Rust: ids are typed, so only the id 0 is falsy, and it finds nothing) |
| `Client.js` | `Client.getChannel` | `missing` | undefined when not cached anywhere (Rust: None) |
| `Client.js` | `Client.getCommand` | `missing-id` | a missing command id throws "You must provide an id of the command to get." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.getCommandPermissions` | `missing-guild` | a missing guild id throws "You must provide an id of the guild whose permissions you want to get." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.getCommandPermissions` | `missing-command` | a missing command id throws "You must provide an id of the command whose permissions you want to get." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.getEmoji` | `user-cached` | the emoji's user, when present, is merged into the user cache (Rust: the emoji keeps the user as sent, and the cached User is read from client.users()) |
| `Client.js` | `Client.getEmojis` | `user-cached` | each emoji's user, when present, is merged into the user cache (Rust: the emoji keeps the user as sent, and the cached User is read from client.users()) |
| `Client.js` | `Client.getGuildCommand` | `missing-id` | a missing command id throws "You must provide an id of the command to get." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.getGuildCommandPermissions` | `missing-guild` | a missing guild id throws "You must provide an id of the guild whose permissions you want to get." without request (Rust: an id of 0 counts as missing and the error is returned) |
| `Client.js` | `Client.getMessages` | `message-error` | a message that fails to build emits error "Error creating message from channel messages\n<stack>\n<messages JSON>" and becomes null in the result (Rust: Message::new builds from any JSON object and cannot fail, so every message is kept and there is no error to emit) |
| `Client.js` | `Client.getMessages` | `paging-no-catch` | in paged mode a message that fails to build rejects the whole call (only the single request catches per message) (Rust: building a message cannot fail, so the paged mode never rejects for it) |
| `Client.js` | `Client.joinVoiceChannel` | `non-guild` | a cached channel outside a guild sends guild_id null and joins an unknown guild that no voice server answers, so the join times out (Eris behavior kept; Rust: guild 0) |
| `Client.js` | `Client.purgeChannel` | `invalid-limit` | a limit that is not a number rejects with TypeError "Invalid limit: <limit>" (Rust: the limit is an i64, so a value that is not a number cannot be passed) |
| `Client.js` | `Client._formatScheduledEventRecurrence` | `keys` | byMonth, byMonthDay, byNWeekday, byWeekday, byYearDay become by_month, by_month_day, by_n_weekday, by_weekday, by_year_day; start, end, frequency, interval, count kept (Rust: start and end are Unix milliseconds sent as ISO strings, as a Date gives them) |
| `Client.js` | `Client._formatScheduledEventRecurrence` | `mutates` | Eris renames the keys on the caller's object; the Rust port builds a new value |
| `Client.js` | `Client.toString` | `before-ready` | Eris throws before the bot user is known; the Rust port prints [Client] without id |
| `command/Command.js` | `Command.toJSON` | `props` | adds aliases, argsRequired, caseInsensitive, cooldown, cooldownExclusions, cooldownMessage, cooldownReturns, defaultSubcommandOptions, deleteCommand, description, dmOnly, errorMessage, execute, fullDescription, guildOnly, hidden, hooks, invalidUsageMessage, label, parentCommand, permissionMessage, reactionButtons, reactionButtonTimeout, requirements, restartCooldown, subcommands, subcommandAliases, usage to the given props (Rust: a function appears as true, and parentCommand as the parent's label, since Eris's form recurses between a parent and its subcommands) |
| `command/CommandClient.js` | `CommandClient.onMessageCreate` | `message-props` | Eris sets command (false unless a command runs) and prefix on the message object itself, where the cache and the other messageCreate listeners see them (Rust: they are carried by the CommandMessage handed to the command, next to the shared message) |
| `command/CommandClient.js` | `CommandClient.toJSON` | `props` | adds activeMessages, commandAliases, commandOptions, commands, guildPrefixes to the given props (Rust: a function or the timer of a watched message appears as true) |
| `errors/DiscordHTTPError.js` | `DiscordHTTPError.constructor` | `non-enumerable` | req, res, response, code and message are non-enumerable (not serialized) (Rust: the request, the response and the body sit in the request field and the error has no Serialize impl, so nothing is serialized; code and message are read through methods) |
| `errors/DiscordHTTPError.js` | `DiscordHTTPError.constructor` | `stack-chaining` | when a captured stack is given, the error stack is '<name>: <message>' followed by the original call-site stack (Rust: the call site is a std Backtrace captured when the request is queued and kept in request.backtrace; Display writes '<name>: <message>') |
| `errors/DiscordRESTError.js` | `DiscordRESTError.constructor` | `non-enumerable` | req, res, response, code and message are non-enumerable (Rust: the request, the response and the body sit in the request field and the error has no Serialize impl, so nothing is serialized; code and message are read through methods) |
| `errors/DiscordRESTError.js` | `DiscordRESTError.constructor` | `stack-chaining` | a captured stack is appended after '<name>: <message>' (Rust: the call site is a std Backtrace captured when the request is queued and kept in request.backtrace; Display writes '<name>: <message>') |
| `gateway/Shard.js` | `Shard.createGuild` | `get-all-users` | with getAllUsers and fewer cached members than memberCount, requests every member (presences when the guildPresences intent is set; Rust: presences is sent as a boolean, Eris sends the intent bit) |
| `gateway/Shard.js` | `Shard.disconnect` | `close-error` | an exception while closing emits error (Rust: closing only queues the close frame, so it cannot fail synchronously) |
| `gateway/Shard.js` | `Shard.editStatus` | `activities-only` | an object as the only argument is taken as activities (Rust: edit_status(None, Some(activities))) |
| `gateway/Shard.js` | `Shard.editStatus` | `activities-null` | null activities becomes [] (Rust: Some(vec![])) |
| `gateway/Shard.js` | `Shard.editStatus` | `activities-single` | a single activity object is wrapped in an array (Rust: a list of one) |
| `gateway/Shard.js` | `Shard.heartbeat` | `missing-ack` | a scheduled heartbeat (normal) without ack of the previous one emits debug "Heartbeat timeout; <state JSON>" (Rust: interval is the heartbeat period in ms; Eris prints its timer object) and disconnects with reconnect "auto" and Error "Server didn't acknowledge previous heartbeat, possible lost connection" |
| `gateway/Shard.js` | `Shard.identify` | `compress-missing` | with compress but no zlib implementation, emits error "pako/zlib-sync not found, cannot decompress data" and stops (Rust: the compression feature is compiled in, so this cannot happen) |
| `gateway/Shard.js` | `Shard._onWSMessage` | `fragments` | fragmented messages are concatenated (Rust: the WebSocket library joins the fragments of a message) |
| `gateway/Shard.js` | `Shard.[util.inspect.custom]` | `debug` | same output as Base inspection (Rust: Debug implementation without the token) |
| `rest/RequestHandler.js` | `RequestHandler.request` | `multipart-file-array` | an array of files is attached as files[0], files[1]...; entries without file data (undefined or an empty string) are skipped but keep their index, while an empty Buffer is attached (Rust: a file always holds bytes, and 0 bytes are attached as an empty part) |
| `rest/RequestHandler.js` | `RequestHandler.request` | `multipart-invalid` | a file object without file data (undefined or an empty string) rejects with Error('Invalid file object'); an empty Buffer is a file (Rust: a file always holds bytes, so the error cannot happen and 0 bytes are sent as an empty part) |
| `rest/RequestHandler.js` | `RequestHandler.request` | `query-dates-iso` | Date values are sent as ISO strings without URI-encoding (Rust: there is no Date value; a time is passed as its ISO string, which is URI-encoded like every string (':' becomes %3A), the same value once decoded) |
| `rest/RequestHandler.js` | `RequestHandler.request` | `https-target` | the request goes to https://<domain><baseURL><url> with the configured agent (Rust: the agent is an HttpAgent: TCP keep-alive, idle connections kept, connect timeout and extra root certificates of the hyper client) |
| `structures/AutoModerationRule.js` | `AutoModerationRule.update` | `trigger-metadata-mutates` | Eris renames the keys in the raw payload object itself (mutation); the Rust port deserializes into a typed struct, without side effect |
| `structures/CommandInteraction.js` | `CommandInteraction.createFollowup` | `wait-overridable` | a wait key given in content overrides the default true (Rust: the content type has no wait key, so a followup always waits and returns the message) |
| `structures/ComponentInteraction.js` | `ComponentInteraction.createFollowup` | `wait-overridable` | a wait key given in content overrides the default true (Rust: the content type has no wait key, so a followup always waits and returns the message) |
| `structures/Guild.js` | `Guild.constructor` | `shard-formula` | otherwise shard (id >> 22) % maxShards (Eris computes it on a float, losing precision on large snowflakes; the Rust port uses the exact integer shift) |
| `structures/Guild.js` | `Guild.constructor` | `joined-at` | joined_at parsed to a timestamp (NaN when absent in Eris; Rust: None) |
| `structures/Guild.js` | `Guild.constructor` | `seed-voice` | with options.seedVoiceConnections, a voice state of the bot user in a guild without voice connection schedules joinVoiceChannel(channel id) on the next tick (Rust: the shard schedules it once the guild built from GUILD_CREATE is cached) |
| `structures/Guild.js` | `Guild.editCommandPermissions` | `delegates` | calls Client.editCommandPermissions(this.id, commandID, permissions, reason) (Rust: the command id comes first, as in the JavaScript; index.d.ts omits it) |
| `structures/Guild.js` | `Guild.fetchSoundboardSounds` | `delegates` | calls shard.requestGuildSoundboardSounds({ guildIDs: [id], ...options }); an options guildIDs overrides the guild id (spread after; Rust: the method takes only the timeout, so the guild id is always used) |
| `structures/Guild.js` | `Guild.getCommandPermissions` | `delegates` | calls Client.getCommandPermissions(this.id, commandID) (Rust: takes the command id, as the JavaScript does; index.d.ts omits it) |
| `structures/GuildAuditLogEntry.js` | `GuildAuditLogEntry.constructor` | `user-cached-only` | user is the cached user of user_id, undefined when not cached (no { id } fallback; Rust: None) |
| `structures/GuildAuditLogEntry.js` | `GuildAuditLogEntry.get:target` | `sticker` | below 100 return the guild sticker with id targetID; Eris throws a TypeError when the guild is not cached, the Rust port gives None |
| `structures/Interaction.js` | `Interaction.constructor` | `integration-owners` | authorizing_integration_owners keyed by integration type becomes { guildInstall: owners["0"], userInstall: owners["1"] }, both undefined when the map is absent (Rust: Option) |
| `structures/Interaction.js` | `Interaction._resolveChannel` | `overwrites-copied` | a guild non-thread channel without permission_overwrites gets a copy of the cached channel's overwrites (empty when not cached); changes made through the interaction never reach the cache (Rust: a guild channel kind without an overwrites field, such as a directory, gets none) |
| `structures/Invite.js` | `Invite.constructor` | `guild-absent` | without guild (group DM invite) guild is undefined (Rust: None) |
| `structures/Member.js` | `Member.constructor` | `user-missing-throws` | with a guild, no cached user and no data.user, throws "User associated with Member not found: <id>" (Rust: returns an error instead of panicking) |
| `structures/Message.js` | `parseInteractionMetadata` | `owners` | authorizing_integration_owners keyed by integration type becomes { guildInstall: owners["0"], userInstall: owners["1"] } (both undefined when absent; Rust: Option) |
| `structures/Message.js` | `Message.constructor` | `referenced-null` | referenced_message null (deleted) stays null; absent stays undefined (Rust: distinguishes absent and null) |
| `structures/Message.js` | `Message.get:cleanContent` | `no-author` | Eris throws when the message has no author; the Rust port skips the author replacement |
| `structures/Message.js` | `Message.get:cleanContent` | `mention-escaping-deprecated` | Eris inserts a zero-width space after the @ of every replaced mention and of @everyone and @here; the JSDoc marks this escaping [DEPRECATED], so it is excluded and the Rust port inserts nothing |
| `structures/ModalSubmitInteraction.js` | `ModalSubmitInteraction.constructor` | `message-not-read` | Eris does not read the message of a modal submitted from a component; the Rust port reads it when present (Discord sends it) |
| `structures/ModalSubmitInteraction.js` | `ModalSubmitInteraction.createFollowup` | `wait-overridable` | a wait key given in content overrides the default true (Rust: the content type has no wait key, so a followup always waits and returns the message) |
| `structures/UnknownInteraction.js` | `UnknownInteraction.createFollowup` | `wait-overridable` | a wait key given in content overrides the default true (Rust: the content type has no wait key, so a followup always waits and returns the message) |
| `structures/User.js` | `User.constructor` | `missing-client` | built without a client, Eris records an error that every URL getter needing the client throws later; the Rust port keeps a weak client handle, and those getters return Error::ClientDropped when the structure has no client or the client was dropped |
| `util/Opus.js` | `exports.createOpus` | `lazy-load` | the encoder libraries are loaded on first use only (Rust: the codec is compiled in, nothing is loaded) |
| `util/Opus.js` | `exports.createOpus` | `native-first` | @discordjs/opus is preferred; opusscript (Application.AUDIO) is the fallback (Rust: one pure Rust codec, opus-pure) |
| `util/Opus.js` | `exports.createOpus` | `no-encoder-throws` | throws Error('No opus encoder found, playing non-opus audio will not work.') when no encoder is available (Rust: the codec is always there; an invalid sampling rate or channel count is the error instead) |
| `voice/Piper.js` | `Piper.[util.inspect.custom]` | `debug` | same output as Base inspection (Rust: Debug implementation) |
| `voice/SharedStream.js` | `SharedStream.remove` | `remove` | removes it from voiceConnections and returns it (Rust: its pending ready hook is removed too) |
| `voice/SharedStream.js` | `SharedStream.[util.inspect.custom]` | `debug` | same output as Base inspection (Rust: Debug implementation) |
| `voice/streams/BaseTransformer.js` | `BaseTransformer.[util.inspect.custom]` | `debug` | same output as Base inspection (Rust: Debug implementation) |
| `voice/streams/DCAOpusTransformer.js` | `DCAOpusTransformer._transform` | `metadata-length` | a DCA1 metadata length that is negative or over 1 MiB fails the stream with "Invalid DCA metadata length: <n>" (Rust: Eris waits for that many bytes; security) |
| `voice/streams/FFmpegDuplex.js` | `FFmpegDuplex.constructor` | `event-delegation` | readable, data and end listeners go to the reader, drain and finish to the writer (Rust: AsyncRead and AsyncWrite halves; no event API) |
| `voice/streams/FFmpegDuplex.js` | `FFmpegDuplex.noop` | `noop` | no effect (Rust: also returns whether the process exited) |
| `voice/streams/FFmpegDuplex.js` | `FFmpegDuplex.setEncoding` | `reader` | applies to the reader half (Rust: output stays bytes); the encoding is only recorded for the caller |
| `voice/streams/FFmpegDuplex.js` | `FFmpegDuplex.[util.inspect.custom]` | `debug` | same output as Base inspection (Rust: Debug implementation) |
| `voice/streams/OggOpusTransformer.js` | `OggOpusTransformer.process` | `max-packet` | a packet spanning pages past 1 MiB is dropped with debug "Dropped an Ogg packet larger than 1048576 bytes" instead of being kept whole (Rust; security) |
| `voice/streams/PCMOpusTransformer.js` | `PCMOpusTransformer._destroy` | `free` | an encoder with a delete method (WebAssembly encoders) is freed (Rust: dropping the encoder frees it) |
| `voice/streams/WebmOpusTransformer.js` | `WebmOpusTransformer.readContent` | `skip` | an unknown element, or a known one larger than 1 MiB (debug "Skipped a <name> element of <size> bytes"), is skipped without buffering its content (Rust: Eris buffers it whole; security) |
| `voice/VoiceConnection.js` | `getAvailableEncryptionModes` | `rust` | both modes are always available in the Rust port |
| `voice/VoiceConnection.js` | `VoiceConnection.constructor` | `no-encryption` | without any encryption mode, throws "No voice encryption available. Use a Node.js build supporting AES-256-GCM, or install sodium-native or @stablelib/xchacha20poly1305" (cannot happen in the Rust port) |
| `voice/VoiceConnection.js` | `VoiceConnection.connect` | `close-4017` | 4017 (end-to-end encryption required) disconnects without reconnecting with Error "<code>: <reason>" plus " (end-to-end encryption is disabled by the daveEncryption option)" when DAVE is disabled (Eris adds " (end-to-end encryption requires the @snazzah/davey package)" when davey is missing, which cannot happen in the Rust port) |
| `voice/VoiceConnection.js` | `VoiceConnection.connect` | `udp-source` | only datagrams from the voice server's address are read, and the IP discovery answer must be type 2, 74 bytes long and carry the connection's SSRC (Rust: Eris reads any datagram; security) |
| `voice/VoiceConnection.js` | `VoiceConnection.connect` | `debug-secret` | the "Rec:" debug copy of SESSION_DESCRIPTION has its secret_key redacted (Rust: Eris emits the key in the debug event; security) |
| `voice/VoiceConnection.js` | `VoiceConnection.disconnect` | `close-error` | an error while closing is emitted as error (Rust: closing only queues the close frame and cannot fail, so nothing is emitted) |
| `voice/VoiceConnection.js` | `VoiceConnection.updateVoiceState` | `payload` | VOICE_STATE_UPDATE (op 4) { guild_id (null for a "call" connection), channel_id (null when none), self_mute, self_deaf } on the connection's shard (Rust: connections are guild connections, so guild_id is always the guild) |
| `voice/VoiceConnection.js` | `VoiceConnection._closeUDP` | `error` | a close error other than "Not running" is emitted as error (Rust: closing a UDP socket cannot fail, so nothing is emitted) |
| `voice/VoiceConnection.js` | `VoiceConnection._onUDPMessage` | `dave-no-session` | in an end-to-end encrypted call without DAVE session, frames carrying the DAVE marker are dropped (Rust: Eris passes them on still encrypted) |
| `voice/VoiceConnection.js` | `VoiceConnection._sendAudioFrame` | `no-session` | in an end-to-end encrypted call without DAVE session, frames other than silence are dropped (Rust: Eris sends them without end-to-end encryption; security) |
| `voice/VoiceConnection.js` | `VoiceConnection.[util.inspect.custom]` | `debug` | same output as Base inspection (Rust: Debug implementation without the secret key) |
| `voice/VoiceConnectionManager.js` | `VoiceConnectionManager.toJSON` | `props` | adds pendingGuilds (Rust: guild id -> pending channel id and options) to the given props |
| `voice/VoiceDataStream.js` | `VoiceDataStream.constructor` | `emitter` | the stream is an event emitter (Rust: a channel of received packets) |

## Appendix C. Bodies sent with only the Discord keys

In 17 functions Eris sends the caller's whole object, camelCase keys included (Discord ignores them). The port sends only the Discord keys, each from its typed option. Registry case `eris-extra-keys` in:

`Client.addGroupRecipient`, `Client.createGuildSoundboardSound`, `Client.createInteractionResponse`, `Client.createMessage`, `Client.createThread`, `Client.editGuildOnboarding`, `Client.editGuildSoundboardSound`, `Client.editGuildWidget`, `Client.editMessage`, `Client.editRole`, `Client.editWebhookMessage`, `Client.executeWebhook`, `Client.getGuildAuditLog`, `Client.getGuildScheduledEvents`, `Client.getRESTGuilds`, `Client.getRESTGuildScheduledEvent`, `Client.sendSoundboardSound`.

## Appendix D. Exclusions by category and kind

Full list, one line per item with its reason: `parity/excluded.toml`.

| Category | Kind | Entries |
|---|---|---|
| browser | `js.function` | 12 |
| browser | `dts.param` | 8 |
| browser | `dts.property` | 6 |
| browser | `js.require` | 6 |
| browser | `js.emit` | 5 |
| browser | `dts.method` | 4 |
| browser | `js.static_prop` | 4 |
| browser | `js.param_access` | 3 |
| browser | `dts.class` | 2 |
| browser | `dts.constructor` | 2 |
| browser | `export.cjs` | 2 |
| browser | `export.esm` | 2 |
| browser | `js.module_export` | 2 |
| browser | `js.class` | 2 |
| browser | `js.jsdoc_prop` | 1 |
| browser | `js.throw` | 1 |
| deprecated | `js.jsdoc_arg` | 113 |
| deprecated | `dts.param` | 96 |
| deprecated | `dts.constant` | 44 |
| deprecated | `dts.method` | 33 |
| deprecated | `dts.field` | 31 |
| deprecated | `js.param_access` | 27 |
| deprecated | `const.value` | 24 |
| deprecated | `js.function` | 18 |
| deprecated | `js.jsdoc_prop` | 15 |
| deprecated | `dts.property` | 11 |
| deprecated | `js.field_assign` | 10 |
| deprecated | `option` | 4 |
| deprecated | `dts.interface` | 3 |
| deprecated | `dts.type` | 3 |
| deprecated | `js.require` | 3 |
| deprecated | `js.rest_call` | 3 |
| deprecated | `js.emit` | 2 |
| deprecated | `endpoint` | 2 |
| deprecated | `dts.param_field` | 1 |
| deprecated | `dts.constructor` | 1 |
| deprecated | `dts.const` | 1 |
| deprecated | `export.cjs` | 1 |
| deprecated | `js.module_export` | 1 |
| etf | `js.require` | 2 |

Registry cases excluded: 75 (browser 1, deprecated 74).

Whole functions excluded (deprecated): `Client.createThreadWithoutMessage`, `Client.editNickname`, `Client.get:privateChannelMap`, `Client.get:privateChannels`, `Client.getGuildAuditLogs`, `Client.getNitroStickerPacks`, `Client.getOpenIDUserInfo`, `Guild.editNickname`, `Guild.getAuditLogs`, `Invite.constructor/call:map`, `Member.get:permission`, `RequestHandler.constructor/once:shardPreReady`, `TextChannel.createThreadWithoutMessage`, `VoiceConnection._sendAudioPacket`, `exports`.

Flagged deprecated by the extractor but ported, with only a behavior excluded:

- `Client.constructor@arg:options.requestTimeout`: keeps the option, still the timeout of gateway member and soundboard requests; excludes its effect on REST (RequestHandler falls back to it).
- `Client.constructor@arg:token`: keeps the token argument; excludes what is deprecated is passing a bot token without the `Bot ` prefix; Eris has no code path of its own for it (bot is false for such a token), so nothing is removed.
- `Client.getGuildAuditLog@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Client.getMessageReaction@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Client.getMessages@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Client.getRESTGuildMembers@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Client.getRESTGuilds@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Client.purgeChannel@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `DMChannel.getMessageReaction@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `DMChannel.getMessages@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Guild.getAuditLog@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Guild.getRESTMembers@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `GuildTextableChannel.getMessageReaction@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `GuildTextableChannel.getMessages@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `GuildTextableChannel.purge@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Message.getReaction@arg:options`: keeps the options object; excludes a number passed instead of the options object (JSDoc: [DEPRECATED] behavior).
- `Message@prop:cleanContent`: keeps cleanContent and its mention, role, channel and emoji replacements; excludes the zero-width space inserted after @ (JSDoc: this escaping is [DEPRECATED]).
