//! Printer pictures: Bambu Studio's cover image for each printer model, as it shows them when
//! choosing a printer (`resources/profiles/BBL/<model>_cover.png`; NOTICE.md). Native builds
//! only: the web build leaves `artwork` out of its manifest rather than carry the pictures.

use include_dir::{Dir, include_dir};

static COVERS: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/data/covers");

/// The PNG cover for a printer model as `machines` names it (`P2S`, `X1 Carbon`), if there is one.
pub fn cover(model: &str) -> Option<&'static [u8]> {
    COVERS.get_file(format!("Bambu Lab {model}_cover.png")).map(|f| f.contents())
}
