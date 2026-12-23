//! Data structures for managing WeatherFlow Tempest weather data

use log::debug;
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::Value;
use std::fmt;

/// Weather event types
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum EventType {
    Rain(RainStartEvent),
    Lightning(LightningStrikeEvent),
    RapidWind(RapidWindEvent),
    Observation(ObservationEvent),
    Air(ObservationAirEvent),
    Sky(ObservationSkyEvent),
    DeviceStatus(DeviceStatusEvent),
    HubStatus(HubStatusEvent),
}

impl EventType {
    /// Parse a UDP packet. The error describes why the packet is not a valid event.
    pub(crate) fn parse(packet: &[u8]) -> Result<Self, String> {
        let json: Value =
            serde_json::from_slice(packet).map_err(|e| format!("it is not valid JSON: {e}"))?;

        let Some(event_type) = json["type"].as_str().map(str::to_string) else {
            return Err("it has no event type".to_string());
        };

        match event_type.as_str() {
            "obs_st" => serde_json::from_value(json).map(Self::Observation),
            "obs_air" => serde_json::from_value(json).map(Self::Air),
            "obs_sky" => serde_json::from_value(json).map(Self::Sky),
            "hub_status" => serde_json::from_value(json).map(Self::HubStatus),
            "rapid_wind" => serde_json::from_value(json).map(Self::RapidWind),
            "evt_precip" => serde_json::from_value(json).map(Self::Rain),
            "evt_strike" => serde_json::from_value(json).map(Self::Lightning),
            "device_status" => serde_json::from_value(json).map(Self::DeviceStatus),
            _ => return Err(format!("the event type {event_type:?} is unknown")),
        }
        .map_err(|e| format!("the {event_type} event is invalid: {e}"))
    }

    /// Serial number of the station or hub that sent the event
    pub fn serial_number(&self) -> &str {
        match self {
            Self::Rain(event) => event.serial_number(),
            Self::Lightning(event) => event.serial_number(),
            Self::RapidWind(event) => event.serial_number(),
            Self::Observation(event) => event.serial_number(),
            Self::Air(event) => event.serial_number(),
            Self::Sky(event) => event.serial_number(),
            Self::DeviceStatus(event) => event.serial_number(),
            Self::HubStatus(event) => event.serial_number(),
        }
    }
}

impl From<HubStatusEvent> for Hub {
    /// Returns a `Hub` created from `HubStatusEvent`
    fn from(evt: HubStatusEvent) -> Self {
        let radio_stats = RadioStats {
            version: evt.radio_version(),
            reboot_count: evt.radio_reboot_count(),
            i2c_bus_error_count: evt.radio_i2c_error_count(),
            radio_status: evt.radio_status(),
            radio_network_id: evt.radio_network_id(),
        };

        Self {
            serial_number: evt.serial_number,
            firmware_revision: evt.firmware_revision,
            uptime: evt.uptime,
            rssi: evt.rssi,
            timestamp: evt.timestamp,
            reset_flags: evt.reset_flags.split(',').map(|s| s.to_string()).collect(),
            seq: evt.seq,
            fs: evt.fs,
            radio_stats,
            mqtt_stats: evt.mqtt_stats,
        }
    }
}

/// General cached hub related information
#[derive(Debug, Clone)]
pub struct Hub {
    pub serial_number: String,
    pub firmware_revision: String,
    pub uptime: u64,
    pub rssi: i16,
    pub timestamp: u64,
    pub reset_flags: Vec<String>,
    pub seq: u32,
    pub fs: Option<Vec<u32>>,
    pub radio_stats: RadioStats,
    pub mqtt_stats: Vec<u32>,
}

impl fmt::Display for Hub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "( Serial Number: {}, Firmware Revision: {}, Uptime: {}, RSSI: {}, Timestamp: {}, Reset Flags: {:?}, Seq: {}, Fs: {:?}, {:?}, MQTT Stats: {:?} )",
            self.serial_number,
            self.firmware_revision,
            self.uptime,
            self.rssi,
            self.timestamp,
            self.reset_flags,
            self.seq,
            self.fs,
            self.radio_stats,
            self.mqtt_stats,
        )
    }
}

/// General cached station information
#[derive(Debug, Clone, Default)]
pub struct Station {
    // general station info
    pub hub_sn: String,
    pub firmware_revision: Option<u16>,
    pub serial_number: String,
    /// Volts
    pub battery_voltage: Option<f32>,
    // common weather data
    /// °C
    pub air_temperature: Option<f32>,
    /// MB (millibars)
    pub station_pressure: Option<f32>,
    /// %
    pub relative_humidity: Option<f32>,
    pub lightning_strike_count: Option<f32>,
    /// km
    pub lightning_strike_avg_distance: Option<f32>,
    /// Lux
    pub illuminance: Option<f32>,
    /// UV index
    pub uv: Option<f32>,
    /// mm
    pub rain_amount_prev_minute: Option<f32>,
    /// Unix time, seconds
    pub prev_rain_timestamp: Option<u64>,
    /// m/s
    pub wind_lull: Option<f32>,
    /// m/s
    pub wind_avg: Option<f32>,
    /// m/s
    pub wind_gust: Option<f32>,
    /// Degrees
    pub wind_direction: Option<f32>,
    /// W/m²
    pub solar_radiation: Option<f32>,
    pub precipitation_type: Option<PrecipitationType>,
    // events
    pub observation: Option<ObservationEvent>,
    pub wind_event: Option<RapidWindEvent>,
    pub rain_event: Option<RainStartEvent>,
    pub lightning_event: Option<LightningStrikeEvent>,
    pub air_event: Option<ObservationAirEvent>,
    pub sky_event: Option<ObservationSkyEvent>,
    pub device_status: Option<DeviceStatusEvent>,
}

impl Station {
    /// Update the station with the values of an `ObservationEvent`
    pub(crate) fn update_observation(&mut self, event: ObservationEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.firmware_revision = Some(event.firmware_revision());
        self.battery_voltage = event.battery_voltage().ok().flatten();
        self.air_temperature = event.air_temperature().ok().flatten();
        self.station_pressure = event.station_pressure().ok().flatten();
        self.relative_humidity = event.relative_humidity().ok().flatten();
        self.lightning_strike_count = event.lightning_strike_count().ok().flatten();
        self.lightning_strike_avg_distance = event.lightning_avg_distance().ok().flatten();
        self.illuminance = event.illuminance().ok().flatten();
        self.uv = event.uv().ok().flatten();
        self.rain_amount_prev_minute = event.rain_amount_prev_min().ok().flatten();
        self.wind_lull = event.wind_lull().ok().flatten();
        self.wind_avg = event.wind_avg().ok().flatten();
        self.wind_gust = event.wind_gust().ok().flatten();
        self.wind_direction = event.wind_direction().ok().flatten();
        self.solar_radiation = event.solar_radiation().ok().flatten();
        self.precipitation_type = event.precip_type().ok();
        self.observation = Some(event);
    }

