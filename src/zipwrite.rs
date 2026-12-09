//! A minimal zip writer for the web build: deflated entries, no encryption, no extras.
//!
//! The native build writes project files with the `zip` crate. On wasm32 that crate always pulls
//! in `getrandom` with its wasm-bindgen backend, which a plain module run by `web/worker.js` can't
//! load, so the web build writes the same entries with this instead (spec/web.md). It builds on
//! every target so the native tests check it against the `zip` crate's reader.

use std::io::Write;

use flate2::Crc;
use flate2::write::DeflateEncoder;

/// 1980-01-01 00:00, the zip epoch, in MS-DOS time and date form.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (1 << 5) | 1;
const VERSION: u16 = 20;
const DEFLATED: u16 = 8;

/// A zip holding `files` (name, contents) in order, each deflated.
pub fn deflated(files: &[(&str, &[u8])]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let mut crc = Crc::new();
        crc.update(data);
        let mut enc = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(data)?;
        let packed = enc.finish()?;
        let offset = u32::try_from(out.len()).map_err(std::io::Error::other)?;
        let sizes = [
            u32::try_from(packed.len()).map_err(std::io::Error::other)?,
            u32::try_from(data.len()).map_err(std::io::Error::other)?,
        ];
        let name_len = u16::try_from(name.len()).map_err(std::io::Error::other)?;

        // Local file header.
        put32(&mut out, 0x0403_4b50);
        for v in [VERSION, 0, DEFLATED, DOS_TIME, DOS_DATE] {
            put16(&mut out, v);
        }
        put32(&mut out, crc.sum());
        put32(&mut out, sizes[0]);
        put32(&mut out, sizes[1]);
        put16(&mut out, name_len);
        put16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);

        // Its central directory entry.
        put32(&mut central, 0x0201_4b50);
        for v in [VERSION, VERSION, 0, DEFLATED, DOS_TIME, DOS_DATE] {
            put16(&mut central, v);
        }
        put32(&mut central, crc.sum());
        put32(&mut central, sizes[0]);
        put32(&mut central, sizes[1]);
        for v in [name_len, 0, 0, 0, 0] {
            put16(&mut central, v);
        }
        put32(&mut central, 0);
        put32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(files.len()).map_err(std::io::Error::other)?;
    let central_at = u32::try_from(out.len()).map_err(std::io::Error::other)?;
    let central_len = u32::try_from(central.len()).map_err(std::io::Error::other)?;
    out.extend_from_slice(&central);
    // End of central directory.
    put32(&mut out, 0x0605_4b50);
    for v in [0, 0, count, count] {
        put16(&mut out, v);
    }
    put32(&mut out, central_len);
    put32(&mut out, central_at);
    put16(&mut out, 0);
    Ok(out)
}

fn put16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::io::Read;

    #[test]
    fn the_zip_crate_reads_it_back() {
        let big = "Bambu ".repeat(10_000);
        let files: [(&str, &[u8]); 3] =
            [("[Content_Types].xml", b"<Types/>"), ("Metadata/empty", b""), ("3D/3dmodel.model", big.as_bytes())];
        let bytes = super::deflated(&files).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(z.len(), 3);
        for (i, (name, data)) in files.iter().enumerate() {
            let mut f = z.by_index(i).unwrap();
            assert_eq!(f.name().unwrap(), *name);
            assert_eq!(f.compression(), zip::CompressionMethod::Deflated);
            let mut got = vec![];
            f.read_to_end(&mut got).unwrap();
            assert_eq!(got, *data);
        }
    }
}
