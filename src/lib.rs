//! Crate for getting weather data from a [WeatherFlow Tempest](https://tempest.earth/tempest-home-weather-system/) station
//!
//! ## Getting Started
//! Currently this crate can be used to retrieve weather data from a
//! WeatherFlow Tempest station over your local LAN. It does so by
//! receiving UDP broadcast packets from the station, parsing them,
//! and deserializing them.
//!
//! Check out the examples provided within the crate on how to get started.
//! At the moment you can receive all live weather events, subscribe to
//! specific weather hubs or stations based on serial number, or cache
//! incoming weather data so it's easier to retrieve specific data points,
//! like air temperature, station pressure, etc.
//!
//! ```no_run
//! use rtempest::udp::Tempest;
//!
//! #[tokio::main]
//! async fn main() -> std::io::Result<()> {
//!     let (tempest, mut receiver) = Tempest::builder().cache(true).listen().await?;
//!
//!     while let Some(event) = receiver.recv().await {
//!         println!("{event:?}");
//!
//!         // the cache keeps the latest values of each station
//!         if let Some(celsius) = tempest.get_air_temperature("ST-00000512") {
//!             println!("Air temperature: {celsius} °C");
//!         }
//!     }
//!
//!     Ok(())
//! }
//! ```
//!
//! ## References
//! - [`WeatherFlow UDP`](https://weatherflow.github.io/Tempest/api/udp/v171/)

// Libraries must not write to the terminal of the application, so use the log macros
#![cfg_attr(not(test), warn(clippy::print_stdout, clippy::print_stderr))]

pub mod data;
pub mod udp;

// the integration tests use the same helpers, so they are in the tests folder
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;

// compile the example in the README
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
