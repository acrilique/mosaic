//! Needs real photos, which are not in the repository. Set `MOSAIC_SAMPLES`
//! to a directory holding `test/test/` (a folder edited in Picasa, with its
//! `.picasa.ini`) and `test_export/test/` (Picasa's export of the same
//! photos). The tests are left out of a plain `cargo test`, which would
//! otherwise pass them without checking anything: ask for them with
//! `--ignored`.

use std::path::PathBuf;

use mosaic_library::{Edits, render};
use picasa_format::FolderMeta;

fn samples() -> PathBuf {
    std::env::var_os("MOSAIC_SAMPLES")
        .map(PathBuf::from)
        .expect("MOSAIC_SAMPLES is not set")
}

#[test]
#[ignore = "needs MOSAIC_SAMPLES"]
fn rendering_matches_picasa_exports() {
    let samples = samples();
    let edited = samples.join("test/test");
    let exported = samples.join("test_export/test");
    let meta = FolderMeta::load(&edited)
        .unwrap()
        .expect("ini in the sample folder");

    // a: rotated, b: cropped and rotated, c: cropped.
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        let edits = Edits::from_meta(&meta.image(name).unwrap());
        assert!(
            edits.unsupported.is_empty(),
            "{name}: {:?}",
            edits.unsupported
        );
        let ours = render::render(&edited.join(name), &edits)
            .unwrap()
            .to_rgb8();
        let theirs = render::load_oriented(&exported.join(name))
            .unwrap()
            .to_rgb8();
        assert_eq!(ours.dimensions(), theirs.dimensions(), "{name}");

        // The export was compressed again, so pixels differ slightly; a wrong
        // crop or turn would differ by far more than this.
        let total: u64 = ours
            .as_raw()
            .iter()
            .zip(theirs.as_raw())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let mean = total / ours.as_raw().len() as u64;
        assert!(mean < 6, "{name}: mean difference {mean} of 255");
    }
}

#[test]
#[ignore = "needs MOSAIC_SAMPLES"]
fn reads_the_caption_picasa_wrote() {
    let samples = samples();
    // The sample photo was captioned "eme" in Picasa before the test edits.
    let meta = mosaic_library::metadata::read(&samples.join("test/test/a.jpg")).unwrap();
    assert_eq!(meta.caption.as_deref(), Some("eme"));
    // Picasa's export records the date the scan was made.
    let meta = mosaic_library::metadata::read(&samples.join("test_export/test/d.jpg")).unwrap();
    eprintln!("export: {meta:?}");
    assert!(meta.taken.is_some());
}
