mod common;

use common::mock::MockSender;
use common::payloads::*;
use rtempest::{data::EventType, udp::Tempest};
use std::net::Ipv4Addr;
use std::time::Duration;
use tokio::time::timeout;

const PORT: u16 = 50222;

#[tokio::test]
async fn udp() {
    let mock = MockSender::bind();
    let mut receiver = Tempest::listen_udp()
        .await
        .expect("Unable to listen on the default port");

    mock.send(get_rain_payload(), PORT);
    mock.send(get_lightning_payload(), PORT);
    mock.send(get_rapidwind_payload(), PORT);
    mock.send(get_air_payload(), PORT);
    mock.send(get_sky_payload(), PORT);
    mock.send(get_station_observation_payload(), PORT);
    mock.send(get_device_payload(), PORT);
    mock.send(get_hub_payload(), PORT);

    let mut success = vec![false; 8];

    while let Some(event) = receiver.recv().await {
        match &event {
            EventType::Rain(event_data) => {
                println!("{event_data}");

                if event_data.timestamp() == 1493322445 {
                    success[0] = true;
                    println!("rain");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::Lightning(event_data) => {
                println!("{event_data}");

                if event_data.strike_energy() == 3848 {
                    success[1] = true;
                    println!("lightning");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::RapidWind(event_data) => {
                println!("{event_data}");

                if event_data.wind_direction() == 128 {
                    println!("wind");
                    success[2] = true;
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::Air(event_data) => {
                println!("{event_data}");

                if event_data.hub_sn() == "HB-00000001" {
                    success[3] = true;
                    println!("air");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::Sky(event_data) => {
                println!("{event_data}");

                if event_data.hub_sn() == "HB-00000001" {
                    success[4] = true;
                    println!("sky");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::Observation(event_data) => {
                println!("{event_data}");

                if event_data.hub_sn() == "HB-00013030" {
                    success[5] = true;
                    println!("observation");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::DeviceStatus(event_data) => {
                println!("{event_data}");

                if event_data.rssi() == -17 {
                    success[6] = true;
                    println!("device");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            EventType::HubStatus(event_data) => {
                println!("{event_data}");

                if event_data.uptime() == 1670133 {
                    success[7] = true;
                    println!("hub");
                }

                if finished(&success) {
                    println!("success");
                    return;
                }
            }
            event => panic!("Unexpected event: {event:?}"),
        }
    }
}

fn finished(success: &[bool]) -> bool {
    !success.contains(&false)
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
