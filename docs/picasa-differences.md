# How close Mosaic is to Picasa

Mosaic reads and writes what Picasa left in a library, and its window is
laid out like Picasa's. This is the list of what differs, knowingly, and of
where what it does rests on a guess, on memory or on what others found
rather than on Picasa itself. What each feature does is in the
[manual](manual.md).

## Edits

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

## Captions, tags and files

- Captions and tags are written as IPTC only. Picasa 3.9 wrote them as XMP
  too; a photo that already has XMP keeps it unchanged, so a program that
  prefers XMP shows what was there before.
- The order of the photos (Folder > Sort By) is one setting for the whole
  library, not one per folder.
- How Picasa spelled the date and the size it added to a file name is not
  known; here they follow the name after an underscore.
- Deleting a photo also sends the original Picasa kept for it to the trash;
  Picasa left it in `.picasaoriginals`.

## Albums and people

- Mosaic does not write to Picasa's own database, so an album made here
  reaches Picasa only through the ini files, when it reads them. The same
  goes for people: Picasa's `contacts.xml` is read, never written. A name
  given or changed here is kept in Mosaic's own list, which wins over
  Picasa's where both know a contact, and Picasa's own list still has the
  old name.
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

## Faces

- What tells faces apart is not Picasa's, so neither are the groups nor
  the suggestions: faces Picasa put together may be apart here, and the
  other way round. The two thresholds have Picasa's names and not its
  scale: they are the cosine described in [Faces](faces.md), times a hundred.
- A face is asked about under one person at a time, the likeliest; Picasa
  could show it under several. Faces confirmed, one by one or at once, are
  the person's like any other and are not marked among their photos: what
  the last "Confirm These" named can be taken back, not looked up.
- A group is named whole, or a face is taken out of it first; Picasa also
  let a group be opened and some of its faces picked. The number beside
  "Unnamed" in the list is of faces, where every other entry there counts
  photos.
- A no is for one face and one person. Picasa kept its own in its
  database; here they are in a text file, and Picasa knows nothing of
  them.
- A face of the ini is only compared with others once the same face has
  been found by looking at the photo, since what it looks like is worked
  out from the eyes, the nose and the mouth the detector marks: a face
  Picasa has that the detector does not find (a profile, a very small
  one) keeps its name and is no example for the others.
- The detector is not Picasa's, and neither are its rectangles: it frames
  a face from the eyebrows to the chin, where Picasa framed the head. A
  found face is therefore shown, and written when it is named, in a
  rectangle 1.55 times as wide and 1.4 times as tall as the detector's,
  set a little higher. Those numbers come from one face of one photo of a
  real library, which Picasa had found and the detector found again; the
  shape they give (about 0.85 as wide as tall) is close to that of
  Picasa's rectangles in that library (0.83). How Picasa sized its own is
  not documented anywhere, so a rectangle made here is like Picasa's and
  not the one Picasa would have made.
- One pass is made over each photo, at 640 pixels. Faces smaller than a
  hundredth of the photo's longer side, the far rows of a crowd, are not
  found; a second pass at twice the size found no face more in the photos
  it was tried on and two things that were no faces, at four times the
  cost. Now and then a hand or a pattern is taken for a
  face: that is what the X is for.
- A face found and not named exists only in Mosaic's cache, so Picasa does
  not see it; Picasa kept such faces in its database, and wrote them to
  the ini as faces of nobody only sometimes. Likewise what is ignored here
  is not ignored in Picasa.
- There is no "Ignored" view of the whole library: a photo's ignored faces
  are listed in the People panel when it is open.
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
  here it takes the name off, and a second X ignores the face. Ignoring a
  face of the ini takes it out of the ini, without a question: the list of
  ignored faces keeps its rectangle, and having the face back writes it
  to the ini again as it was. No other face is written as nobody's: one
  drawn by hand, or found, is only written once it has a name. Faces without a name are framed without
  a label, count for the filter of photos with faces, and are nobody in
  the list of people and to the search.

## The Photo Tray and the keys

