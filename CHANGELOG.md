# Change Log

## [Unreleased]

- Fix the first cached observation from a station. The wind average, wind direction, lightning count and lightning distance were incorrect.
- Fix a panic that stopped the listener. A packet with too few values caused the panic.
- Fix `get_prev_rain_start`. It returned `None` if the station was already in the cache.
- Do not print to the terminal. The crate now sends its messages to the `log` crate.
- Stop the listener and release the port when no code uses the data.
- Update the cache even if the application does not read the receiver. With the cache on, the receiver holds a maximum of 256 unread events. When it is full, the listener discards new events.
- **Breaking:** Observation timestamps are now `u64`. The `f32` timestamps had an error of up to 64 seconds.

[Unreleased]: https://github.com/rorynugent/rtempest/compare/0.1.2...HEAD

## [0.1.2] - 2026-12-22

- Raise minimum `serde_json` to 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659)
- Raise minimum `tokio` to 1.53.3 (RUSTSEC-2026-0386)
- Reduce `tokio` features to `net`, `rt` and `sync`. If you relied on this crate to enable `macros` or `rt-multi-thread`, enable them in your own `Cargo.toml`
- Set minimum supported Rust version to 1.85

[0.1.2]: https://github.com/rorynugent/rtempest/compare/0.1.1...0.1.2

## [0.1.1] - 2026-01-12

- Dependency updates
- Update Cargo.toml
- Clippy fixes from toolchain update

[0.1.1]: https://github.com/rorynugent/rtempest/compare/1a31c4dad9c4dc5c3c54730cdbd554b718b8d225...0.1.1