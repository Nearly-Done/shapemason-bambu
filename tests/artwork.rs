//! Printer pictures: every model `machines` lists has Bambu Studio's cover, answered inline as a PNG.

use std::collections::BTreeSet;

use shapestudio_bambu::plugin::Bambu;
use shapestudio_protocol::serve::Plugin;
use shapestudio_protocol::*;

#[test]
fn every_model_has_a_picture_and_the_bambu_mark_and_an_unknown_one_is_refused() {
    let mut p = Bambu::default();
    assert!(p.manifest().artwork);
    let models: BTreeSet<String> = p.machines().unwrap().machines.into_iter().map(|m| m.model).collect();
    assert!(models.contains("P2S"));
    for model in models {
        let answer = p.artwork(ArtworkParams { machine_model: model.clone() }).unwrap();
        let logo = answer.logo.unwrap_or_else(|| panic!("no logo for {model}"));
        assert_eq!((logo.media_type.as_str(), logo.monochrome), ("image/svg+xml", true));
        assert!(logo.image.read().unwrap().starts_with(b"<svg"));
        let picture = answer.picture;
        let picture = picture.unwrap_or_else(|| panic!("no picture for {model}"));
        assert_eq!(picture.media_type, "image/png");
        let FileRef::Inline { base64 } = picture.image else { panic!("{model}'s picture isn't inline") };
        // PNG's signature, base64-encoded.
        assert!(base64.starts_with("iVBORw0KGgo"), "{model}'s picture isn't a PNG");
        assert!(!picture.monochrome);
    }
    let (code, _) = p.artwork(ArtworkParams { machine_model: "Q9".into() }).unwrap_err();
    assert_eq!(code, ErrorCode::InvalidParams);
}

#[test]
fn the_web_build_offers_no_pictures() {
    let mut p = Bambu::web();
    assert!(!p.manifest().artwork);
    assert!(p.artwork(ArtworkParams { machine_model: "P2S".into() }).is_err());
}
