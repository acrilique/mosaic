# Developing Mosaic

## Layout

- `crates/picasa-format`: reads and writes Picasa's per-folder `.picasa.ini`
  files (stars, edits, crops, faces, albums). No dependencies, no UI.

- `crates/library` (`mosaic-library`): finds photo folders and watches them,
  renders photos with camera orientation plus the edits Picasa recorded for
  them, reads the RAW files of cameras, lists videos and says what their
  files say of them, saves edits into the files the way Picasa did, writes
  captions and tags into them, moves, renames and deletes them along with
  what the ini says of them, exports copies of them, lays them out on pages
  to print, makes posters, collages, movies and web pages of them, looks for
  faces in them and tells which of them look alike, reads what their cameras
  recorded in them, counts the histogram of a picture, and keeps an on-disk
  thumbnail cache and an index of the library. No UI.

- `crates/app` (`mosaic`): the window, built with gpui (through `gpui-kit`)
  and laid out like Picasa's library.

## Building

    cargo build --release -p mosaic

### The file the first build fetches

The first build fetches one file that is too large to keep here (39 MB):
the network that tells faces apart, `face_recognition_sface_2021dec.onnx`
(see [Faces](faces.md)). The build script of `crates/library` gets it with the
system's `curl` from the OpenCV model zoo, checks its SHA-256, and puts it
in `crates/library/models/`, where git ignores it and every later build
finds it. A file with another checksum is never used.

Without a network connection, get the file by any other means from
<https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx>
(38,696,353 bytes, SHA-256
`0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79`) and
either put it in `crates/library/models/` under that name or give its path:

    MOSAIC_SFACE_MODEL=/path/to/face_recognition_sface_2021dec.onnx cargo build --release -p mosaic

The build says the same when it cannot fetch the file. Nothing is fetched
when the program runs: the file is inside it.

### Without the LGPL code

What develops the sensor data of RAW files, the crate
[rawler](https://crates.io/crates/rawler), is under the LGPL 2.1. It is a
feature of the build, `raw-develop`, which is on unless it is left out:

    cargo build --release -p mosaic --no-default-features

Without it RAW files are still shown, from the picture the camera put
inside each (see [RAW files](manual.md#raw-files)), and never larger than that.

### With the updater

The installers of a release are built with `--features self-update`, which
is what puts Check for Updates… in the Tools menu and asks GitHub for a
newer release when the program starts. A build without it has neither and
asks nothing of the network: it could not replace itself.

## Making a release

Set the version in `Cargo.toml`, tag that commit `v` and the version, and
push the tag. The Release workflow runs the tests, builds and signs the
installers, and drafts a release with them and with `latest.json`, which
is what the installed copies read. They find it once the draft is
published, and never as a draft or a pre-release.

The workflow needs these secrets: `UPDATE_PRIVATE_KEY` (and
`UPDATE_PRIVATE_KEY_PASSWORD` if it has one), the other half of
`crates/app/update.pub`, made with `cargo packager signer generate`; and
for the Mac, `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`,
`APPLE_API_KEY`, `APPLE_API_ISSUER` and `APPLE_API_KEY_BASE64`. Without
`APPLE_CERTIFICATE` a release is made for Windows and Linux alone, and
the copies on a Mac are told of none. Whoever has the first can have every
installed copy run what they like: with another key, copies installed
before can no longer be updated.

## Tests

The UI tests drive the real window headlessly. To also save pictures of it:

    MOSAIC_SCREENSHOTS=/some/dir cargo test -p mosaic

The tests that need a real library are left out of a plain `cargo test`.
To run them (`MOSAIC_SAMPLES` holds `ini`, `test` and `test_export`,
`MOSAIC_SAMPLES_TREE` is a photo tree):

    MOSAIC_SAMPLES=/path/to/samples MOSAIC_SAMPLES_TREE=/path/to/photos cargo test --workspace -- --ignored

## Translating

The app follows the system's language, and shows English where it has no
translation. To try another language on Linux:

    LANGUAGE=ca cargo run --release -p mosaic

The texts are in `crates/app/locales`, one file per language, named by its
code (`ca.yml`, `pt-BR.yml`). To add a language, copy `en.yml` and translate
the values; the tests fail if a text is missing or has lost a `%{…}`. Counted
texts need one entry for each plural form the language has (`one`, `few`,
`many`, `other`…).

## Trying things on a real library

To print what the reader understood from every `.picasa.ini` of a folder
tree, plus anything it did not recognise:

    cargo run -p picasa-format --example dump -- /path/to/photos

To make copies of the ini files of a real library that say nothing of
anybody (names, addresses, ids, file and folder names are replaced by
stand-ins of the same shape, the rest is kept byte for byte):

    cargo run -p picasa-format --example sanitise -- /path/to/inis /path/to/out

Its summary lists what it replaced without knowing what it was: look at
that, and at the output, before sharing it. The files in
`crates/picasa-format/tests/fixtures/library` were made this way: 31 of the
1,308 of one library, chosen so that every key, filter and form of line
found in it is in one of them.

To build every thumbnail and see how long it takes (writes only to the
cache directory, never to the photo tree):

    cargo run --release -p mosaic-library --example thumbs -- /path/to/photos /path/to/cache

To see what the detector finds in some photos, and how that compares with
the faces their ini has (nothing is written):

    cargo run --release -p mosaic-library --example faces -- /path/to/photos

To see what is found in some RAW files, where each picture would come from
and how long it takes (nothing is written beside them):

    cargo run --release -p mosaic-library --example raw -- /some/dir FILE...
