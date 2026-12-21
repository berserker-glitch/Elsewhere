#[cfg(unix)]
mod cli;
#[cfg(unix)]
#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    cli::run().await
}
#[cfg(not(unix))]
fn main() {
    eprintln!("Elsewhere Server requires Linux or macOS.");
    std::process::exit(1);
}
