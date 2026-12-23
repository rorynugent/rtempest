# rTempest 🫖

[![Crates.io Version][crates-badge]][crates-url]
![CI](https://github.com/rorynugent/rtempest/actions/workflows/ci.yml/badge.svg)

[crates-badge]: https://img.shields.io/crates/v/rtempest
[crates-url]: https://crates.io/crates/rtempest

[Changelog](https://github.com/rorynugent/rtempest/blob/main/CHANGELOG.md) |
[Docs](https://docs.rs/rtempest/latest/rtempest/)

## Overview

Retrieves and parses weather data from a WeatherFlow Tempest station.

Supports Tempest UDP reference [v171](https://weatherflow.github.io/Tempest/api/udp/v171/).

## Features
 - Live notification of weather events
 - Caching of the most recent weather event
 - Get hub information
 - Retrieval of specific station or hub data, e.g. last temperature reading, average wind speed, station battery voltage, etc.
 - Subscribe to events for specific stations
 - Asynchronous implementation using [Tokio](https://tokio.rs/)

## Examples

Add the crate and Tokio to your project:

```sh
cargo add rtempest
cargo add tokio --features macros,rt-multi-thread
```

Print each event, and read the latest air temperature from the cache:

```rust,no_run
use rtempest::udp::Tempest;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let (tempest, mut receiver) = Tempest::builder().cache(true).listen().await?;

    while let Some(event) = receiver.recv().await {
        println!("{event:?}");

        // the cache keeps the latest values of each station
        if let Some(celsius) = tempest.get_air_temperature("ST-00000512") {
            println!("Air temperature: {celsius} °C");
        }
    }

    Ok(())
}
```

More examples:

- [udp.rs](https://github.com/rorynugent/rtempest/blob/main/examples/udp.rs): receive all events
- [udp_cache.rs](https://github.com/rorynugent/rtempest/blob/main/examples/udp_cache.rs): receive all events and cache the latest data
- [udp_subscribe.rs](https://github.com/rorynugent/rtempest/blob/main/examples/udp_subscribe.rs): receive events only from specific serial numbers
