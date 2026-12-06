# mosaic (working name)

A cross-platform photo organiser that can open, and keep working with, a
library previously managed by Picasa.

## Layout

- `crates/picasa-format`: reads and writes Picasa's per-folder `.picasa.ini`
  files (stars, edits, crops, faces, albums). No dependencies, no UI.

- `crates/library` (`mosaic-library`): finds photo folders and watches them,
  renders photos with camera orientation plus the edits Picasa recorded for
  them, saves edits into the files the way Picasa did, writes captions and
  tags into them, moves, renames and deletes them along with what the ini
  says of them, exports copies of them, lays them out on pages to print,
  and keeps an on-disk thumbnail cache and an index of the library. No UI.

- `crates/app` (`mosaic`): the window, built with gpui (through `gpui-kit`)
  and laid out like Picasa's library.

## Running

    cargo run --release -p mosaic                    # remembers folders added with "Add Folder…"
    cargo run --release -p mosaic -- /path/to/photos # just this folder, nothing remembered

Starring, rotating, editing, hiding, albums and the names of people write
to the folder's `.picasa.ini`, as Picasa did. Photos themselves are only modified by File >
Save, by a caption or a tag, and by moving, renaming or deleting them.
Thumbnails, the index and the pages of the last print go to the user cache
directory (`~/.cache/mosaic` on Linux); which folders are shown, the
settings and the lists of albums and of people to the configuration
directory (`~/.config/mosaic`).

## Organising

- Albums: File > New Album (Ctrl+N) makes one of the selected photos. Photos
  are added from the album button beside the star, from the menu of a right
  click, or by dragging them onto the album in the list; in an album, Delete
  takes them out of it. An album's definition is written, like Picasa's, to
  the ini of every folder holding one of its photos; Mosaic also keeps its
  own list, so that an album still exists when it is empty.
- People: View > People shows Picasa's People panel. With a photo open it
  lists the faces the ini has for it, each with a small picture and a field
  for its name. Typing offers the people there are; Enter, or a click on
  one of them, names the face. The X beside a face takes its name off: the face stays
  marked, as a face of nobody that can be named again, and only the X of
  such a face removes it, after asking. "Add
  a person manually" lets a box be dragged around a face on the picture,
  which is then named the same way. View > Show Faces frames the faces on
  the picture itself, each with its name. In the list on the left, a right
  click on a person renames them (to the name of somebody else: merges the
  two, after asking) or removes them, which takes the name off their faces. A name is written, like Picasa's, as
  the face's rectangle and a contact id in `faces=` and the id's name under
  `[Contacts2]`, in the ini of each folder with a face of theirs; Mosaic
  also keeps its own list of people, so that a person is still known when
  no photo shows them.
- Captions and tags: the line under an open photo is its caption (Enter
  keeps it), and View > Tags (Ctrl+T) shows the tags of the selection and a
  field to add one. Both are written into the JPEG as IPTC, where Picasa put
  them and reads them from. Other formats get their caption in the ini, as
  in Picasa, and cannot be tagged.
- Files: File > Rename (F2) renames one photo, or numbers several (`Name`,
  `Name-1`, `Name-2`…), optionally with the date and the size in pixels.
  Dragging photos onto a folder moves them there, and File > Move to New
  Folder makes the folder first. Delete sends them to the system's trash.
  In each case the photo's part of the ini, its albums, the names of the
  people in it and the original Picasa set aside for it go along. Hide
  (Ctrl+H) keeps a photo out of sight until View > Hidden Pictures.
- Folders: Tools > Folder Manager has Picasa's three choices for each folder
  of the disk: Scan Once, Scan Always, and Remove. Watched folders are
  followed as they change, with no refresh; a folder scanned once is only
  looked at again by Folder > Refresh.
- Views: View > Folder View (also the buttons above the list) switches
  between the flat list and the tree, and sorts the flat list by creation
  date, recent changes, size or name. Folder > Sort By orders the photos.
  The slider beside the filters leaves out photos older than a date, and
  the search also looks through tags and the names of people.

