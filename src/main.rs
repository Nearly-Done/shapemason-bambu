//! `shapemason-plugin-bambu`: answers the Shape Mason plugin protocol on standard input and
//! output. `--version` prints its version and licence.

fn main() -> std::io::Result<()> {
    if std::env::args().any(|a| a == "--version") {
        println!(
            "shapemason-plugin-bambu {} (AGPL-3.0-only; presets from Bambu Studio {}); source: {}",
            env!("CARGO_PKG_VERSION"),
            shapemason_bambu::profiles::BUNDLED_VERSION,
            shapemason_bambu::SOURCE
        );
        return Ok(());
    }
    shapemason_protocol::serve::serve_stdio(&mut shapemason_bambu::plugin::Bambu::default())
}
