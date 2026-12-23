mod common;

use common::mock::MockSender;
use common::payloads::*;
use rtempest::{data::EventType, udp::Tempest};
use std::net::Ipv4Addr;
use std::time::Duration;
use tokio::time::timeout;

#[tokio::test]
async fn receives_every_event_type() {
    let (tempest, mut receiver) = Tempest::builder()
        .address(Ipv4Addr::LOCALHOST)
        .port(0)
        .listen()
        .await
        .expect("Unable to listen on a free port");
    let port = tempest
        .local_addr()
        .expect("Unable to get the address")
        .port();
    let mock = MockSender::bind();

    // send one packet at a time, so that the order of the events is known
    for (payload, is_expected) in [
        (
            get_rain_payload(),
            (|event| matches!(event, EventType::Rain(e) if e.timestamp() == 1493322445))
                as fn(&EventType) -> bool,
        ),
        (
            get_lightning_payload(),
            |event| matches!(event, EventType::Lightning(e) if e.strike_energy() == 3848),
        ),
        (
            get_rapidwind_payload(),
            |event| matches!(event, EventType::RapidWind(e) if e.wind_direction() == 128),
        ),
        (
            get_air_payload(),
            |event| matches!(event, EventType::Air(e) if e.hub_sn() == "HB-00000001"),
        ),
        (
            get_sky_payload(),
            |event| matches!(event, EventType::Sky(e) if e.hub_sn() == "HB-00000001"),
        ),
        (
            get_station_observation_payload(),
            |event| matches!(event, EventType::Observation(e) if e.hub_sn() == "HB-00013030"),
        ),
        (
            get_device_payload(),
            |event| matches!(event, EventType::DeviceStatus(e) if e.rssi() == -17),
        ),
        (
            get_hub_payload(),
            |event| matches!(event, EventType::HubStatus(e) if e.uptime() == 1670133),
        ),
    ] {
        mock.send(payload, port);

        let event = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("Timed out waiting for the event")
            .expect("Listener stopped");
        assert!(is_expected(&event), "Unexpected event: {event:?}");
    }
}

#[tokio::test]
async fn builder_sets_address_port_filter_and_cache() {
    let (tempest, mut receiver) = Tempest::builder()
        .address(Ipv4Addr::LOCALHOST)
        .port(0)
        .stations(["ST-00000513"])
        .cache(true)
        .listen()
        .await
        .expect("Unable to listen on a free port");
    let address = tempest.local_addr().expect("Unable to get the address");
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);

    let mock = MockSender::bind();
    mock.send(get_station_observation_payload(), address.port());
    mock.send(get_secondary_station_observation_payload(), address.port());

    // the filter skips the first station
    let event = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("Timed out waiting for the event");
    let Some(EventType::Observation(event)) = event else {
        panic!("Expected an observation, got {event:?}");
    };
    assert_eq!(event.serial_number(), "ST-00000513");

    // the cache has both stations
    assert_eq!(tempest.station_count(), 2);
}

#[tokio::test]
async fn builder_without_cache_keeps_no_data() {
    let (tempest, mut receiver) = Tempest::builder()
        .address(Ipv4Addr::LOCALHOST)
        .port(0)
        .listen()
        .await
        .expect("Unable to listen on a free port");
    let port = tempest
        .local_addr()
        .expect("Unable to get the address")
        .port();

    MockSender::bind().send(get_station_observation_payload(), port);

    let event = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("Timed out waiting for the event");
    assert!(event.is_some());
    assert_eq!(tempest.station_count(), 0);
}
