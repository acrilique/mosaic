# mosaic (working name)

A cross-platform photo organiser that can open, and keep working with, a
library previously managed by Picasa.

## Layout

- `crates/picasa-format`: reads and writes Picasa's per-folder `.picasa.ini`
  files (stars, edits, crops, faces, albums). No dependencies, no UI.

- `crates/library` (`mosaic-library`): finds photo folders, renders photos
  with camera orientation plus the edits Picasa recorded for them, saves
  edits into the files the way Picasa did, and keeps an on-disk thumbnail
  cache. No UI.

- `crates/app` (`mosaic`): the window, built with gpui (through `gpui-kit`)
  and laid out like Picasa's library.

## Running

    cargo run --release -p mosaic                    # remembers folders added with "Add Folder…"
    cargo run --release -p mosaic -- /path/to/photos # just this folder, nothing remembered

Starring, rotating and editing write to the folder's `.picasa.ini`, as
Picasa did. Photos themselves are only modified by File > Save. Thumbnails go
to the user cache directory (`~/.cache/mosaic` on Linux).

## Editing

Double-click a photo to open it. The panel on the left has Picasa's tabs:

- Basic Fixes: Crop (with Picasa's list of shapes), Straighten, I'm Feeling
  Lucky, Text and the Fill Light slider.
- Tuning: Fill Light, Highlights, Shadows, Color Temperature and the Neutral
  Color Picker.
- Effects: Sharpen, Sepia, B&W, Warmify, Film Grain, Tint, Saturation, Soft
  Focus, Glow, Filtered B&W, Focal B&W and Graduated Tint.

Every edit is added to the photo's `filters=` list in the ini, in Picasa's
own form, so Picasa shows the same edits and Mosaic shows Picasa's. Undo
(Ctrl+Z) takes the last edit off the list and keeps it in `redo=`, as Picasa
does, so Redo (Ctrl+Y) still works after a restart.

File > Save (Ctrl+S) writes the edits into the photo, moves the untouched
file to the folder's `.picasaoriginals` and the edit list to the ini there.
File > Revert brings the original back; Undo Save also makes the edits
unsaved edits again. Edit > Copy All Effects and Paste All Effects, and
Picture > Batch Edit, work on every selected photo.

### How close it is to Picasa

The arithmetic of the edits follows what others have read out of Picasa 3.9
([jialiang/google-picasa-analysis](https://github.com/jialiang/google-picasa-analysis)
and the notes of [PicasaPy](https://github.com/sanchomuzax/PicasaPy)), in
integers where Picasa used integers. What differs, knowingly:

- Auto Contrast and Auto Color are not drawn (nor offered): how Picasa chose
  their strength is not known well enough. Photos with them say so under
  Properties, and are not saved over.
- The effects of Picasa's two later Effects tabs (Vignette, Lomo-ish…) are
  not drawn either.
- Red-eye and Retouch are listed but need no drawing: Picasa wrote them into
  the photo at once and kept no record of where they were.
- Film Grain is random in Picasa too, so only its look matches. Warmify is
  within a level of Picasa's table. Graduated Tint and the colour
  temperature of Picasa 2's tuning are likenesses.
- Highlights and Shadows lack the half-step of random dither Picasa adds.
- A caption is drawn with the font of that name installed here, and where a
  turned caption pivots is a guess.

The UI tests drive the real window headlessly. To also save pictures of it:

    MOSAIC_SCREENSHOTS=/some/dir cargo test -p mosaic

## Translating

The app follows the system's language, and shows English where it has no
translation. To try another language on Linux:

    LANGUAGE=ca cargo run --release -p mosaic

The texts are in `crates/app/locales`, one file per language, named by its
code (`ca.yml`, `pt-BR.yml`). To add a language, copy `en.yml` and translate
the values; the tests fail if a text is missing or has lost a `%{…}`. Counted
texts need one entry for each plural form the language has (`one`, `few`,
`many`, `other`…).

## Trying the reader on a real library

    cargo run -p picasa-format --example dump -- /path/to/photos

It walks the folder tree and prints what it understood from every
`.picasa.ini`, plus anything it did not recognise.

To build every thumbnail and see how long it takes (writes only to the
cache directory, never to the photo tree):

    cargo run --release -p mosaic-library --example thumbs -- /path/to/photos /path/to/cache