- The Photo Tray follows what Picasa's guides and help say of it and
  pictures of Picasa 2 and 3 that others published (the
  [Getting Started Guide](https://manualzz.com/doc/22385522/google-picasa-photo-management-software-user-guide),
  ["Select multiple photos"](https://sites.google.com/site/picasaresources/picasa/select-multiple-photos),
  [the keyboard shortcuts](https://sites.google.com/site/picasaresources/picasa/keyboard-shortcuts),
  [Geeks on Tour's guide to 3.9](https://manualzz.com/doc/22476390/google-3.9-picasa-user-manual),
  [picasageeks.com](https://picasageeks.com/2012/02/picasa-tip-resize-a-batch-of-pictures/),
  [makeuseof.com](https://www.makeuseof.com/tag/picasa-101-enjoying-the-view/),
  [a book on Picasa 2](https://flylib.com/books/en/3.43.1.32/1/)): the
  three buttons in a column at the tray's right with their pin, circle
  and album, "Selection" written in the room the photos leave, the green
  mark in the lower left corner of a held photo, Ctrl+H, that Clear takes
  out what is selected in the tray or else everything, that photos
  dragged into the tray are held, and that the buttons beside the tray
  take all of it. Clear asking first is said of Picasa 2; here it asks
  only when photos are held. The words of the three tooltips and of the
  question are ours.
- What Picasa's menus and keys did with held photos is written nowhere
  that could be found. That Delete, Hide and Remove from Album leave them
  alone, that everything else takes them, and that Set as Desktop and Make
  a Poster are about the one selected, is this program's choice: what
  removes a photo from sight acts on what is in sight. Likewise that a
  hidden photo leaves the tray, that a search or a filter takes nothing
  out of it, that nothing is held from one run to the next, and what the
  tray does with a photo open.
- Ctrl+H is Hold, as in Picasa, so hiding has no key; the lists of
  Picasa's keys have none for it either. Ctrl+Shift+H, which unhid, does nothing now (in Picasa it flipped
  the picture). Picasa's Ctrl+D (clear the selection) and Ctrl+I (invert
  it) are not there.
- With nothing selected Picasa's tray stood for the whole folder ("Folder
  Selected - 55 photos") and its buttons worked on that. Here an empty tray
  is empty, and the buttons wait for a selection.
- The tray shows at most 27 photos, in three rows, and counts the rest
  ("+12"); how far Picasa shrank them is not known. Its photos cannot be
  dragged out of it: a drag starts from the thumbnails above, and carries
  the whole tray if the photo dragged is in it. Held photos are not marked
  among the thumbnails, only in the tray. Picasa's tray was taller, with
  the star and the turns in a row over Export, Print and the others; here
  they are in one row.

## Looking at photos

- Full screen is a menu entry and F11, not Ctrl+Alt held down, and the
  whole window goes full screen for it.
- While a tool that places something on the picture is in use (Crop,
  Straighten, Text, the Neutral Color Picker, an effect), the picture is
  shown whole and cannot be zoomed.
- Zoom ends at four screen pixels for each of the photo's. A photo with a
  side longer than 8192 pixels is drawn at that size when zoomed in.
- The slideshow only dissolves from one photo to the next, stops at the
  last one, and has no captions, music or loop.
- The histogram box is where a picture of Picasa 3.9 has it, at the foot
  of the edit panel, with its button at the left above the photo; before
  Picasa 3.6 it lay over a corner of the photo, with the button under it
  ([picasageeks.com](https://picasageeks.com/2009/09/picasa-tip-picture-information/),
  [cursus-fotografie.nl](https://cursus-fotografie.nl/histogram-fotocamera.php)).
  Its text follows those pictures ("1/266s", "f/3.1", "ISO: 64", "Focal
  Length: 6.3mm", "(35mm equivalent: 38mm)"). The colours of the three
  shapes, and how tall they are drawn, are this program's: the fullest
  level that is neither black nor white reaches the top, so that a burnt
  out sky does not flatten the rest. It counts the picture the viewer
  draws, of 2048 pixels at most, not the file's every pixel. A video has
  no histogram.

## Properties

- What the Properties panel looked like, what it called each line, in
  which order, and how it wrote the values is taken from pictures of
  Picasa 3.8 and 3.9 that others published
  ([picasageeks.com](https://picasageeks.com/2010/10/who-took-that-picture/),
  [its ISO article](http://picasageeks.com/2011/05/how-picasa-can-teach-you-to-take-better-pictures),
  [makeuseof.com](https://www.makeuseof.com/tag/heck-photo-checking-picasa-camera-settings/)),
  not from Picasa's help, which does not describe it. They show the lines
  from Location to Exposure Program, and JPEG Quality, Unique ID, the
  resolution and Software near the end. Where the lines between those went
  (exposure bias and mode, widest aperture, lens, GPS) and after them
  (colour space, artist, copyright), what they were called and how their
  values were written is this program's choice. Of the words a value can
  be, only "Normal", "Not Used", "Auto", "Matrix", "Program" and "Inches"
  were seen; the others are ours.
- Picasa went on to list every tag a file had (YCbCr Positioning,
  Components Configuration, Compressed Bits Per Pixel…), a small picture
  of the file's own thumbnail, and CCD Width with a 35mm focal length it
  worked out from that when the camera gave none. None of these is listed
  here, and what cameras keep in notes of their own (the lens, on older
  ones) is not read. Picasa listed ISO among the other tags in one of the
  pictures and after F Number in another; here it is after F Number.
- The camera's dates are written as the file has them, which is what
  Picasa did. File Date is written as Mosaic writes dates, where Picasa
  wrote it as Windows was set to; sizes are "320 KB" where Picasa had
  "320KB", and dimensions have a × where Picasa had an x. Dimensions are
  the picture's as the file stores it, but of a RAW file as it is shown
  upright.
- What Picasa's panel said with several photos selected, with none, and
  of a video is not known: what it says here is in the
  [manual](manual.md#properties). The list of edits under the properties was never in
  Picasa's panel; it was Mosaic's own "Properties" tab of the edit panel
  before there was this one. The tags and the people of a photo, which
  that tab also listed, are in their own panels.
- Alt+Enter shows and hides the panel, as in Picasa, but not while a
  field or a menu has the keys: the panel would take the place of the one
  being typed in.
- A RAW file's properties are read from the file itself where it is a
  TIFF (most are, Olympus's and Panasonic's under a number of their own),
  from the camera's own picture inside it for Fuji's, and from the boxes
  Canon's CR3 keeps them in, without what GPS gave. Only Adobe's DNG and
  Canon's boxes were tried, and on files made up for the tests, not on a
  camera's.

## Exporting and printing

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

## The Create menu

- The Create menu has Picasa's entries in Picasa's order, without those
  for services that are gone (Publish to Blogger, the uploads) and without
  Create a Gift CD. Movie has "From Selection" only: there is no Face
  Movie. The collage and movie buttons Picasa also had in the tray and in
  each folder's heading are not there.
- Picasa's own help for these features is still to be read in the
  Internet Archive and is what the collage screen, the Movie Maker and Add
  to Screensaver follow. Its dialogs are described nowhere that could be
  found, so some of what follows is from memory: that Set as Desktop asks
  first, the poster sizes, which choice each dialog and screen starts
  with, the lists of page formats, transitions and movie dimensions, and
  the names of the HTML templates.
- Set as Desktop was for Windows in Picasa. Here the picture is a JPEG,
  and how it fills the screen is left to the desktop. Only the Linux
  desktops listed in the [manual](manual.md#creating) are known; on the others the picture is
  written and has to be set by hand; whether it was cannot be known, so
  two pictures are kept there, the newest and the one before. A collage
  set as the desktop is the file in `Collages` itself: move or delete it
  and the desktop loses its picture. Telling the desktop was not tried by
  hand on any system: the tests stop short of it, so as not to change the
  desktop of whoever runs them.
- A poster's sheets are the photo's own pixels, cut and not enlarged:
  printed one to a sheet they make the poster. What Picasa named the
  files, and how much its tiles overlapped, is not known.
- Where each photo of a collage goes is this program's arithmetic, in all
  six kinds: Picasa's is not documented. A grid whose rows the photos do
  not fill leaves the last places empty. The shadows are plain, and the
  borders have one width each.
- The collage screen has no drafts: Close asks before a collage that was
  worked on is lost, where Picasa kept it as a draft. A finished collage
  cannot be opened again with Edit Collage, and there is no Reset. A photo
  has no menu under the right button: the buttons above the collage do
  what it did. The handle that turns and sizes a photo is beside it, where
  Picasa had a wheel in its middle. The background colour is one of
  fourteen, not any colour. While the screen is open it has the whole
  window: Picasa showed it as a tab beside the library.
- Picasa wrote a collage's size by rules that are not known; here it is
  3000 pixels on the longer side whatever the page format.
- Add to Screensaver ended, in Picasa, by opening Windows' own dialog with
  Picasa's screensaver chosen in it. Mosaic has no screensaver and opens
  no system dialog: the folder of copies is what it offers instead, and
  pointing the system's screensaver at it is left to you. The folder
  follows the album only when photos are added from this menu, not when
  one is taken out of the album. Whether Picasa marked its Screensaver
  album in the ini in any way but its name is not known: an album named
  "Screensaver", or as this language calls it, is taken to be it.
- A movie is an MP4 (H.264, or MPEG-4 if that is all the ffmpeg at hand
  has, with AAC sound), 30 frames a second, where Picasa wrote WMV or MOV.
  Writing it needs `ffmpeg`, which Mosaic does not come with: a video
  encoder in pure Rust would have been AV1, far slower and played by
  fewer things, and the others need a C compiler to build.
- A movie is made of photos only: a video among those selected is left
  out, where Picasa's Movie Maker took video clips too.
- The Movie Maker has no drafts (Close asks, as in the collage) and no
  Edit Movie, no full screen preview, no YouTube, and the preview has no
  sound. Six transitions are
  drawn; Picasa had more. Where Pan and Zoom takes a photo is this
  program's. The text of a slide is typed as one line, and goes in one
  of four places that are not Picasa's templates. What Picasa did with
  text too long for the frame could not be found out: here it is broken
  into lines between words first, and only then made smaller. The first
  slide has the title and the date of the first photo as one text.
- The pages of Export as HTML Page are this program's own: what Picasa's
  templates looked like, beyond one or two pages on grey, black or white,
  is not known. Of its XML only the `itemName` of each picture and the
  `images` folder were seen (in a script others wrote to read it); the
  other fields are a guess. Picasa wrote every picture as a JPEG; here
  those a browser shows as they are (PNG, GIF, WebP) stay what they were
  when nothing changes them. A folder of that name already there is not
  written into: the new one gets a number. Picasa kept these in `Picasa
  HTML Exports` in the home folder; here they are with the rest in
  Pictures.

## Videos

- A video is not played inside Mosaic, where Picasa played it in its own
  window, through the codecs Windows had. A double click hands it to the
  system's player. Mosaic could only have shown its pictures, asked of
  ffmpeg one after the other, without the sound: ffmpeg has no way to
  give a window its sound, and what plays sound from Rust needs a library
  of the system to be built against. What is shown of a video here is a
  picture of the moment its bar is at, 1920 pixels on the longer side at
  most; dragging the bar fetches the picture of where it comes to rest,
  which can take up to half a second.
- Because of that a video is not in a slideshow and has no full screen,
  where Picasa's slideshows played the videos among the photos.
- Without ffmpeg there is no picture of a video at all, where Picasa
  needed nothing installed for the formats Windows knew.
- A video is shown whole and cannot be zoomed, turned or seen with its
  faces framed.
- Start and End are kept while the video is open and no longer, and
  nothing plays the part between them to be seen; Picasa
  kept them with the video, and had Undo and Redo for them. Export Clip
  copies the picture and the sound as they are, so the clip begins at the
  nearest picture the video can be cut at, which may be up to a second or
  two from Start. There is no Upload to YouTube.
- That snapshots went to `Captured Videos` and where the film mark sat on
  a thumbnail are from memory; that clips went to `Exported Videos`, the
  Start and End buttons at the lower right and Take Snapshot at the upper
  left are from Picasa's help ("Trimming a video clip").
- Picasa's Export had a choice for movies (the whole movie, or its first
  picture); here a video is always copied whole.
- What the date of a video is in Picasa is not known. Here it is the
  time the file says it was made, which cameras write in universal time
  and some write in their own: such a video is filed some hours off.
  MKV, WMV, ASF and MPG files are not read for it at all.

## RAW files and other formats

- A RAW file's picture is the camera's own where that is large enough, and
  otherwise one developed here and matched to it (see [RAW files](manual.md#raw-files)). Picasa
  developed every RAW file itself, with its own decoder, and its pictures
  were known for not looking like the cameras'. Neither looks like
  Picasa's.
- File > Save on a RAW file writes a JPEG beside it and leaves the RAW
  file where it is, as Picasa's Save a Copy did. Picasa's own Save,
  according to its help, made the JPEG and moved the original to
  `.picasaoriginals` like any other; what it called the JPEG, and what it
  wrote in the two inis, could not be found out, so that is not imitated:
  a RAW file is never moved by a save here, and stays listed as edited.
  Saved twice, there are two JPEGs.
- A JPEG made from a RAW file has the date it was taken and its caption,
  and nothing else of what the camera recorded (lens, exposure, place).
- Faces are found in the camera's own picture and framed on the one
  shown. Where that one is developed, a few pixels of the sensor's edge
  that the camera left out can put a frame that much off.
- HEIC, HEIF and AVIF files, which Picasa never had, are not read.
