# Change Log

## [Unreleased]

## [0.2.3] - 2027-01-02

- Show timestamps in the text of events and hubs as a date and time in UTC. For example, `2026-12-27 16:17:52 UTC`, not `1798388272`.
- Show the unit of the uptime, which is seconds, in the text and the documentation.

## [0.2.2] - 2026-12-27

- Add `Tempest::get_rapid_wind`. It returns the latest rapid wind event, so the speed, direction and time come from one sample.
- Add notes to the documentation of `get_wind_speed` and `get_wind_direction`. The two values come from different events.
- Add `Display` for `EventType`. It writes the same text as the event inside.
- Fix the timestamp in the text of a sky event. It showed `Some(1493321340)`, not `1493321340`.
- Add a note to the `SensorStatus` documentation. A station can report that a sensor failed while the sensor still sends correct values.

## [0.2.1] - 2026-12-22

- Add `Tempest::get_stations` and `Tempest::get_hubs`. They return all stations and hubs in the cache.
- Add `DeviceStatusEvent::sensor_status`. It shows if a sensor failed, and the status of the power booster.
- Add the requirements to the README.

## [0.2.0] - 2026-12-22

- Fix the first cached observation from a station. The wind average, wind direction, lightning count and lightning distance were incorrect.
- Fix a panic that stopped the listener. A packet with too few values caused the panic.
- Fix `get_prev_rain_start`. It returned `None` if the station was already in the cache.
- Fix the hub serial number of a station that the cache adds from a rain event. It was the serial number of the station.
- Fix the radio status of a cached hub. An unknown status is now `Unknown`, not `RadioOff` or `RadioActive`.
- Update each cached station and hub in one step. Before, the application could read old and new values together.
- Limit the cache to 256 stations and 256 hubs. When the cache is full, it ignores new serial numbers and continues to update the known ones.
- Do not print to the terminal. The crate now sends its messages to the `log` crate.
- Stop the listener after 100 receive errors in a row. Before, a broken socket caused an endless loop.
- Stop the listener and release the port when no code uses the data.
- Update the cache even if the application does not read the receiver. With the cache on, the receiver holds a maximum of 256 unread events. When it is full, the listener discards new events.
- **Breaking:** Observation timestamps are now `u64`. The `f32` timestamps had an error of up to 64 seconds.
- **Breaking:** Remove the `get_` prefix from the event accessors. For example, `get_timestamp` is now `timestamp`. Text accessors now return `&str`.
- **Breaking:** Use the same full name for each value:
  - `ObservationEvent::get_rh` is now `relative_humidity`.
  - `ObservationAirEvent::get_lightning_count` is now `lightning_strike_count`.
  - `ObservationSkyEvent::get_rain_prev_min` is now `rain_amount_prev_min`.
  - `Tempest::get_lux` is now `get_illuminance`.
  - `Tempest::get_lightning_count` is now `get_lightning_strike_count`.
  - `Tempest::get_rain_prev_min` is now `get_rain_amount_prev_min`.
- **Breaking:** The `listen_udp` functions now return an `io::Result`. They return an error if the port is not available. Before, they caused a panic.
- **Breaking:** Accept `null` values in `ObservationEvent` and `ObservationAirEvent`. Before, one `null` value discarded the full observation. The accessors now return `Ok(None)` for a `null` value, but `precip_type` returns an error.
- **Breaking:** The radio and MQTT statistics of a hub are now `u32`. Before, a large value discarded the full hub event.
- **Breaking:** Remove `mock`, `test_common` and `Inner` from the public API. They were only for tests and internal use.
- **Breaking:** The public enums are now `#[non_exhaustive]`. Add a `_` arm to each `match` on these enums.
- Add `Tempest::builder`. Use it to set the address, the port, the station filter and the cache.
- Add `Tempest::local_addr`. It returns the address and the port of the listener.
- `EventError` now implements `std::error::Error`.
- Add `EventType::serial_number`. It returns the serial number of the station or hub.
- Add the units to the documentation, and add a code example to the README.

## [0.1.2] - 2026-12-22

- Raise minimum `serde_json` to 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659)
- Raise minimum `tokio` to 1.53.3 (RUSTSEC-2026-0386)
- Reduce `tokio` features to `net`, `rt` and `sync`. If you relied on this crate to enable `macros` or `rt-multi-thread`, enable them in your own `Cargo.toml`
- Set minimum supported Rust version to 1.85

## [0.1.1] - 2026-01-12

- Dependency updates
- Update Cargo.toml
- Clippy fixes from toolchain update

[Unreleased]: https://github.com/rorynugent/rtempest/compare/0.2.3...HEAD
[0.2.3]: https://github.com/rorynugent/rtempest/compare/0.2.2...0.2.3
[0.2.2]: https://github.com/rorynugent/rtempest/compare/0.2.1...0.2.2
[0.2.1]: https://github.com/rorynugent/rtempest/compare/0.2.0...0.2.1
[0.2.0]: https://github.com/rorynugent/rtempest/compare/0.1.2...0.2.0
[0.1.2]: https://github.com/rorynugent/rtempest/compare/0.1.1...0.1.2
[0.1.1]: https://github.com/rorynugent/rtempest/compare/1a31c4dad9c4dc5c3c54730cdbd554b718b8d225...0.1.1