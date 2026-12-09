//! `shapesetter-bambu-packs <dir>`: write the web build's preset packs, one per printer family,
//! and their `index.json` into `<dir>` (spec/web.md). `make web` runs it into `target/web/presets`.

use std::io::Write;
use std::path::PathBuf;

use shapesetter_bambu::packs::{self, Index, IndexEntry, LICENCE, PACK_FORMAT, SOURCE};
use shapesetter_bambu::profiles::{BUNDLED_VERSION, Library};

fn gzip_len(bytes: &[u8]) -> std::io::Result<u64> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(bytes)?;
    Ok(gz.finish()?.len() as u64)
}

fn main() -> std::io::Result<()> {
    let Some(dir) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: shapesetter-bambu-packs <dir>");
        std::process::exit(2);
    };
    let mut entries = vec![];
    for pack in packs::build(Library::bundled()) {
        let file = packs::file_name(&pack.family);
        let bytes = pack.to_json();
        let path = dir.join(&file);
        std::fs::create_dir_all(path.parent().expect("a pack path has a folder"))?;
        std::fs::write(&path, &bytes)?;
        entries.push(IndexEntry {
            family: pack.family,
            file,
            machines: pack.machines,
            bytes: bytes.len() as u64,
            gzip_bytes: gzip_len(&bytes)?,
        });
    }
    let index = Index {
        format: PACK_FORMAT,
        bambu_studio: BUNDLED_VERSION.into(),
        licence: LICENCE.into(),
        source: SOURCE.into(),
        packs: entries,
    };
    std::fs::write(dir.join("index.json"), serde_json::to_vec_pretty(&index)?)?;
    for p in &index.packs {
        println!("{:>9} {:>8}  {}", p.bytes, p.gzip_bytes, p.file);
    }
    Ok(())
}
