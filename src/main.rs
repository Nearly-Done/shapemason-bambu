//! `shapesetter-plugin-bambu`: answers the Shape Setter plugin protocol on standard input and
//! output. `--version` prints its version and licence.

fn main() -> std::io::Result<()> {
    if std::env::args().any(|a| a == "--version") {
        println!(
            "shapesetter-plugin-bambu {} (AGPL-3.0-only; presets from Bambu Studio {}); source: {}",
            env!("CARGO_PKG_VERSION"),
            shapesetter_bambu::profiles::BUNDLED_VERSION,
            env!("CARGO_PKG_REPOSITORY")
        );
        return Ok(());
    }
    shapesetter_protocol::serve::serve_stdio(&mut shapesetter_bambu::plugin::Bambu::default())
}