What was found is remembered in an index, so the library is shown at once
on the next start (50,000 photos: well under a tenth of a second) and the
folders are looked through again behind it.

## Looking at photos

Double-click a photo to open it.

- Zoom: the wheel zooms around the pointer, and dragging moves a picture
  larger than the view. The slider at the bottom right does the same, with
  buttons for the whole picture (Ctrl+0) and its actual size (1:1, Ctrl+1);
  Ctrl+= and Ctrl+- zoom in steps. A photo is shown whole from a picture
  of at most 2048 pixels a side; zoomed further in than that has pixels
  for, it is read again at full size, behind the window.
- Full screen: View > Full Screen (F11) shows the open or selected photo
  alone on the screen. The arrow keys step, the wheel zooms, Esc leaves.
- Slideshow: View > Slideshow (Ctrl+4), or the play button beside the
  album button, starts from the open or selected photo and goes through
  its album or folder as listed, edits and filters included. Space pauses,
  the arrow keys step, Esc leaves. The buttons that come up when the
  pointer moves also set how long each photo stays (1 to 20 seconds),
  which is remembered.

## Exporting and printing

Both work on the selected photos, or the open one, as they look with their
edits, and leave the photos and the ini as they are. Each also has a button
beside the slideshow's.

- Export: File > Export Picture to Folder (Ctrl+Shift+S) writes copies into
  a new folder, named after the album or folder they are from, in a place
  of your choice: `Mosaic/Exports` in your Pictures folder until you choose
  one. It refuses to export into the folder the photos themselves are in;
  into another folder of the library it does, and says that the copies
  will show there. They can be made smaller (320 to 4096 pixels on the longer
  side; never larger), written at another JPEG quality (Automatic keeps the
  original's, Normal is 85, Maximum 100, Minimum 10, or Custom) and given a
  line of text in the bottom right corner as a watermark. A photo for which
  none of that changes anything is copied byte for byte; any other is
  written as a JPEG, with the EXIF, the caption and the tags of the
  original. A file already there is never replaced: the new one gets a
  number (`name-1.jpg`). Photos with edits Mosaic cannot draw are left out,
  and listed when the export ends. The place and the settings are
  remembered.
- Print: File > Print (Ctrl+P) lays the photos out on A4 or Letter paper at
  Picasa's sizes (Wallet, 3.5 × 5, 4 × 6, 5 × 7, 8 × 10, Full Page), as many
  to a sheet as fit, shrunk or cropped to fit, with the caption or the file
  name under each if wanted, and as many copies of each as asked for. Folder
  > Print Contact Sheet does the whole album or folder, thirty to a sheet,
  each with its name. The dialog shows the sheets as they will print.

  The sheets are written as a PDF. On Linux and macOS it can be sent
  straight to one of the printers the system's print service (CUPS) knows,
  at actual size; the printer is only used once you have picked it, and is
  remembered. Otherwise, and always on Windows, pick "Open as a PDF": the
  sheets open in your PDF viewer, to be printed from there. Print them at
  actual size (100%, not "fit to page"), or the 4 × 6 will not be 4 × 6.

## Editing

The panel on the left of an open photo has Picasa's tabs:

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
- Captions and tags are written as IPTC only. Picasa 3.9 wrote them as XMP
  too; a photo that already has XMP keeps it unchanged, so a program that
  prefers XMP shows what was there before.
- The order of the photos (Folder > Sort By) is one setting for the whole
  library, not one per folder.
- How Picasa spelled the date and the size it added to a file name is not
  known; here they follow the name after an underscore.
- Deleting a photo also sends the original Picasa kept for it to the trash;
  Picasa left it in `.picasaoriginals`.
- Mosaic does not write to Picasa's own database, so an album made here
  reaches Picasa only through the ini files, when it reads them. The same
  goes for people: Picasa's `contacts.xml` is read, never written. A name
  given or changed here is kept in Mosaic's own list, which wins over
  Picasa's where both know a contact, and Picasa's own list still has the
  old name.
- Faces are not looked for: the ones shown are those Picasa recorded and
  those drawn by hand. Nor are people suggested for a face.
- Where a face's rectangle is on the picture rests on what others found,
  not on Picasa itself. It is taken to be relative to the photo as the file
  stores it: turned with the EXIF orientation, then cropped, straightened
  and turned as the ini says. The EXIF part was measured by others on real
  JPEGs (picasa2digikam's tests, whose numbers are in the tests here, and
  ExifTool's `picasa_faces.config`). That `rotate=` and a crop leave the
  rectangles alone was not seen on a photo, but is what the shapes of the
  rectangles in the ini files of one real library say: those of turned
  photos are of faces lying on their side, and those of cropped photos do
  not follow the crop. A face whose middle the crop leaves out is not
  framed. Under Straighten the frame follows the face's middle and stays
  level, which is a guess.
- A face that loses its name stays in the ini, rectangle untouched, in
  Picasa's own form for a face of nobody (`ffffffffffffffff`). In Picasa
  the X beside a face meant "ignore", which it kept in its database only;
  here it takes the name off, and a second X, after a question, takes the
  face out of the ini, which is the one thing here that loses a rectangle
  Picasa found. No other face is written as nobody's: one drawn by hand is
  only written once it has a name. Faces without a name are framed without
  a label, count for the filter of photos with faces, and are nobody in
  the list of people and to the search.
- A new person gets a random contact id of the form of Picasa's; how
  Picasa made its own is not known. A person Picasa knew under several ids
  (it gave out new ones when its database was rebuilt) is one person here,
  by name, and a new face of theirs takes the id their folder already uses.
- A person's line under `[Contacts2]` goes from a folder's ini with their
  last face there. Picasa left such lines behind.
- There is no dialog for a new person (Picasa's asked for an e-mail
  address too): a name nobody has makes one. The names offered are listed
  under the field rather than completed in it. The frames are always there
  while View > Show Faces is on, not only under the pointer, and not in
  full screen. Over the thumbnails the panel only says who is in the
  selected photos. It has the place of the Tags panel, as in Picasa.
- Naming, renaming and removing people cannot be undone with Ctrl+Z, which
  is about edits, as in Picasa.
- Full screen is a menu entry and F11, not Ctrl+Alt held down, and the
  whole window goes full screen for it.
- While a tool that places something on the picture is in use (Crop,
  Straighten, Text, the Neutral Color Picker, an effect), the picture is
  shown whole and cannot be zoomed.
- Zoom ends at four screen pixels for each of the photo's. A photo with a
  side longer than 8192 pixels is drawn at that size when zoomed in.
- The slideshow only dissolves from one photo to the next, stops at the
  last one, and has no captions, music or loop.
- Export writes a JPEG only when it has to draw the picture again. A photo
  that would come out unchanged is copied as it is, whatever its format,
  where Picasa wrote every picture again. One in another format that is
  drawn again becomes a JPEG, as in Picasa; if it had transparency, that is
  shown on white.
- Export's Automatic quality is the quality the original's own tables
  correspond to; how Picasa chose it is not known, nor what number its
  Minimum stood for (here 10). The size is one of the slider's stops, not
  any number, and a photo is never enlarged.
- The watermark is drawn in this computer's sans-serif font, at a size and
  place that only resemble Picasa's.
- An exported JPEG keeps the EXIF and IPTC of the original (upright, with
  the new size, and without the small embedded copy, as after Save), and
  any XMP unchanged. What another format had besides its caption is not
  carried over.
- Printing goes through a PDF, not straight through a printer driver. So
  there is no choice of paper type, tray or print quality here: the
  printer's defaults apply, or what the PDF viewer offers. The paper is A4
  or Letter only, and printers are found on Linux and macOS only.
- The print layouts have Picasa's names and sizes, but where each print
  falls on the sheet is this program's. Wallet is 2.5 × 3.5 inches, the
  contact sheet five across and six down. A print is not centred on what
  the printer can reach: a printer that cannot print to the edge may cut
  an 8 × 10 on A4.
- There are no borders around prints, and the text under them is only the
  caption or the file name, in one font and size.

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
