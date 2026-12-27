//! Primary interface for WeatherFlow Tempest weather data over UDP

use crate::data::*;
use log::{debug, error, warn};
use std::future::{Future, poll_fn};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::pin;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::task::Poll;
use tokio::net::UdpSocket;
use tokio::sync::{
    mpsc,
    mpsc::{Receiver, Sender, error::TrySendError},
};

/// Default Tempest UDP port
const DEFAULT_PORT: u16 = 50222;

/// Default UDP buffer size used in this crate
const DEFAULT_BUFFER_SIZE: usize = 4096;

/// Number of events the channel holds before the receiver reads them
///
/// This is large enough to hold a burst of packets that arrives before the receiver gets to run.
const CHANNEL_CAPACITY: usize = 256;

/// Maximum number of stations, and of hubs, in the cache
///
/// Any device on the network can send packets with new serial numbers, so the cache needs a limit.
const MAX_CACHED: usize = 256;

/// Number of receive errors in a row that stops the listener
///
/// A broken socket returns an error immediately each time, so the listener must not try again forever.
const MAX_RECEIVE_ERRORS: usize = 100;

/// Inner data structure of `Tempest` containing cached hubs and stations
#[derive(Clone)]
struct Inner {
    hubs_cached: Vec<Hub>,
    stations_cached: Vec<Station>,
}

impl Inner {
    fn new() -> Self {
        Inner {
            hubs_cached: Vec::new(),
            stations_cached: Vec::new(),
        }
    }

    /// Store the data of an event
    fn update(&mut self, event: EventType) {
        if let EventType::HubStatus(event) = event {
            self.update_hub(event.into());
            return;
        }

        let Some(station) = self.station(event.serial_number()) else {
            warn!("Not caching a new station because the cache is full");
            return;
        };

        match event {
            EventType::Observation(event) => station.update_observation(event),
            EventType::Air(event) => station.update_air(event),
            EventType::Sky(event) => station.update_sky(event),
            EventType::RapidWind(event) => station.update_wind(event),
            EventType::Rain(event) => station.update_rain(event),
            EventType::Lightning(event) => station.update_lightning(event),
            EventType::DeviceStatus(event) => station.update_device_status(event),
            // handled above
            EventType::HubStatus(_) => {}
        }
    }

    /// Get the station with this serial number, and add it first if it is new
    ///
    /// Returns `None` if the station is new and the cache is full.
    fn station(&mut self, serial_number: &str) -> Option<&mut Station> {
        let position = self
            .stations_cached
            .iter()
            .position(|station| station.serial_number == serial_number);

        let index = match position {
            Some(index) => index,
            None if self.stations_cached.len() >= MAX_CACHED => return None,
            None => {
                self.stations_cached.push(Station::default());
                self.stations_cached.len() - 1
            }
        };

        self.stations_cached.get_mut(index)
    }

    /// Replace the hub with the same serial number, or add it if it is new and the cache is not full
    fn update_hub(&mut self, hub: Hub) {
        let is_full = self.hubs_cached.len() >= MAX_CACHED;

        match self
            .hubs_cached
            .iter_mut()
            .find(|cached| cached.serial_number == hub.serial_number)
        {
            Some(cached) => *cached = hub,
            None if is_full => warn!("Not caching a new hub because the cache is full"),
            None => self.hubs_cached.push(hub),
        }
    }
}

/// Options for a listener. Create one with [`Tempest::builder`].
///
/// ```no_run
/// use rtempest::udp::Tempest;
///
/// # async fn example() -> std::io::Result<()> {
/// let (tempest, mut receiver) = Tempest::builder()
///     .port(50223)
///     .stations(["ST-00000512"])
///     .cache(true)
///     .listen()
///     .await?;
///
/// while let Some(event) = receiver.recv().await {
///     println!("{event:?}");
///     println!("{:?}", tempest.get_air_temperature("ST-00000512"));
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, Default)]
#[must_use = "a listener only starts when you call `listen`"]
pub struct TempestBuilder {
    address: Option<Ipv4Addr>,
    port: Option<u16>,
    stations: Option<Vec<String>>,
    cache: bool,
}

impl TempestBuilder {
    /// Listen on this local address. The default is `0.0.0.0`, which is all network interfaces.
    pub fn address(mut self, address: Ipv4Addr) -> Self {
        self.address = Some(address);
        self
    }

    /// Listen on this port. The default is 50222, which is the port that a Tempest hub sends to.
    ///
    /// Use 0 to let the system select a free port, and [`Tempest::local_addr`] to find it.
    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    /// Only receive events from these serial numbers. The default is all events.
    ///
    /// Hub status events have the serial number of the hub, so add it to receive them. This does not change
    /// the cache, which keeps the data of all stations and hubs.
    pub fn stations<I>(mut self, serial_numbers: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.stations = Some(serial_numbers.into_iter().map(Into::into).collect());
        self
    }

    /// Keep the latest data of each station and hub in the [`Tempest`] instance. The default is `false`.
    ///
    /// The cache holds a maximum of 256 stations and 256 hubs. When it is full, it ignores new serial numbers
    /// and continues to update the known ones. The receiver still gets all events.
    ///
    /// See [`Tempest::listen_udp_with_cache`] for how the cache changes the listener.
    pub fn cache(mut self, cache: bool) -> Self {
        self.cache = cache;
        self
    }

