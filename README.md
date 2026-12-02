# eris-rust

A Discord library for Rust, ported from [Eris](https://github.com/abalabahaha/eris): one client
that combines the REST API, the gateway with sharding and a shared cache, plus interactions, a
prefix command framework and voice (DAVE end-to-end encryption included) behind cargo features.

**Status:** under construction. The port follows the milestones of [PLAN.md](PLAN.md); nothing is
usable yet.

## How the port is checked

The port is measured against the source it replaces, `@zygout/eris` 0.21.1:

- `parity/inventory.json` lists every class, method, option, endpoint, constant, gateway event and
  documented argument of Eris, extracted from its syntax tree by `tools/extract/extract.js`.
- `parity/registry/` describes the behavior of every Eris function, one edge case per line.
- `parity/excluded.toml` names the few things left out (deprecated APIs, browser support, ETF
  encoding), one by one, with the reason.
- `cargo xtask parity` runs the test suite and fails when an inventory entry has no status, when a
  finished entry points to a missing symbol or test, when an edge case has no passing test, or when
  the code holds placeholders.

## License

MIT. eris-rust is a derived work of Eris, copyright (c) 2016-2021 abalabahaha and the Eris
contributors; see [LICENSE](LICENSE).
