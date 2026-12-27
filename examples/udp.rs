use rtempest::udp::Tempest;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    // print the warnings of the crate, for example when it ignores a packet
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let mut receiver = Tempest::listen_udp().await?;

    while let Some(event) = receiver.recv().await {
        println!("{event}");
    }

    eprintln!("Channel closed");

    Ok(())
}