    /// Start the listener
    ///
    /// The listener stops after 100 receive errors in a row. The receiver then returns `None`, and the cache
    /// does not update.
    ///
    /// Without the cache, the `Tempest` instance contains no data. The port stays open until you drop both the
    /// instance and the receiver.
    ///
    /// Returns an error if the port is not available, for example because another listener uses it.
    pub async fn listen(self) -> io::Result<(Tempest, Receiver<EventType>)> {
        Tempest::listen_udp_internal(self.address, self.port, self.cache, self.stations).await
    }
}

/// Tempest hub and station interface
#[derive(Clone)]
pub struct Tempest {
    /// Thread safe receiver for UDP socket data
    recv: Arc<UdpSocket>,
    /// Thread safe read-write lock on inner data (cached data)
    inner: Arc<RwLock<Inner>>,
}

impl Tempest {
    /// Set the address, port, station filter and cache of a listener before it starts
    pub fn builder() -> TempestBuilder {
        TempestBuilder::default()
    }

    /// Returns the local address and port of the listener
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.recv.local_addr()
    }

    async fn bind(ip: Option<Ipv4Addr>, port: Option<u16>) -> io::Result<Self> {
        let ip = ip.unwrap_or(Ipv4Addr::new(0, 0, 0, 0));
        let port = port.unwrap_or(DEFAULT_PORT);

        let sock = UdpSocket::bind((ip, port)).await?;

        Ok(Self {
            recv: Arc::new(sock),
            inner: Arc::new(RwLock::new(Inner::new())),
        })
    }

    /// Grabs the shared read lock of the inner
    fn read_inner(&self) -> RwLockReadGuard<'_, Inner> {
        self.inner.read().expect("Unable to acquire read lock")
    }

    /// Grabs the exclusive write lock of the inner
    fn write_inner(&self) -> RwLockWriteGuard<'_, Inner> {
        self.inner.write().expect("Unable to acquire write lock")
    }

    /// Returns a count of the number of stations cached
    pub fn station_count(&self) -> usize {
        self.read_inner().stations_cached.len()
    }

    /// Returns a count of the number of hubs cached
    pub fn hub_count(&self) -> usize {
        self.read_inner().hubs_cached.len()
    }

    /// Retrieve all stations from the cache
    ///
    /// Use this to find the serial numbers of your stations.
    pub fn get_stations(&self) -> Vec<Station> {
        self.read_inner().stations_cached.clone()
    }

    /// Retrieve all hubs from the cache
    pub fn get_hubs(&self) -> Vec<Hub> {
        self.read_inner().hubs_cached.clone()
    }

    /// Retrieve a hub from the cache based on the provided serial number
    ///
    /// Returns Some(Hub) if the hub is present in the cache, otherwise None
    pub fn get_hub_by_sn(&self, serial_number: &str) -> Option<Hub> {
        self.read_inner()
            .hubs_cached
            .iter()
            .find(|hub| hub.serial_number == serial_number)
            .cloned()
    }

    /// Retrieve a hub from the cache associated with the provided station
    ///
    /// If the hub is in the cache then Some(Hub) is returned, otherwise None if not present
    pub fn get_hub_from_station(&self, station: Station) -> Option<Hub> {
        self.get_hub_by_sn(&station.hub_sn)
    }

    /// Retrieve a station from the cache based on the provided serial number
    pub fn get_station_by_sn(&self, serial_number: &str) -> Option<Station> {
        self.station_value(serial_number, |station| Some(station.clone()))
    }

    /// Retrieve a vector of stations from the cache based on the associated hub's serial number
    pub fn get_stations_by_hub_sn(&self, serial_number: &str) -> Vec<Station> {
        self.read_inner()
            .stations_cached
            .iter()
            .filter(|station| station.hub_sn == serial_number)
            .cloned()
            .collect()
    }

    /// Read one value of a cached station, without a copy of the full station
    fn station_value<T>(
        &self,
        serial_number: &str,
        value: impl FnOnce(&Station) -> Option<T>,
    ) -> Option<T> {
        self.read_inner()
            .stations_cached
            .iter()
            .find(|station| station.serial_number == serial_number)
            .and_then(value)
    }

    /// Retrieve the most recent battery voltage (V) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_battery_voltage(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.battery_voltage)
    }

    /// Retrieve the most recent wind speed lull (m/s) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_wind_lull(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.wind_lull)
    }

    /// Retrieve the most recent wind speed average (m/s) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_wind_avg(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.wind_avg)
    }

    /// Retrieve the most recent wind speed gust (m/s) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_wind_gust(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.wind_gust)
    }

    /// Retrieve the most recent wind direction (degrees) of a cached station based on the provided station's serial number
    ///
    /// This is the average direction from the latest observation. It does not come from the same sample as
    /// [`Tempest::get_wind_speed`]. To get both from the same sample, use [`Tempest::get_rapid_wind`].
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_wind_direction(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.wind_direction)
    }

    /// Retrieve the most recent wind speed (m/s) of a cached station based on the provided station's serial number
    ///
    /// This is one sample from the latest rapid wind event. For the direction of the same sample, use
    /// [`Tempest::get_rapid_wind`].
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_wind_speed(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| {
            Some(station.wind_event.as_ref()?.wind_speed_mps())
        })
    }

    /// Retrieve the most recent rapid wind event of a cached station based on the provided station's serial number
    ///
    /// The event has the wind speed, direction and time of one sample.
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_rapid_wind(&self, serial_number: &str) -> Option<RapidWindEvent> {
        self.station_value(serial_number, |station| station.wind_event.clone())
    }

    /// Retrieve the most recent station pressure (MB, millibars) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_station_pressure(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.station_pressure)
    }

    /// Retrieve the most recent air temperature (C, celsius) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_air_temperature(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.air_temperature)
    }

    /// Retrieve the most recent illuminance (lux) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_illuminance(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.illuminance)
    }

    /// Retrieve the most recent UV Index of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_uv(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.uv)
    }

    /// Retrieve the most recent solar radiation (W/m^2) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_solar_radiation(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.solar_radiation)
    }

    /// Retrieve the most recent measurement of rain (mm) in the previous minute of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_rain_amount_prev_min(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.rain_amount_prev_minute)
    }

    /// Retrieve the timestamp (Unix time, seconds) of the previous rain start from a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_prev_rain_start(&self, serial_number: &str) -> Option<u64> {
        self.station_value(serial_number, |station| station.prev_rain_timestamp)
    }

    /// Retrieve the most recent precipitation type of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_precipitation_type(&self, serial_number: &str) -> Option<PrecipitationType> {
        self.station_value(serial_number, |station| station.precipitation_type.clone())
    }

    /// Retrieve the most recent measurement of lightning strike average distance (km) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_lightning_avg_distance(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| {
            station.lightning_strike_avg_distance
        })
    }

    /// Retrieve the most recent lightning strike count of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_lightning_strike_count(&self, serial_number: &str) -> Option<f32> {
        self.station_value(serial_number, |station| station.lightning_strike_count)
    }

    /// Retrieve the most recent lightning strike timestamp (Unix time, seconds) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_lightning_timestamp(&self, serial_number: &str) -> Option<u64> {
        self.station_value(serial_number, |station| {
            Some(station.lightning_event.as_ref()?.timestamp())
        })
    }

    /// Retrieve the most recent lightning strike distance (km, kilometers) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_lightning_distance(&self, serial_number: &str) -> Option<u64> {
        self.station_value(serial_number, |station| {
            Some(station.lightning_event.as_ref()?.strike_distance())
        })
    }

    /// Retrieve the most recent lightning strike energy (the API does not give a unit) of a cached station based on the provided station's serial number
    ///
    /// Returns the value as a Some(..) if present otherwise returns a None
    pub fn get_lightning_energy(&self, serial_number: &str) -> Option<u64> {
        self.station_value(serial_number, |station| {
            Some(station.lightning_event.as_ref()?.strike_energy())
        })
    }

    /// Listen to UDP packets sent from the WeatherFlow Tempest hub
    ///
    /// Returns a Tokio receiver containing a weather event as an `EventType`.
    /// The `Tempest` instance is disregarded in this use case.
    /// The listener stops when the receiver is dropped.
    ///
    /// Returns an error if the port is not available, for example because another listener uses it.
    pub async fn listen_udp() -> io::Result<Receiver<EventType>> {
        let (_, rx) = Tempest::listen_udp_internal(None, None, false, None).await?;
        Ok(rx)
    }

    /// Listen to UDP packets sent from the WeatherFlow Tempest hub and cache data about hubs and stations reporting events
    ///
    /// Returns a `Tempest` instance along with a Tokio receiver containing a weather event as an `EventType`
    ///
    /// The cache always updates, even if the receiver is not read. The receiver holds up to 256 unread events,
    /// and new events are dropped while it is full.
    ///
    /// The cache still updates if the receiver is dropped. The listener stops after the receiver and every
    /// clone of the `Tempest` instance are dropped. If a `Tempest` instance is dropped last, the listener stops
    /// when the next packet arrives.
    ///
    /// Returns an error if the port is not available, for example because another listener uses it.
    pub async fn listen_udp_with_cache() -> io::Result<(Tempest, Receiver<EventType>)> {
        Tempest::listen_udp_internal(None, None, true, None).await
    }

    /// Listen to UDP packets sent from the WeatherFlow Tempest hub and only share events that match the provided serial number.
    ///
    /// Returns a Tokio receiver accepting weather events as an `EventType`.
    /// The `Tempest` instance is disregarded in this use case.
    /// The listener stops when the receiver is dropped.
    ///
    /// Returns an error if the port is not available, for example because another listener uses it.
    pub async fn listen_udp_subscribe(
        station_filter: Vec<&str>,
    ) -> io::Result<Receiver<EventType>> {
        let station_filter = station_filter
            .iter()
            .map(|&station| station.to_string())
            .collect();

        let (_, rx) = Tempest::listen_udp_internal(None, None, false, Some(station_filter)).await?;
        Ok(rx)
    }

    /// Internal function used for parsing UDP packets containing JSON weather data.
    ///
    /// When a weather event is received, a few things can happen depending on the parameters passed into this function.
    ///
    /// If `caching` is set to true then the weather event will be saved to cache.
    ///
    /// If `station_filter` is Some(..) and contains station serial numbers then it will only send the weather event
    /// back over the mpsc channel if the weather event's serial number matches the provided serial number.
    /// This acts like a form of filtering.
    ///
    /// This function returns both an instance of `Tempest` for further weather data retrieval (air temperature, wind, etc)
    /// and `rx` is an mpsc receiver for accepting weather event data as it arrives.
    async fn listen_udp_internal(
        address: Option<Ipv4Addr>,
        port: Option<u16>,
        caching: bool,
        station_filter: Option<Vec<String>>,
    ) -> io::Result<(Tempest, Receiver<EventType>)> {
        let tempest = Tempest::bind(address, port).await?;
        let rx = tempest.start(caching, station_filter);

        Ok((tempest, rx))
    }

    /// Start the task that receives packets from the socket
    fn start(&self, caching: bool, station_filter: Option<Vec<String>>) -> Receiver<EventType> {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);

        let tempest = self.clone();

        tokio::spawn(async move {
            let mut receive_errors = 0;
            // each packet overwrites the buffer, and only the first `len` bytes are read
            let mut recv_buffer: Vec<u8> = vec![0; DEFAULT_BUFFER_SIZE];

            loop {
                // receive udp packet into buffer
                let received = if tx.is_closed() {
                    // without a receiver, only a cache that can still be read needs updates
                    if !caching || Arc::strong_count(&tempest.inner) == 1 {
                        debug!("Stopping the listener as nothing uses its data");
                        break;
                    }
                    tempest.recv.recv_from(&mut recv_buffer).await
                } else {
                    match recv_unless_closed(&tempest.recv, &mut recv_buffer, &tx).await {
                        Some(received) => received,
                        None => continue,
                    }
                };

                let len = match received {
                    Ok((len, _addr)) => {
                        receive_errors = 0;
                        len
                    }
                    Err(e) => {
                        error!("Failed to receive UDP packet: {e}");
                        receive_errors += 1;
                        if receive_errors >= MAX_RECEIVE_ERRORS {
                            error!("Stopping the listener after {receive_errors} errors in a row");
                            break;
                        }
                        continue;
                    }
                };

                let event = match EventType::parse(&recv_buffer[..len]) {
                    Ok(event) => event,
                    Err(reason) => {
                        warn!("Ignoring a packet: {reason}");
                        continue;
                    }
                };

                if caching {
                    // one lock for the full update, so that readers never see a part of it
                    tempest.write_inner().update(event.clone());
                }

                if is_wanted(&station_filter, event.serial_number()) {
                    send_event(&tx, event, caching).await;
                }
            }
        });

        rx
    }
}