    /// Update the station with the values of an `ObservationAirEvent`
    pub(crate) fn update_air(&mut self, event: ObservationAirEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.firmware_revision = Some(event.firmware_revision());
        self.battery_voltage = event.battery_voltage().ok().flatten();
        self.air_temperature = event.air_temperature().ok().flatten();
        self.station_pressure = event.station_pressure().ok().flatten();
        self.relative_humidity = event.relative_humidity().ok().flatten();
        self.lightning_strike_count = event.lightning_strike_count().ok().flatten();
        self.lightning_strike_avg_distance = event.lightning_avg_distance().ok().flatten();
        self.air_event = Some(event);
    }

    /// Update the station with the values of an `ObservationSkyEvent`
    pub(crate) fn update_sky(&mut self, event: ObservationSkyEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.firmware_revision = Some(event.firmware_revision());
        self.battery_voltage = event.battery_voltage().ok().flatten();
        self.illuminance = event.illuminance().ok().flatten();
        self.uv = event.uv().ok().flatten();
        self.rain_amount_prev_minute = event.rain_amount_prev_min().ok().flatten();
        self.wind_lull = event.wind_lull().ok().flatten();
        self.wind_avg = event.wind_avg().ok().flatten();
        self.wind_gust = event.wind_gust().ok().flatten();
        self.wind_direction = event.wind_direction().ok().flatten();
        self.solar_radiation = event.solar_radiation().ok().flatten();
        self.precipitation_type = event.precip_type().ok();
        self.sky_event = Some(event);
    }

    /// Update the station with the values of a `RapidWindEvent`
    pub(crate) fn update_wind(&mut self, event: RapidWindEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.wind_event = Some(event);
    }

    /// Update the station with the values of a `RainStartEvent`
    pub(crate) fn update_rain(&mut self, event: RainStartEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.prev_rain_timestamp = Some(event.timestamp());
        self.rain_event = Some(event);
    }

    /// Update the station with the values of a `LightningStrikeEvent`
    pub(crate) fn update_lightning(&mut self, event: LightningStrikeEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.lightning_event = Some(event);
    }

    /// Update the station with the values of a `DeviceStatusEvent`
    pub(crate) fn update_device_status(&mut self, event: DeviceStatusEvent) {
        self.hub_sn = event.hub_sn().to_string();
        self.serial_number = event.serial_number().to_string();
        self.firmware_revision = Some(event.firmware_revision());
        self.battery_voltage = Some(event.battery_voltage());
        self.device_status = Some(event);
    }
}

impl From<ObservationEvent> for Station {
    /// Returns a `Station` created from an `ObservationEvent`
    fn from(event: ObservationEvent) -> Self {
        let mut station = Self::default();
        station.update_observation(event);
        station
    }
}

impl From<RapidWindEvent> for Station {
    /// Returns a `Station` created from a `RapidWindEvent`
    fn from(event: RapidWindEvent) -> Self {
        let mut station = Self::default();
        station.update_wind(event);
        station
    }
}

impl From<RainStartEvent> for Station {
    /// Returns a `Station` created from a `RainStartEvent`
    fn from(event: RainStartEvent) -> Self {
        let mut station = Self::default();
        station.update_rain(event);
        station
    }
}

impl From<LightningStrikeEvent> for Station {
    /// Returns a `Station` created from a `LightningStrikeEvent`
    fn from(event: LightningStrikeEvent) -> Self {
        let mut station = Self::default();
        station.update_lightning(event);
        station
    }
}

impl From<ObservationAirEvent> for Station {
    /// Returns a `Station` created from an `ObservationAirEvent`
    fn from(event: ObservationAirEvent) -> Self {
        let mut station = Self::default();
        station.update_air(event);
        station
    }
}

impl From<ObservationSkyEvent> for Station {
    /// Returns a `Station` created from an `ObservationSkyEvent`
    fn from(event: ObservationSkyEvent) -> Self {
        let mut station = Self::default();
        station.update_sky(event);
        station
    }
}

impl From<DeviceStatusEvent> for Station {
    /// Returns a `Station` created from a `DeviceStatusEvent`
    fn from(event: DeviceStatusEvent) -> Self {
        let mut station = Self::default();
        station.update_device_status(event);
        station
    }
}

/// Precipitation types
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PrecipitationType {
    None,
    Rain,
    Hail,
    RainHail, /* Experimental */
}

impl fmt::Display for PrecipitationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                PrecipitationType::None => "None",
                PrecipitationType::Rain => "Rain",
                PrecipitationType::Hail => "Hail",
                PrecipitationType::RainHail => "Rain + Hail (experimental)",
            }
        )
    }
}

/// Radio statuses
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RadioStatus {
    RadioOff,
    RadioOn,
    RadioActive,
    BLEConnected,
    Unknown,
}

impl fmt::Display for RadioStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                RadioStatus::RadioOff => "Radio Off",
                RadioStatus::RadioOn => "Radio On",
                RadioStatus::RadioActive => "Radio Active",
                RadioStatus::BLEConnected => "BLE Connected",
                RadioStatus::Unknown => "Unknown",
            }
        )
    }
}

/// Event error codes
#[derive(Debug, PartialEq)]
#[non_exhaustive]
pub enum EventError {
    ParseError,
    UnexpectedValue,
}

impl fmt::Display for EventError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                EventError::ParseError => "the event does not contain the value",
                EventError::UnexpectedValue => "the event contains an unknown value",
            }
        )
    }
}

impl std::error::Error for EventError {}

/// Deserialize an array, and reject it if it has fewer than `MIN` values
///
/// Events that use this can index up to `MIN` without a bounds check.
fn at_least<'de, D, T, const MIN: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let values = Vec::deserialize(deserializer)?;

    if values.len() < MIN {
        return Err(D::Error::custom(format!(
            "expected at least {MIN} values, got {}",
            values.len()
        )));
    }

    Ok(values)
}

/// Get a value from the first observation, or `None` if it is missing
fn value_at<T: Copy>(obs: &[Vec<T>], index: usize) -> Option<T> {
    obs.first()?.get(index).copied()
}

/// Get a value that can be null from the first observation, or `None` if it is missing
fn optional_f32_at(obs: &[Vec<Option<f64>>], index: usize) -> Option<Option<f32>> {
    value_at(obs, index).map(|value| value.map(|value| value as f32))
}

/// Format a value for display, or "unknown" if it is null or missing
fn or_unknown<T: fmt::Display>(value: Result<Option<T>, EventError>) -> String {
    match value {
        Ok(Some(value)) => value.to_string(),
        _ => "unknown".to_string(),
    }
}

/// Rain start event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RainStartEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    #[serde(deserialize_with = "at_least::<_, _, 1>")]
    evt: Vec<u64>,
}

impl fmt::Display for RainStartEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RainStartEvent Data (Timestamp: {}, Serial Number: {}, Hub Serial Number: {})",
            self.timestamp(),
            self.serial_number(),
            self.hub_sn(),
        )
    }
}

impl RainStartEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Time of the start of the rain (Unix time, seconds)
    pub fn timestamp(&self) -> u64 {
        self.evt[0]
    }
}

/// Lightning strike event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LightningStrikeEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    #[serde(deserialize_with = "at_least::<_, _, 3>")]
    evt: Vec<u64>,
}

