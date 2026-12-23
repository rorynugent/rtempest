use rtempest::{data::EventType, udp::Tempest};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    // print the warnings of the crate, for example when it ignores a packet
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // replace this with the serial number of your station
    let mut receiver = Tempest::listen_udp_subscribe(vec!["ST-00000512"]).await?;

    while let Some(event) = receiver.recv().await {
        match &event {
            EventType::Rain(event_data) => {
                println!("{event_data}");
            }
            EventType::Lightning(event_data) => {
                println!("{event_data}");
            }
            EventType::RapidWind(event_data) => {
                println!("{event_data}");
            }
            EventType::Air(event_data) => {
                println!("{event_data}");
            }
            EventType::Sky(event_data) => {
                println!("{event_data}");
            }
            EventType::Observation(event_data) => {
                println!("{event_data}");
            }
            EventType::DeviceStatus(event_data) => {
                println!("{event_data}");
            }
            EventType::HubStatus(event_data) => {
                println!("{event_data}");
            }
            // a later version can add event types
            _ => {}
        }
    }

    eprintln!("Channel closed");

    Ok(())
}