/// Check if an event passes the serial number filter. Without a filter, every event passes.
fn is_wanted(filter: &Option<Vec<String>>, serial_number: &str) -> bool {
    filter
        .as_ref()
        .is_none_or(|wanted| wanted.iter().any(|sn| sn == serial_number))
}

/// Send an event to the receiver
///
/// With caching on, an event is dropped if the channel is full, so that an unread receiver cannot stop
/// cache updates. Without caching, this waits until the receiver makes space.
///
/// Errors from a dropped receiver are ignored, because the listener checks for that before each packet.
async fn send_event(tx: &Sender<EventType>, event: EventType, caching: bool) {
    if !caching {
        let _ = tx.send(event).await;
    } else if let Err(TrySendError::Full(_)) = tx.try_send(event) {
        debug!("Dropping an event because the receiver is full");
    }
}

/// Receive a packet, or return `None` as soon as the event receiver is dropped
async fn recv_unless_closed(
    socket: &UdpSocket,
    buffer: &mut [u8],
    tx: &Sender<EventType>,
) -> Option<io::Result<(usize, SocketAddr)>> {
    let mut closed = pin!(tx.closed());
    let mut received = pin!(socket.recv_from(buffer));

    poll_fn(|cx| {
        if closed.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }

        received.as_mut().poll(cx).map(Some)
    })
    .await
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::common::mock::MockSender;
    use crate::common::payloads::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tokio::time::timeout;

    async fn test_setup(caching: bool) -> (MockSender, Tempest, Receiver<EventType>, u16) {
        let mock = MockSender::bind();

        let (tempest, receiver) =
            Tempest::listen_udp_internal(Some(Ipv4Addr::new(127, 0, 0, 1)), Some(0), caching, None)
                .await
                .expect("Unable to bind to a free port");

        let port: u16 = tempest
            .recv
            .local_addr()
            .expect("Unable to retrieve local address of listener")
            .port();

        (mock, tempest, receiver, port)
    }

    #[tokio::test]
    async fn station_count() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();

        // check cached station count while empty
        assert_eq!(0, tempest.station_count());

        // check cached station count after receiving a station observation event
        mock.send(payload.clone(), port);
        receiver.recv().await;
        assert_eq!(1, tempest.station_count());

        // check cached station count after receiving a station observation event
        mock.send(payload.clone(), port);
        receiver.recv().await;
        assert_eq!(1, tempest.station_count());
    }

    #[tokio::test]
    async fn hub_count() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_hub_payload();

        // check cached hub count while empty
        assert_eq!(0, tempest.hub_count());

        // check cached hub count after receiving a hub status event
        mock.send(payload.clone(), port);
        receiver.recv().await;
        assert_eq!(1, tempest.hub_count());

        // check cached hub count after receiving a hub status event for the same hub
        mock.send(payload.clone(), port);
        receiver.recv().await;
        assert_eq!(1, tempest.hub_count());
    }

    #[tokio::test]
    async fn get_hub_by_sn() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_hub_payload();

        mock.send(payload.clone(), port);
        receiver.recv().await;

        // try to retrieve hub with correct SN
        let hub = tempest.get_hub_by_sn("HB-00013030");

        assert!(hub.is_some());

        // try to retrieve hub with incorrect SN
        let hub = tempest.get_hub_by_sn("HB-00000000");

        assert!(hub.is_none())
    }

    #[tokio::test]
    async fn get_hub_from_station() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_hub_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let station = tempest
            .get_station_by_sn("ST-00000512")
            .expect("Unable to retrieve station");

        let hub = tempest.get_hub_from_station(station);

        assert!(hub.is_some());
    }

    #[tokio::test]
    async fn get_station_by_sn() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        // try to retrieve station with correct SN
        let station = tempest.get_station_by_sn("ST-00000512");

        assert!(station.is_some());

        // try to retrieve hub with incorrect SN
        let station = tempest.get_station_by_sn("ST-00000513");

        assert!(station.is_none())
    }

    #[tokio::test]
    async fn get_stations_by_hub_sn() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        // cache hub
        let payload = get_hub_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        // cache station 1
        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        // cache station 2
        let payload = get_secondary_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let stations = tempest.get_stations_by_hub_sn("HB-00013030");

        assert_eq!(stations.len(), 2);
    }

    #[tokio::test]
    async fn cache_rain_event_only() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_rain_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_prev_rain_start("ST-00000512"), Some(1493322445));
    }

    #[tokio::test]
    async fn cache_rain_event_after_observation() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        mock.send(get_station_observation_payload(), port);
        receiver.recv().await;
        assert_eq!(tempest.get_prev_rain_start("ST-00000512"), None);

        mock.send(get_rain_payload(), port);
        receiver.recv().await;
        assert_eq!(tempest.get_prev_rain_start("ST-00000512"), Some(1493322445));
    }

    #[tokio::test]
    async fn cache_air_event_only() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_air_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_air_temperature("ST-00000512"), Some(10.0));
    }

    #[tokio::test]
    async fn cache_sky_event_only() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_sky_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_illuminance("ST-00000512"), Some(9000.0));
    }

    #[tokio::test]
    async fn cache_wind_event_only() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_rapidwind_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_wind_speed("ST-00000512"), Some(2.3));
    }

    #[tokio::test]
    async fn cache_lightning_event_only() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_lightning_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_lightning_energy("ST-00000512"), Some(3848));
    }

    #[tokio::test]
    async fn get_battery_voltage() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_battery_voltage("ST-00000512"), Some(2.410));
    }

    #[tokio::test]
    async fn get_wind_lull() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_wind_lull("ST-00000512"), Some(0.18));
    }

    #[tokio::test]
    async fn get_wind_avg() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_wind_avg("ST-00000512"), Some(0.22));
    }

    #[tokio::test]
    async fn get_wind_gust() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_wind_gust("ST-00000512"), Some(0.27));
    }

    #[tokio::test]
    async fn get_wind_direction() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_wind_direction("ST-00000512"), Some(144.0));
    }

    #[tokio::test]
    async fn get_wind_speed() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let payload = get_rapidwind_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_wind_speed("ST-00000512"), Some(2.3));
    }

    #[tokio::test]
    async fn get_rapid_wind() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        // an observation has wind values, but it is not a rapid wind event
        mock.send(get_station_observation_payload(), port);
        receiver.recv().await;
        assert_eq!(tempest.get_rapid_wind("ST-00000512"), None);

        mock.send(get_rapidwind_payload(), port);
        receiver.recv().await;

        let wind = tempest
            .get_rapid_wind("ST-00000512")
            .expect("No rapid wind event");
        assert_eq!(
            (
                wind.timestamp(),
                wind.wind_speed_mps(),
                wind.wind_direction()
            ),
            (1493322445, 2.3, 128)
        );
    }

    #[tokio::test]
    async fn get_station_pressure() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_station_pressure("ST-00000512"), Some(1017.57));
    }

    #[tokio::test]
    async fn get_air_temperature() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_air_temperature("ST-00000512"), Some(22.37));
    }

    #[tokio::test]
    async fn get_illuminance() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_illuminance("ST-00000512"), Some(328.0));
    }

    #[tokio::test]
    async fn get_uv() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_uv("ST-00000512"), Some(0.03));
    }

    #[tokio::test]
    async fn get_solar_radiation() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_solar_radiation("ST-00000512"), Some(3.0));
    }

    #[tokio::test]
    async fn get_rain_amount_prev_min() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_rain_amount_prev_min("ST-00000512"), Some(0.0));
    }

    #[tokio::test]
    async fn get_precip_type() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(
            tempest.get_precipitation_type("ST-00000512"),
            Some(PrecipitationType::None)
        );
    }

    #[tokio::test]
    async fn get_lightning_avg_distance() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(
            tempest.get_lightning_avg_distance("ST-00000512"),
            Some(15.0)
        );
    }

    #[tokio::test]
    async fn get_lightning_strike_count() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_lightning_strike_count("ST-00000512"), Some(2.0));
    }

    #[tokio::test]
    async fn get_lightning_timestamp() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let payload = get_lightning_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(
            tempest.get_lightning_timestamp("ST-00000512"),
            Some(1493322445)
        );
    }

    #[tokio::test]
    async fn get_lightning_distance() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let payload = get_lightning_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_lightning_distance("ST-00000512"), Some(27));
    }

    #[tokio::test]
    async fn get_lightning_energy() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = get_station_observation_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        let payload = get_lightning_payload();
        mock.send(payload.clone(), port);
        receiver.recv().await;

        assert_eq!(tempest.get_lightning_energy("ST-00000512"), Some(3848));
    }

    /// Every event type with fewer values than the UDP reference defines
    fn short_payloads() -> Vec<Vec<u8>> {
        [
            json!({"serial_number":"ST-1","type":"obs_st","hub_sn":"HB-1","obs":[],"firmware_revision":1}),
            json!({"serial_number":"ST-1","type":"obs_st","hub_sn":"HB-1","obs":[[]],"firmware_revision":1}),
            json!({"serial_number":"ST-1","type":"obs_st","hub_sn":"HB-1","obs":[[1]],"firmware_revision":1}),
            json!({"serial_number":"AR-1","type":"obs_air","hub_sn":"HB-1","obs":[[1]],"firmware_revision":1}),
            json!({"serial_number":"SK-1","type":"obs_sky","hub_sn":"HB-1","obs":[[]],"firmware_revision":1}),
            json!({"serial_number":"ST-1","type":"evt_precip","hub_sn":"HB-1","evt":[]}),
            json!({"serial_number":"ST-1","type":"evt_strike","hub_sn":"HB-1","evt":[1, 2]}),
            json!({"serial_number":"ST-1","type":"rapid_wind","hub_sn":"HB-1","ob":[1.0, 2.0]}),
            json!({"serial_number":"HB-1","type":"hub_status","firmware_revision":"1","uptime":1,"rssi":-1,"timestamp":1,"reset_flags":"POR","seq":1,"radio_stats":[],"mqtt_stats":[]}),
        ]
        .iter()
        .map(|payload| serde_json::to_vec(payload).expect("Failed to convert JSON to vector"))
        .collect()
    }

    /// Short packets must not stop the listener or panic in the code that reads the events
    async fn survives_short_packets(caching: bool) {
        let (mock, _tempest, mut receiver, port) = test_setup(caching).await;

        // send each packet twice to cover both adding to and updating the cache
        for payload in short_payloads() {
            mock.send(payload.clone(), port);
            mock.send(payload, port);
        }
        mock.send(get_station_observation_payload(), port);

        loop {
            let event = timeout(Duration::from_secs(5), receiver.recv())
                .await
                .expect("Timed out waiting for the valid observation")
                .expect("Listener stopped after a short packet");

            match event {
                EventType::Observation(event) => {
                    let _ = event.to_string();
                    if event.serial_number() == "ST-00000512" {
                        return;
                    }
                }
                EventType::Air(event) => drop(event.to_string()),
                EventType::Sky(event) => drop(event.to_string()),
                EventType::HubStatus(event) => drop(event.to_string()),
                event => panic!("Short event was not rejected: {event:?}"),
            }
        }
    }

    #[tokio::test]
    async fn short_packets_with_cache() {
        survives_short_packets(true).await;
    }

    #[tokio::test]
    async fn short_packets_without_cache() {
        survives_short_packets(false).await;
    }

    /// Wait until the port is free, which shows that the listener stopped and closed its socket
    async fn port_is_released(port: u16) -> bool {
        for _ in 0..100 {
            if std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        false
    }

    #[tokio::test]
    async fn listener_stops_when_receiver_is_dropped() {
        let (_mock, tempest, receiver, port) = test_setup(false).await;

        drop(tempest);
        drop(receiver);

        assert!(port_is_released(port).await);
    }

    #[tokio::test]
    async fn cache_updates_without_receiver_until_tempest_is_dropped() {
        let (mock, tempest, receiver, port) = test_setup(true).await;
        drop(receiver);

        // the cache still works without a receiver
        mock.send(get_station_observation_payload(), port);
        timeout(Duration::from_secs(5), async {
            while tempest.station_count() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Cache was not updated after the receiver was dropped");

        // the listener stops at the next packet once nothing can read the cache
        drop(tempest);
        mock.send(get_station_observation_payload(), port);
        assert!(port_is_released(port).await);
    }

    #[tokio::test]
    async fn cache_updates_when_receiver_is_not_read() {
        let (mock, tempest, _receiver, port) = test_setup(true).await;

        // fill the channel
        for _ in 0..CHANNEL_CAPACITY + 1 {
            mock.send(get_rapidwind_payload(), port);
            tokio::task::yield_now().await;
        }

        mock.send(get_secondary_station_observation_payload(), port);

        timeout(Duration::from_secs(5), async {
            while tempest.get_station_by_sn("ST-00000513").is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Cache stopped updating when the channel was full");
    }

    #[test]
    fn filter_matches_serial_numbers() {
        let filter = Some(vec!["ST-1".to_string(), "ST-2".to_string()]);

        assert!(is_wanted(&None, "ST-3"));
        assert!(is_wanted(&filter, "ST-2"));
        assert!(!is_wanted(&filter, "ST-3"));
    }

    #[tokio::test]
    async fn port_in_use_returns_error() {
        let (_mock, _tempest, _receiver, port) = test_setup(false).await;

        let result =
            Tempest::listen_udp_internal(Some(Ipv4Addr::LOCALHOST), Some(port), false, None).await;

        assert_eq!(
            result.err().map(|e| e.kind()),
            Some(io::ErrorKind::AddrInUse)
        );
    }

    #[tokio::test]
    async fn null_values_do_not_discard_observations() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        for payload in [
            json!({"serial_number":"ST-1","type":"obs_st","hub_sn":"HB-1","firmware_revision":129,"obs":[
                [1588948614,0.18,0.22,0.27,144,6,1017.57,null,50.26,328,0.03,3,0.0,null,15,2,2.410,1]
            ]}),
            json!({"serial_number":"AR-1","type":"obs_air","hub_sn":"HB-1","firmware_revision":17,"obs":[
                [1493164835,835.0,null,50.26,0,0,3.46,1]
            ]}),
        ] {
            let payload = serde_json::to_vec(&payload).expect("Failed to convert JSON to vector");
            // the second packet updates the station that the first packet added
            for _ in 0..2 {
                mock.send(payload.clone(), port);
                timeout(Duration::from_secs(1), receiver.recv())
                    .await
                    .expect("Observation with a null value was discarded");
            }
        }

        for serial_number in ["ST-1", "AR-1"] {
            assert_eq!(tempest.get_air_temperature(serial_number), None);
            assert_eq!(
                tempest
                    .get_station_by_sn(serial_number)
                    .and_then(|station| station.relative_humidity),
                Some(50.26)
            );
        }
        assert_eq!(tempest.get_precipitation_type("ST-1"), None);
    }

    #[tokio::test]
    async fn large_hub_stats_do_not_discard_hub_status() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;

        let payload = json!({
            "serial_number": "HB-1", "type": "hub_status", "firmware_revision": "35",
            "uptime": 1670133, "rssi": -62, "timestamp": 1495724691, "reset_flags": "POR", "seq": 48,
            "fs": [1, 0, 15675411, 524288],
            "radio_stats": [2, 70000, 0, 3, 2839],
            "mqtt_stats": [300, 0]
        });
        mock.send(
            serde_json::to_vec(&payload).expect("Failed to convert JSON to vector"),
            port,
        );
        timeout(Duration::from_secs(1), receiver.recv())
            .await
            .expect("Hub status with large values was discarded");

        let hub = tempest.get_hub_by_sn("HB-1").expect("Hub was not cached");
        assert_eq!(hub.radio_stats.reboot_count, 70000);
        assert_eq!(hub.mqtt_stats, vec![300, 0]);
    }

    /// Run `check` in another thread while the listener caches `payloads` many times
    async fn check_during_updates(
        payloads: [serde_json::Value; 2],
        check: impl Fn(&Tempest) -> bool + Send + 'static,
    ) -> bool {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;
        let payloads =
            payloads.map(|p| serde_json::to_vec(&p).expect("Failed to convert JSON to vector"));

        mock.send(payloads[0].clone(), port);
        receiver.recv().await;

        let done = Arc::new(AtomicBool::new(false));
        let reader = std::thread::spawn({
            let done = done.clone();
            move || {
                while !done.load(Ordering::Relaxed) {
                    if !check(&tempest) {
                        return false;
                    }
                }
                true
            }
        });

        for i in 0..2000 {
            mock.send(payloads[i % 2].clone(), port);
            timeout(Duration::from_secs(5), receiver.recv())
                .await
                .expect("Timed out waiting for the event");
        }
        done.store(true, Ordering::Relaxed);

        reader.join().expect("The reader panicked")
    }

    #[tokio::test]
    async fn readers_never_see_a_partly_updated_station() {
        // pressure, temperature and humidity have the same value in each packet
        let payload = |v: u32| {
            json!({"serial_number":"AR-1","type":"obs_air","hub_sn":"HB-1","firmware_revision":17,
                "obs":[[1493164835, v, v, v, 0, 0, 3.46, 1]]})
        };

        let consistent = check_during_updates([payload(1), payload(2)], |tempest| {
            let station = tempest
                .get_station_by_sn("AR-1")
                .expect("Station disappeared");
            station.station_pressure == station.air_temperature
                && station.air_temperature == station.relative_humidity
        })
        .await;

        assert!(consistent, "A reader saw old and new values together");
    }

    #[tokio::test]
    async fn hubs_stay_in_the_cache_during_updates() {
        let payload = |uptime: u32| {
            json!({"serial_number":"HB-1","type":"hub_status","firmware_revision":"35",
                "uptime":uptime,"rssi":-62,"timestamp":1,"reset_flags":"POR","seq":1,
                "radio_stats":[2, 1, 0, 3, 2839],"mqtt_stats":[1, 0]})
        };

        let present =
            check_during_updates([payload(1), payload(2)], |tempest| tempest.hub_count() == 1)
                .await;

        assert!(present, "A hub disappeared during an update");
    }

    #[tokio::test]
    async fn cache_updates_match_new_stations() {
        for payload in [
            get_station_observation_payload(),
            get_air_payload(),
            get_sky_payload(),
            get_rapidwind_payload(),
            get_rain_payload(),
            get_lightning_payload(),
            get_device_payload(),
        ] {
            let (mock, tempest, mut receiver, port) = test_setup(true).await;
            let mut stations = Vec::new();

            for _ in 0..2 {
                mock.send(payload.clone(), port);
                receiver.recv().await.expect("Listener stopped");
                assert_eq!(tempest.station_count(), 1);
                stations.push(format!(
                    "{:?}",
                    tempest.read_inner().stations_cached.first()
                ));
            }

            assert_eq!(stations[0], stations[1]);
        }
    }

    #[test]
    fn a_full_cache_ignores_new_serial_numbers() {
        let station = |sn: usize, timestamp: u64| json!({"serial_number":format!("ST-{sn}"),"type":"evt_precip","hub_sn":"HB-1","evt":[timestamp]});
        let hub = |sn: usize, uptime: u64| {
            json!({"serial_number":format!("HB-{sn}"),"type":"hub_status","firmware_revision":"35",
                "uptime":uptime,"rssi":-62,"timestamp":1,"reset_flags":"POR","seq":1,
                "radio_stats":[2, 1, 0, 3, 2839],"mqtt_stats":[1, 0]})
        };
        let mut inner = Inner::new();
        let mut update = |payload: serde_json::Value| {
            inner.update(EventType::parse(payload.to_string().as_bytes()).expect("Invalid packet"));
        };

        // fill the cache, and then send one more station and hub
        for sn in 0..=MAX_CACHED {
            update(station(sn, 1));
            update(hub(sn, 1));
        }
        // the first and the last known device still get updates
        for sn in [0, MAX_CACHED - 1] {
            update(station(sn, 2));
            update(hub(sn, 2));
        }

        let (stations, hubs) = (&inner.stations_cached, &inner.hubs_cached);
        assert_eq!((stations.len(), hubs.len()), (MAX_CACHED, MAX_CACHED));
        for index in [0, MAX_CACHED - 1] {
            assert_eq!(stations[index].serial_number, format!("ST-{index}"));
            assert_eq!(stations[index].prev_rain_timestamp, Some(2));
            assert_eq!(hubs[index].serial_number, format!("HB-{index}"));
            assert_eq!(hubs[index].uptime, 2);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_broken_socket_stops_the_listener() {
        use std::net::{TcpListener, TcpStream};
        use std::os::fd::OwnedFd;

        // a TCP listener with a waiting connection is ready to read, but each read returns an error
        let broken = TcpListener::bind("127.0.0.1:0").expect("Unable to bind");
        let address = broken.local_addr().expect("Unable to get the address");
        let _connection = TcpStream::connect(address).expect("Unable to connect");
        broken
            .set_nonblocking(true)
            .expect("Unable to set nonblocking");
        let socket = UdpSocket::from_std(OwnedFd::from(broken).into()).expect("Invalid socket");

        let tempest = Tempest {
            recv: Arc::new(socket),
            inner: Arc::new(RwLock::new(Inner::new())),
        };
        let mut receiver = tempest.start(true, None);

        let event = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("The listener did not stop");
        assert!(event.is_none());
    }

    #[tokio::test]
    async fn get_all_stations_and_hubs() {
        let (mock, tempest, mut receiver, port) = test_setup(true).await;
        assert!(tempest.get_stations().is_empty());
        assert!(tempest.get_hubs().is_empty());

        for payload in [
            get_station_observation_payload(),
            get_secondary_station_observation_payload(),
            get_hub_payload(),
        ] {
            mock.send(payload, port);
            timeout(Duration::from_secs(5), receiver.recv())
                .await
                .expect("Timed out waiting for the event");
        }

        let stations: Vec<_> = tempest
            .get_stations()
            .into_iter()
            .map(|station| station.serial_number)
            .collect();
        assert_eq!(stations, ["ST-00000512", "ST-00000513"]);

        let hubs: Vec<_> = tempest
            .get_hubs()
            .into_iter()
            .map(|hub| hub.serial_number)
            .collect();
        assert_eq!(hubs, ["HB-00013030"]);
    }
}