impl fmt::Display for LightningStrikeEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "LightningStrikeEvent Data (Timestamp: {}, Serial Number: {}, Hub Serial Number: {}, Strike Distance: {} km, Energy: {})",
            self.timestamp(),
            self.serial_number(),
            self.hub_sn(),
            self.strike_distance(),
            self.strike_energy()
        )
    }
}

impl LightningStrikeEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Time of the lightning strike (Unix time, seconds)
    pub fn timestamp(&self) -> u64 {
        self.evt[0]
    }

    /// Distance of the lightning strike (km)
    pub fn strike_distance(&self) -> u64 {
        self.evt[1]
    }

    /// Energy of the lightning strike. The API does not give a unit.
    pub fn strike_energy(&self) -> u64 {
        self.evt[2]
    }
}

/// Rapid wind event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RapidWindEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    #[serde(deserialize_with = "at_least::<_, _, 3>")]
    ob: Vec<f64>,
}

impl fmt::Display for RapidWindEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RapidWindEvent Data (Timestamp: {}, Serial Number: {}, Hub Serial Number: {}, Wind Speed: {} m/s, Wind Direction: {}°)",
            self.timestamp(),
            self.serial_number(),
            self.hub_sn(),
            self.wind_speed_mps(),
            self.wind_direction()
        )
    }
}

impl RapidWindEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }
    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Time of the wind measurement (Unix time, seconds)
    pub fn timestamp(&self) -> u64 {
        self.ob[0] as u64
    }

    /// Wind speed (m/s)
    pub fn wind_speed_mps(&self) -> f32 {
        self.ob[1] as f32
    }

    /// Wind direction (degrees)
    pub fn wind_direction(&self) -> u16 {
        self.ob[2] as u16
    }
}

/// Observation air event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObservationAirEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    obs: Vec<Vec<Option<f64>>>,
    firmware_revision: u16,
}

impl fmt::Display for ObservationAirEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ObservationAirEvent Data (Timestamp: {}, Serial Number: {}, Hub SN: {}, Firmware Revision: {}, Station Pressure: {}, Air Temperature: {}, Relative Humidity: {}%, Lightning Strike Count: {}, Lightning Strike Avg Distance: {} km, Battery Voltage: {}V, Report Interval: {})",
            or_unknown(self.timestamp()),
            self.serial_number(),
            self.hub_sn(),
            self.firmware_revision(),
            or_unknown(self.station_pressure()),
            or_unknown(self.air_temperature()),
            or_unknown(self.relative_humidity()),
            or_unknown(self.lightning_strike_count()),
            or_unknown(self.lightning_avg_distance()),
            or_unknown(self.battery_voltage()),
            or_unknown(self.report_interval()),
        )
    }
}

