//! `shapestudio-plugin-bambu`: answers the Shape Studio plugin protocol on standard input and
//! output. `--version` prints its version and licence.

fn main() -> std::io::Result<()> {
    if std::env::args().any(|a| a == "--version") {
        println!(
            "shapestudio-plugin-bambu {} (AGPL-3.0-only; presets from Bambu Studio {}); source: {}",
            env!("CARGO_PKG_VERSION"),
            shapestudio_bambu::profiles::BUNDLED_VERSION,
            shapestudio_bambu::SOURCE
        );
        return Ok(());
    }
    shapestudio_protocol::serve::serve_stdio(&mut shapestudio_bambu::plugin::Bambu::default())
}