impl ObservationAirEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Firmware revision of the station
    pub fn firmware_revision(&self) -> u16 {
        self.firmware_revision
    }

    /// Time of the observation (Unix time, seconds)
    pub fn timestamp(&self) -> Result<Option<u64>, EventError> {
        let data = value_at(&self.obs, 0).ok_or_else(|| {
            debug!(
                "Unable to retrieve timestamp from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as u64))
    }

    /// Station pressure (MB, millibars)
    pub fn station_pressure(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 1).ok_or_else(|| {
            debug!(
                "Unable to retrieve station pressure from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Air temperature (°C)
    pub fn air_temperature(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 2).ok_or_else(|| {
            debug!(
                "Unable to retrieve air temperature from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Relative humidity (%)
    pub fn relative_humidity(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 3).ok_or_else(|| {
            debug!(
                "Unable to retrieve relative humidity from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Lightning strike count
    pub fn lightning_strike_count(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 4).ok_or_else(|| {
            debug!(
                "Unable to retrieve lightning strike count from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Average distance of the lightning strikes (km)
    pub fn lightning_avg_distance(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 5).ok_or_else(|| {
            debug!(
                "Unable to retrieve lightning avg distance from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Battery voltage (V)
    pub fn battery_voltage(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 6).ok_or_else(|| {
            debug!(
                "Unable to retrieve battery voltage from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Time between reports (minutes)
    pub fn report_interval(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 7).ok_or_else(|| {
            debug!(
                "Unable to retrieve report interval from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }
}

/// Observation sky event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObservationSkyEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    obs: Vec<Vec<Option<f64>>>,
    firmware_revision: u16,
}

impl fmt::Display for ObservationSkyEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ObservationSkyEvent Data (Timestamp: {:?}, Serial Number: {}, Hub Serial Number: {}, Firmware Revision: {})",
            self.timestamp().unwrap_or_default(),
            self.serial_number(),
            self.hub_sn(),
            self.firmware_revision(),
        )
    }
}

impl ObservationSkyEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Firmware revision of the station
    pub fn firmware_revision(&self) -> u16 {
        self.firmware_revision
    }

    /// Time of the observation (Unix time, seconds)
    pub fn timestamp(&self) -> Result<Option<u64>, EventError> {
        match value_at(&self.obs, 0) {
            Some(value) => Ok(value.map(|value| value as u64)),
            None => {
                debug!(
                    "Unable to retrieve timestamp from {}",
                    std::any::type_name::<Self>()
                );
                Err(EventError::ParseError)
            }
        }
    }

    /// Illuminance (lux)
    pub fn illuminance(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 1).ok_or_else(|| {
            debug!(
                "Unable to retrieve illuminance from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// UV index
    pub fn uv(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 2).ok_or_else(|| {
            debug!(
                "Unable to retrieve UV from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Rain in the previous minute (mm)
    pub fn rain_amount_prev_min(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 3).ok_or_else(|| {
            debug!(
                "Unable to retrieve rain previous minute from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Wind lull, the minimum 3 second sample (m/s)
    pub fn wind_lull(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 4).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind lull from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Average wind speed in the report interval (m/s)
    pub fn wind_avg(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 5).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind avg from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Wind gust, the maximum 3 second sample (m/s)
    pub fn wind_gust(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 6).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind gust from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Wind direction (degrees)
    pub fn wind_direction(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 7).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind direction from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Battery voltage (V)
    pub fn battery_voltage(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 8).ok_or_else(|| {
            debug!(
                "Unable to retrieve battery voltage from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Time between reports (minutes)
    pub fn report_interval(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 9).ok_or_else(|| {
            debug!(
                "Unable to retrieve report interval from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Solar radiation (W/m²)
    pub fn solar_radiation(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 10).ok_or_else(|| {
            debug!(
                "Unable to retrieve solar radiation from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Rain since the start of the local day (mm)
    pub fn local_day_rain_accum(&self) -> Result<Option<f32>, EventError> {
        optional_f32_at(&self.obs, 11).ok_or_else(|| {
            debug!(
                "Unable to retrieve local day rain accumulation from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })
    }

    /// Precipitation type
    ///
    /// Returns an error if the value is `null`, missing or unknown. `PrecipitationType::None` means that the
    /// station reported no precipitation.
    pub fn precip_type(&self) -> Result<PrecipitationType, EventError> {
        match self
            .obs
            .first()
            .and_then(|vec| vec.get(12).copied())
            .unwrap_or_default()
        {
            Some(precip) => match precip as u16 {
                0 => Ok(PrecipitationType::None),
                1 => Ok(PrecipitationType::Rain),
                2 => Ok(PrecipitationType::Hail),
                3 => Ok(PrecipitationType::RainHail),
                _ => {
                    debug!("Unknown precipitation type");
                    Err(EventError::UnexpectedValue)
                }
            },
            None => {
                debug!(
                    "Unable to retrieve precipitation type from {}",
                    std::any::type_name::<Self>()
                );
                Err(EventError::ParseError)
            }
        }
    }

    /// Time between wind samples (seconds)
    pub fn wind_sample_interval(&self) -> Result<Option<f32>, EventError> {
        match optional_f32_at(&self.obs, 13) {
            Some(value) => Ok(value),
            None => {
                debug!(
                    "Unable to retrieve wind sample interval from {}",
                    std::any::type_name::<Self>()
                );
                Err(EventError::ParseError)
            }
        }
    }
}

/// Observation event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObservationEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    obs: Vec<Vec<Option<f64>>>,
    firmware_revision: u16,
}

impl fmt::Display for ObservationEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ObservationEvent Data (Timestamp: {}, Serial Number: {}, Hub SN: {}, Firmware Revision: {}, Wind Lull: {} m/s, Wind Avg: {} m/s, Wind Gust: {} m/s, Wind Direction: {}°, Wind Sample Interval: {}s, Station Pressure: {} MB, Air Temperature: {}°C, Relative Humidity: {}%, Illuminance: {} lux, UV: {} Index, Solar Radiation: {} W/m^2, Rain Previous Minute: {} mm, Precipitation: {}, Lightning Strike Avg Distance: {} km, Lightning Strike Count: {}, Battery: {}V, Report Interval: {} min(s)",
            or_unknown(self.timestamp()),
            self.serial_number(),
            self.hub_sn(),
            self.firmware_revision(),
            or_unknown(self.wind_lull()),
            or_unknown(self.wind_avg()),
            or_unknown(self.wind_gust()),
            or_unknown(self.wind_direction()),
            or_unknown(self.wind_sample_interval()),
            or_unknown(self.station_pressure()),
            or_unknown(self.air_temperature()),
            or_unknown(self.relative_humidity()),
            or_unknown(self.illuminance()),
            or_unknown(self.uv()),
            or_unknown(self.solar_radiation()),
            or_unknown(self.rain_amount_prev_min()),
            or_unknown(self.precip_type().map(Some)),
            or_unknown(self.lightning_avg_distance()),
            or_unknown(self.lightning_strike_count()),
            or_unknown(self.battery_voltage()),
            or_unknown(self.report_interval()),
        )
    }
}

impl ObservationEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Firmware revision of the station
    pub fn firmware_revision(&self) -> u16 {
        self.firmware_revision
    }

    /// Time of the observation (Unix time, seconds)
    pub fn timestamp(&self) -> Result<Option<u64>, EventError> {
        let data = value_at(&self.obs, 0).ok_or_else(|| {
            debug!(
                "Unable to retrieve timestamp from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as u64))
    }

    /// Wind lull, the minimum 3 second sample (m/s)
    pub fn wind_lull(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 1).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind lull from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Average wind speed in the report interval (m/s)
    pub fn wind_avg(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 2).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind average from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Wind gust, the maximum 3 second sample (m/s)
    pub fn wind_gust(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 3).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind gust from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Wind direction (degrees)
    pub fn wind_direction(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 4).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind direction from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Time between wind samples (seconds)
    pub fn wind_sample_interval(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 5).ok_or_else(|| {
            debug!(
                "Unable to retrieve wind sample interval from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Station pressure (MB, millibars)
    pub fn station_pressure(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 6).ok_or_else(|| {
            debug!(
                "Unable to retrieve station pressure from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Air temperature (°C)
    pub fn air_temperature(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 7).ok_or_else(|| {
            debug!(
                "Unable to retrieve air temperature from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Relative humidity (%)
    pub fn relative_humidity(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 8).ok_or_else(|| {
            debug!(
                "Unable to retrieve R/H from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Illuminance (lux)
    pub fn illuminance(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 9).ok_or_else(|| {
            debug!(
                "Unable to retrieve illuminance from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// UV index
    pub fn uv(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 10).ok_or_else(|| {
            debug!(
                "Unable to retrieve UV from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Solar radiation (W/m²)
    pub fn solar_radiation(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 11).ok_or_else(|| {
            debug!(
                "Unable to retrieve solar radiation from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Rain in the previous minute (mm)
    pub fn rain_amount_prev_min(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 12).ok_or_else(|| {
            debug!(
                "Unable to retrieve previous minute's rain amount from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Precipitation type
    ///
    /// Returns an error if the value is `null`, missing or unknown. `PrecipitationType::None` means that the
    /// station reported no precipitation.
    pub fn precip_type(&self) -> Result<PrecipitationType, EventError> {
        let data = value_at(&self.obs, 13).flatten().ok_or_else(|| {
            debug!(
                "Unable to retrieve precipitation type from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        match data as u16 {
            0 => Ok(PrecipitationType::None),
            1 => Ok(PrecipitationType::Rain),
            2 => Ok(PrecipitationType::Hail),
            3 => Ok(PrecipitationType::RainHail),
            _ => {
                debug!("Unknown precipitation type");
                Err(EventError::UnexpectedValue)
            }
        }
    }

    /// Average distance of the lightning strikes (km)
    pub fn lightning_avg_distance(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 14).ok_or_else(|| {
            debug!(
                "Unable to retrieve average distance of lightning strike from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Lightning strike count
    pub fn lightning_strike_count(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 15).ok_or_else(|| {
            debug!(
                "Unable to retrieve lightning strike count from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Battery voltage (V)
    pub fn battery_voltage(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 16).ok_or_else(|| {
            debug!(
                "Unable to retrieve battery voltage from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }

    /// Time between reports (minutes)
    pub fn report_interval(&self) -> Result<Option<f32>, EventError> {
        let data = value_at(&self.obs, 17).ok_or_else(|| {
            debug!(
                "Unable to retrieve report interval from {}",
                std::any::type_name::<Self>()
            );
            EventError::ParseError
        })?;

        Ok(data.map(|value| value as f32))
    }
}

/// Sensor status of a station, from a [`DeviceStatusEvent`]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorStatus(u32);

impl SensorStatus {
    /// The value from the station, with one bit for each status
    pub fn bits(self) -> u32 {
        self.0
    }

    /// No sensor reports a problem
    ///
    /// This ignores the power booster and the bits that are for internal use.
    pub fn is_ok(self) -> bool {
        self.0 & 0b1_1111_1111 == 0
    }

    /// The lightning sensor failed
    pub fn lightning_failed(self) -> bool {
        self.0 & 0b0_0000_0001 != 0
    }

    /// The lightning sensor detects noise
    pub fn lightning_noise(self) -> bool {
        self.0 & 0b0_0000_0010 != 0
    }

    /// The lightning sensor detects a disturber, which is interference that is not lightning
    pub fn lightning_disturber(self) -> bool {
        self.0 & 0b0_0000_0100 != 0
    }

    /// The pressure sensor failed
    pub fn pressure_failed(self) -> bool {
        self.0 & 0b0_0000_1000 != 0
    }

    /// The temperature sensor failed
    pub fn temperature_failed(self) -> bool {
        self.0 & 0b0_0001_0000 != 0
    }

    /// The relative humidity sensor failed
    pub fn humidity_failed(self) -> bool {
        self.0 & 0b0_0010_0000 != 0
    }

    /// The wind sensor failed
    pub fn wind_failed(self) -> bool {
        self.0 & 0b0_0100_0000 != 0
    }

    /// The precipitation sensor failed
    pub fn precipitation_failed(self) -> bool {
        self.0 & 0b0_1000_0000 != 0
    }

    /// The light and UV sensor failed
    pub fn light_uv_failed(self) -> bool {
        self.0 & 0b1_0000_0000 != 0
    }

    /// The station has a power booster
    pub fn power_booster_detected(self) -> bool {
        self.0 & 0x0000_0200 != 0
    }

    /// The power booster is depleted
    pub fn power_booster_depleted(self) -> bool {
        self.0 & 0x0000_8000 != 0
    }

    /// The power booster uses shore power
    pub fn power_booster_shore_power(self) -> bool {
        self.0 & 0x0001_0000 != 0
    }
}

/// Device status event for a station
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceStatusEvent {
    serial_number: String,
    r#type: String,
    hub_sn: String,
    timestamp: u64,
    uptime: u64,
    voltage: f32,
    firmware_revision: u16,
    rssi: i16,
    hub_rssi: i16,
    sensor_status: u32,
    debug: u8,
}

impl fmt::Display for DeviceStatusEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DeviceStatusEvent Data (Timestamp: {}, Serial Number: {}, Hub SN: {}, Firmware Revision: {}, Uptime: {}, Battery Voltage: {}V, RSSI: {}, Hub RSSI: {}, Debug Enabled: {})",
            self.timestamp(),
            self.serial_number(),
            self.hub_sn(),
            self.firmware_revision(),
            self.uptime(),
            self.battery_voltage(),
            self.rssi(),
            self.hub_rssi(),
            self.debugging_enabled()
        )
    }
}

impl DeviceStatusEvent {
    /// Serial number of the station
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Serial number of the hub that the station reports to
    pub fn hub_sn(&self) -> &str {
        &self.hub_sn
    }

    /// Time of the status report (Unix time, seconds)
    pub fn timestamp(&self) -> u64 {
        self.timestamp
    }

    /// Time since the last restart. The API does not give a unit.
    pub fn uptime(&self) -> u64 {
        self.uptime
    }

    /// Battery voltage (V)
    pub fn battery_voltage(&self) -> f32 {
        self.voltage
    }

    /// Firmware revision of the station
    pub fn firmware_revision(&self) -> u16 {
        self.firmware_revision
    }

    /// Signal strength (RSSI) of the station. The API does not give a unit.
    pub fn rssi(&self) -> i16 {
        self.rssi
    }

    /// Signal strength (RSSI) of the hub. The API does not give a unit.
    pub fn hub_rssi(&self) -> i16 {
        self.hub_rssi
    }

    /// Status of the sensors and the power booster
    pub fn sensor_status(&self) -> SensorStatus {
        SensorStatus(self.sensor_status)
    }

    /// Whether debugging is enabled on the station
    pub fn debugging_enabled(&self) -> bool {
        self.debug != 0
    }
}

/// Hub status event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubStatusEvent {
    serial_number: String,
    r#type: String,
    firmware_revision: String,
    uptime: u64,
    rssi: i16,
    timestamp: u64,
    reset_flags: String,
    seq: u32,
    fs: Option<Vec<u32>>,
    radio_stats: Vec<u32>,
    mqtt_stats: Vec<u32>,
}

impl fmt::Display for HubStatusEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "HubStatusEvent Data (Timestamp: {}, Serial Number: {}, Firmware Revision: {}, Uptime: {}, RSSI: {}, Reset Flags: \"{}\", Radio Status: {}, Radio Network ID: {})",
            self.timestamp(),
            self.serial_number(),
            self.firmware_revision(),
            self.uptime(),
            self.rssi(),
            self.reset_flags(),
            self.radio_status(),
            self.radio_network_id()
        )
    }
}

impl HubStatusEvent {
    /// Time of the status report (Unix time, seconds)
    pub fn timestamp(&self) -> u64 {
        self.timestamp
    }

    /// Serial number of the hub
    pub fn serial_number(&self) -> &str {
        &self.serial_number
    }

    /// Firmware revision of the hub
    pub fn firmware_revision(&self) -> &str {
        &self.firmware_revision
    }

    /// Time since the last restart. The API does not give a unit.
    pub fn uptime(&self) -> u64 {
        self.uptime
    }

    /// Signal strength (RSSI) of the hub. The API does not give a unit.
    pub fn rssi(&self) -> i16 {
        self.rssi
    }

    /// Reasons for the last restart, separated by commas. For example, `BOR` is a brownout reset and `POR` is a power reset.
    pub fn reset_flags(&self) -> &str {
        &self.reset_flags
    }

    /// Version of the radio
    pub fn radio_version(&self) -> u32 {
        self.radio_stats.first().copied().unwrap_or_default()
    }

    /// Number of times that the radio restarted
    pub fn radio_reboot_count(&self) -> u32 {
        self.radio_stats.get(1).copied().unwrap_or_default()
    }

    /// Number of I2C bus errors of the radio
    pub fn radio_i2c_error_count(&self) -> u32 {
        self.radio_stats.get(2).copied().unwrap_or_default()
    }

    /// Status of the radio
    pub fn radio_status(&self) -> RadioStatus {
        match self.radio_stats.get(3) {
            Some(0) => RadioStatus::RadioOff,
            Some(1) => RadioStatus::RadioOn,
            Some(3) => RadioStatus::RadioActive,
            Some(7) => RadioStatus::BLEConnected,
            _ => RadioStatus::Unknown,
        }
    }

    /// Network ID of the radio
    pub fn radio_network_id(&self) -> u32 {
        self.radio_stats.get(4).copied().unwrap_or_default()
    }
}

/// Radio stats from a hub status event
#[derive(Debug, Clone)]
pub struct RadioStats {
    pub version: u32,
    pub reboot_count: u32,
    pub i2c_bus_error_count: u32,
    pub radio_status: RadioStatus,
    pub radio_network_id: u32,
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn json_to_observation() {
        let json = b"{
            \"serial_number\": \"ST-00000512\",
            \"type\": \"obs_st\" ,
            \"hub_sn\": \"HB-00013030\",
            \"obs\": [
                [1588948614,0.18,0.22,0.27,144,6,1017.57,22.37,50.26,328,0.03,3,0.000000,0,0,0,2.410,1]
            ],
            \"firmware_revision\": 129
        }";

        let observation: ObservationEvent =
            serde_json::from_slice(json).expect("Unable to convert JSON to ObservationEvent");

        assert_eq!(observation.serial_number, "ST-00000512");
    }

    #[test]
    fn hubstatus_into_hub() {
        let hub_status = HubStatusEvent {
            serial_number: "HB-00000001".to_string(),
            r#type: "hub_status".to_string(),
            firmware_revision: "35".to_string(),
            uptime: 1670133,
            rssi: -62,
            timestamp: 1495724691,
            reset_flags: "BOR,PIN,POR".to_string(),
            seq: 48,
            fs: Some(vec![1, 0, 15675411, 524288]),
            radio_stats: vec![2, 1, 0, 3, 2839],
            mqtt_stats: vec![1, 0],
        };

        let hub: Hub = hub_status.clone().into();

        assert_eq!(hub.serial_number, "HB-00000001");
    }

    #[test]
    fn hub_and_event_have_the_same_radio_status() {
        for (code, status) in [
            (0, RadioStatus::RadioOff),
            (1, RadioStatus::RadioOn),
            (2, RadioStatus::Unknown),
            (3, RadioStatus::RadioActive),
            (7, RadioStatus::BLEConnected),
            (99, RadioStatus::Unknown),
        ] {
            let event = HubStatusEvent {
                serial_number: "HB-00000001".to_string(),
                r#type: "hub_status".to_string(),
                firmware_revision: "35".to_string(),
                uptime: 1670133,
                rssi: -62,
                timestamp: 1495724691,
                reset_flags: "BOR,PIN,POR".to_string(),
                seq: 48,
                fs: None,
                radio_stats: vec![2, 1, 0, code, 2839],
                mqtt_stats: vec![1, 0],
            };

            assert_eq!(event.radio_status(), status);
            assert_eq!(Hub::from(event).radio_stats.radio_status, status);
        }
    }

    #[test]
    fn observation_into_station() {
        let observation = ObservationEvent {
            serial_number: "ST-00000512".to_string(),
            hub_sn: "HB-00013030".to_string(),
            firmware_revision: 129,
            r#type: "obs_st".to_string(),
            obs: vec![vec![
                Some(1588948614.0),
                Some(0.18),
                Some(0.22),
                Some(0.27),
                Some(144.0),
                Some(6.0),
                Some(1017.57),
                Some(22.37),
                Some(50.26),
                Some(328.0),
                Some(0.03),
                Some(3.0),
                Some(0.000000),
                Some(0.0),
                Some(0.0),
                Some(0.0),
                Some(2.410),
                Some(1.0),
            ]],
        };

        let station: Station = observation.clone().into();

        assert_eq!(station.serial_number, "ST-00000512");

        assert_eq!(station.observation, Some(observation));
    }

    #[test]
    fn rapidwind_into_station() {
        let rapidwind = RapidWindEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "rapid_wind".to_string(),
            hub_sn: "HB-00000001".to_string(),
            ob: vec![1493322445.0, 2.3, 128.0],
        };

        let station: Station = rapidwind.clone().into();

        assert_eq!(station.serial_number, "SK-00008453");

        assert_eq!(station.wind_event, Some(rapidwind));
    }

    #[test]
    fn rain_into_station() {
        let rain = RainStartEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "evt_precip".to_string(),
            hub_sn: "HB-00000001".to_string(),
            evt: vec![1493322445],
        };

        let station: Station = rain.clone().into();

        assert_eq!(station.serial_number, "SK-00008453");

        assert_eq!(station.hub_sn, "HB-00000001");

        assert_eq!(station.rain_event, Some(rain));
    }

    #[test]
    fn lightning_into_station() {
        let lightning = LightningStrikeEvent {
            serial_number: "AR-00004049".to_string(),
            r#type: "evt_strike".to_string(),
            hub_sn: "HB-00000001".to_string(),
            evt: vec![1493322445, 27, 3848],
        };

        let station: Station = lightning.clone().into();

        assert_eq!(station.serial_number, "AR-00004049");

        assert_eq!(station.lightning_event, Some(lightning));
    }

    #[test]
    fn air_into_station() {
        let air = ObservationAirEvent {
            serial_number: "AR-00004049".to_string(),
            r#type: "obs_air".to_string(),
            hub_sn: "HB-00000001".to_string(),
            firmware_revision: 17,
            obs: vec![vec![
                Some(1493164835.0),
                Some(835.0),
                Some(10.0),
                Some(45.0),
                Some(0.0),
                Some(0.0),
                Some(3.46),
                Some(1.0),
            ]],
        };

        let station: Station = air.clone().into();

        assert_eq!(station.serial_number, "AR-00004049");

        assert_eq!(station.air_event, Some(air));
    }

    #[test]
    fn sky_into_station() {
        let sky = ObservationSkyEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "obs_sky".to_string(),
            hub_sn: "HB-00000001".to_string(),
            firmware_revision: 29,
            obs: vec![vec![
                Some(1493321340.0),
                Some(9000.0),
                Some(10.0),
                Some(0.0),
                Some(2.6),
                Some(4.6),
                Some(7.4),
                Some(187.0),
                Some(3.12),
                Some(1.0),
                Some(130.0),
                None,
                Some(0.0),
                Some(3.0),
            ]],
        };

        let station: Station = sky.clone().into();

        assert_eq!(station.serial_number, "SK-00008453");

        assert_eq!(station.sky_event, Some(sky));
    }

    #[test]
    fn devicestatus_into_station() {
        let device = DeviceStatusEvent {
            serial_number: "AR-00004049".to_string(),
            r#type: "device_status".to_string(),
            hub_sn: "HB-00000001".to_string(),
            timestamp: 1510855923,
            uptime: 2189,
            voltage: 3.50,
            firmware_revision: 17,
            rssi: -17,
            hub_rssi: -87,
            sensor_status: 0,
            debug: 0,
        };

        let station: Station = device.clone().into();

        assert_eq!(station.serial_number, "AR-00004049");

        assert_eq!(station.device_status, Some(device));
    }

    #[test]
    fn get_data_from_rainstart_event() {
        let rain = RainStartEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "evt_precip".to_string(),
            hub_sn: "HB-00000001".to_string(),
            evt: vec![1493322445],
        };

        assert_eq!(rain.serial_number(), "SK-00008453");
        assert_eq!(rain.hub_sn(), "HB-00000001");
        assert_eq!(rain.timestamp(), 1493322445);
    }

    #[test]
    fn get_data_from_lightning_event() {
        let lightning = LightningStrikeEvent {
            serial_number: "AR-00004049".to_string(),
            r#type: "evt_strike".to_string(),
            hub_sn: "HB-00000001".to_string(),
            evt: vec![1493322445, 27, 3848],
        };

        assert_eq!(lightning.serial_number(), "AR-00004049");
        assert_eq!(lightning.hub_sn(), "HB-00000001");
        assert_eq!(lightning.timestamp(), 1493322445);
        assert_eq!(lightning.strike_distance(), 27);
        assert_eq!(lightning.strike_energy(), 3848);
    }

    #[test]
    fn get_data_from_rapidwind_event() {
        let rapidwind = RapidWindEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "rapid_wind".to_string(),
            hub_sn: "HB-00000001".to_string(),
            ob: vec![1493322445.0, 2.3, 128.0],
        };

        assert_eq!(rapidwind.serial_number(), "SK-00008453");
        assert_eq!(rapidwind.hub_sn(), "HB-00000001");
        assert_eq!(rapidwind.timestamp(), 1493322445);
        assert_eq!(rapidwind.wind_speed_mps(), 2.3);
        assert_eq!(rapidwind.wind_direction(), 128);
    }

    #[test]
    fn get_data_from_observationair_event() {
        let air = ObservationAirEvent {
            serial_number: "AR-00004049".to_string(),
            r#type: "obs_air".to_string(),
            hub_sn: "HB-00000001".to_string(),
            firmware_revision: 17,
            obs: vec![vec![
                Some(1493164835.0),
                Some(835.0),
                Some(10.0),
                Some(45.0),
                Some(0.0),
                Some(0.0),
                Some(3.46),
                Some(1.0),
            ]],
        };

        assert_eq!(air.serial_number(), "AR-00004049");
        assert_eq!(air.hub_sn(), "HB-00000001");
        assert_eq!(air.firmware_revision(), 17);
        assert_eq!(air.timestamp(), Ok(Some(1493164835)));
        assert_eq!(air.station_pressure(), Ok(Some(835.0)));
        assert_eq!(air.air_temperature(), Ok(Some(10.0)));
        assert_eq!(air.relative_humidity(), Ok(Some(45.0)));
        assert_eq!(air.lightning_strike_count(), Ok(Some(0.0)));
        assert_eq!(air.lightning_avg_distance(), Ok(Some(0.0)));
        assert_eq!(air.battery_voltage(), Ok(Some(3.46)));
        assert_eq!(air.report_interval(), Ok(Some(1.0)));
    }

    #[test]
    fn get_data_from_observationsky_event() {
        let sky = ObservationSkyEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "obs_sky".to_string(),
            hub_sn: "HB-00000001".to_string(),
            firmware_revision: 29,
            obs: vec![vec![
                Some(1493321340.0),
                Some(9000.0),
                Some(10.0),
                Some(0.0),
                Some(2.6),
                Some(4.6),
                Some(7.4),
                Some(187.0),
                Some(3.12),
                Some(1.0),
                Some(130.0),
                Some(0.0),
                Some(0.0),
                Some(3.0),
            ]],
        };

        assert_eq!(sky.serial_number(), "SK-00008453");
        assert_eq!(sky.hub_sn(), "HB-00000001");
        assert_eq!(sky.firmware_revision(), 29);
        assert_eq!(sky.timestamp(), Ok(Some(1493321340)));
        assert_eq!(sky.illuminance(), Ok(Some(9000.0)));
        assert_eq!(sky.uv(), Ok(Some(10.0)));
        assert_eq!(sky.rain_amount_prev_min(), Ok(Some(0.0)));
        assert_eq!(sky.wind_lull(), Ok(Some(2.6)));
        assert_eq!(sky.wind_avg(), Ok(Some(4.6)));
        assert_eq!(sky.wind_gust(), Ok(Some(7.4)));
        assert_eq!(sky.wind_direction(), Ok(Some(187.0)));
        assert_eq!(sky.battery_voltage(), Ok(Some(3.12)));
        assert_eq!(sky.report_interval(), Ok(Some(1.0)));
        assert_eq!(sky.solar_radiation(), Ok(Some(130.0)));
        assert_eq!(sky.local_day_rain_accum(), Ok(Some(0.0)));
        assert_eq!(sky.precip_type(), Ok(PrecipitationType::None));
        assert_eq!(sky.wind_sample_interval(), Ok(Some(3.0)));
    }

    #[test]
    fn get_data_from_observationevent() {
        let observation = ObservationEvent {
            serial_number: "ST-00000512".to_string(),
            hub_sn: "HB-00013030".to_string(),
            firmware_revision: 129,
            r#type: "obs_st".to_string(),
            obs: vec![vec![
                Some(1588948614.0),
                Some(0.18),
                Some(0.22),
                Some(0.27),
                Some(144.0),
                Some(6.0),
                Some(1017.57),
                Some(22.37),
                Some(50.26),
                Some(328.0),
                Some(0.03),
                Some(3.0),
                Some(0.000000),
                Some(0.0),
                Some(0.0),
                Some(0.0),
                Some(2.410),
                Some(1.0),
            ]],
        };

        assert_eq!(observation.serial_number(), "ST-00000512");
        assert_eq!(observation.hub_sn(), "HB-00013030");
        assert_eq!(observation.firmware_revision(), 129);
        assert_eq!(observation.timestamp(), Ok(Some(1588948614)));
        assert_eq!(observation.wind_lull(), Ok(Some(0.18)));
        assert_eq!(observation.wind_avg(), Ok(Some(0.22)));
        assert_eq!(observation.wind_gust(), Ok(Some(0.27)));
        assert_eq!(observation.wind_direction(), Ok(Some(144.0)));
        assert_eq!(observation.wind_sample_interval(), Ok(Some(6.0)));
        assert_eq!(observation.station_pressure(), Ok(Some(1017.57)));
        assert_eq!(observation.air_temperature(), Ok(Some(22.37)));
        assert_eq!(observation.relative_humidity(), Ok(Some(50.26)));
        assert_eq!(observation.illuminance(), Ok(Some(328.0)));
        assert_eq!(observation.uv(), Ok(Some(0.03)));
        assert_eq!(observation.solar_radiation(), Ok(Some(3.0)));
        assert_eq!(observation.rain_amount_prev_min(), Ok(Some(0.000000)));
        assert_eq!(observation.precip_type(), Ok(PrecipitationType::None));
        assert_eq!(observation.lightning_avg_distance(), Ok(Some(0.0)));
        assert_eq!(observation.lightning_strike_count(), Ok(Some(0.0)));
        assert_eq!(observation.battery_voltage(), Ok(Some(2.410)));
        assert_eq!(observation.report_interval(), Ok(Some(1.0)));
    }

    #[test]
    fn get_data_from_devicestatusevent() {
        let device = DeviceStatusEvent {
            serial_number: "AR-00004049".to_string(),
            r#type: "device_status".to_string(),
            hub_sn: "HB-00000001".to_string(),
            timestamp: 1510855923,
            uptime: 2189,
            voltage: 3.50,
            firmware_revision: 17,
            rssi: -17,
            hub_rssi: -87,
            sensor_status: 0,
            debug: 0,
        };

        assert_eq!(device.serial_number(), "AR-00004049");
        assert_eq!(device.hub_sn(), "HB-00000001");
        assert_eq!(device.timestamp(), 1510855923);
        assert_eq!(device.uptime(), 2189);
        assert_eq!(device.battery_voltage(), 3.50);
        assert_eq!(device.firmware_revision(), 17);
        assert_eq!(device.rssi(), -17);
        assert_eq!(device.hub_rssi(), -87);
        assert!(!device.debugging_enabled());
    }

    #[test]
    fn get_data_from_hubstatusevent() {
        let hub_status = HubStatusEvent {
            serial_number: "HB-00000001".to_string(),
            r#type: "hub_status".to_string(),
            firmware_revision: "35".to_string(),
            uptime: 1670133,
            rssi: -62,
            timestamp: 1495724691,
            reset_flags: "BOR,PIN,POR".to_string(),
            seq: 48,
            fs: Some(vec![1, 0, 15675411, 524288]),
            radio_stats: vec![2, 1, 0, 3, 2839],
            mqtt_stats: vec![1, 0],
        };

        assert_eq!(hub_status.serial_number(), "HB-00000001");
        assert_eq!(hub_status.firmware_revision(), "35");
        assert_eq!(hub_status.uptime(), 1670133);
        assert_eq!(hub_status.rssi(), -62);
        assert_eq!(hub_status.timestamp(), 1495724691);
        assert_eq!(hub_status.reset_flags(), "BOR,PIN,POR");
        assert_eq!(hub_status.radio_version(), 2);
        assert_eq!(hub_status.radio_reboot_count(), 1);
        assert_eq!(hub_status.radio_status(), RadioStatus::RadioActive);
        assert_eq!(hub_status.radio_network_id(), 2839);
    }

    #[test]
    fn short_observations_return_errors() {
        const ERR: Result<Option<f32>, EventError> = Err(EventError::ParseError);

        for obs in [vec![], vec![vec![]]] {
            let st = ObservationEvent {
                serial_number: "ST-00000512".to_string(),
                r#type: "obs_st".to_string(),
                hub_sn: "HB-00013030".to_string(),
                obs: obs.clone(),
                firmware_revision: 129,
            };
            assert_eq!(st.timestamp(), Err(EventError::ParseError));
            assert_eq!(st.wind_lull(), ERR);
            assert_eq!(st.wind_avg(), ERR);
            assert_eq!(st.wind_gust(), ERR);
            assert_eq!(st.wind_direction(), ERR);
            assert_eq!(st.wind_sample_interval(), ERR);
            assert_eq!(st.station_pressure(), ERR);
            assert_eq!(st.air_temperature(), ERR);
            assert_eq!(st.relative_humidity(), ERR);
            assert_eq!(st.illuminance(), ERR);
            assert_eq!(st.uv(), ERR);
            assert_eq!(st.solar_radiation(), ERR);
            assert_eq!(st.rain_amount_prev_min(), ERR);
            assert_eq!(st.precip_type(), Err(EventError::ParseError));
            assert_eq!(st.lightning_avg_distance(), ERR);
            assert_eq!(st.lightning_strike_count(), ERR);
            assert_eq!(st.battery_voltage(), ERR);
            assert_eq!(st.report_interval(), ERR);

            let air = ObservationAirEvent {
                serial_number: "AR-00004049".to_string(),
                r#type: "obs_air".to_string(),
                hub_sn: "HB-00000001".to_string(),
                obs,
                firmware_revision: 17,
            };
            assert_eq!(air.timestamp(), Err(EventError::ParseError));
            assert_eq!(air.station_pressure(), ERR);
            assert_eq!(air.air_temperature(), ERR);
            assert_eq!(air.relative_humidity(), ERR);
            assert_eq!(air.lightning_strike_count(), ERR);
            assert_eq!(air.lightning_avg_distance(), ERR);
            assert_eq!(air.battery_voltage(), ERR);
            assert_eq!(air.report_interval(), ERR);
        }

        let sky = ObservationSkyEvent {
            serial_number: "SK-00008453".to_string(),
            r#type: "obs_sky".to_string(),
            hub_sn: "HB-00000001".to_string(),
            obs: vec![vec![]],
            firmware_revision: 29,
        };
        assert_eq!(sky.timestamp(), Err(EventError::ParseError));
        assert_eq!(sky.wind_sample_interval(), Err(EventError::ParseError));
    }

    #[test]
    fn missing_radio_stats_use_defaults() {
        let hub_status = HubStatusEvent {
            serial_number: "HB-00000001".to_string(),
            r#type: "hub_status".to_string(),
            firmware_revision: "35".to_string(),
            uptime: 1670133,
            rssi: -62,
            timestamp: 1495724691,
            reset_flags: "BOR,PIN,POR".to_string(),
            seq: 48,
            fs: None,
            radio_stats: vec![],
            mqtt_stats: vec![],
        };

        assert_eq!(hub_status.radio_version(), 0);
        assert_eq!(hub_status.radio_reboot_count(), 0);
        assert_eq!(hub_status.radio_i2c_error_count(), 0);
        assert_eq!(hub_status.radio_status(), RadioStatus::Unknown);
        assert_eq!(hub_status.radio_network_id(), 0);
    }

    #[test]
    fn event_error_is_a_standard_error() {
        let error: Box<dyn std::error::Error> = EventError::ParseError.into();

        assert_eq!(error.to_string(), "the event does not contain the value");
    }

    #[test]
    fn invalid_packets_are_described() {
        for (packet, reason) in [
            ("not json", "it is not valid JSON"),
            ("{}", "it has no event type"),
            ("[1, 2]", "it has no event type"),
            (r#"{"type":"new"}"#, r#"the event type "new" is unknown"#),
            (
                r#"{"type":"evt_precip"}"#,
                "the evt_precip event is invalid",
            ),
        ] {
            let error = EventType::parse(packet.as_bytes()).expect_err("Packet was accepted");

            assert!(error.starts_with(reason), "{error}");
        }
    }

    #[test]
    fn sensor_status_flags() {
        type Flag = fn(SensorStatus) -> bool;

        let status = |bits: u32| {
            let event: DeviceStatusEvent = serde_json::from_value(serde_json::json!({
                "serial_number":"ST-1","type":"device_status","hub_sn":"HB-1","timestamp":1,
                "uptime":1,"voltage":2.5,"firmware_revision":17,"rssi":-17,"hub_rssi":-87,
                "sensor_status":bits,"debug":0
            }))
            .expect("Invalid device status");
            event.sensor_status()
        };
        let flags: [(u32, Flag); 12] = [
            (0b0_0000_0001, SensorStatus::lightning_failed),
            (0b0_0000_0010, SensorStatus::lightning_noise),
            (0b0_0000_0100, SensorStatus::lightning_disturber),
            (0b0_0000_1000, SensorStatus::pressure_failed),
            (0b0_0001_0000, SensorStatus::temperature_failed),
            (0b0_0010_0000, SensorStatus::humidity_failed),
            (0b0_0100_0000, SensorStatus::wind_failed),
            (0b0_1000_0000, SensorStatus::precipitation_failed),
            (0b1_0000_0000, SensorStatus::light_uv_failed),
            (0x0000_0200, SensorStatus::power_booster_detected),
            (0x0000_8000, SensorStatus::power_booster_depleted),
            (0x0001_0000, SensorStatus::power_booster_shore_power),
        ];

        // each bit sets one flag only
        for (bit, _) in flags {
            assert_eq!(status(bit).bits(), bit);
            for (other, is_set) in flags {
                assert_eq!(is_set(status(bit)), bit == other, "{bit:#x} {other:#x}");
            }
            // the bits from 0x200 are for the power booster, not for sensors
            assert_eq!(status(bit).is_ok(), bit >= 0x200, "{bit:#x}");
        }

        assert!(status(0).is_ok());
        // 0x400 is for internal use
        assert!(status(0x400).is_ok());
    }
}
