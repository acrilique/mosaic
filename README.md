# mosaic (working name)

A cross-platform photo organiser that can open, and keep working with, a
library previously managed by Picasa.

## Layout

- `crates/picasa-format`: reads and writes Picasa's per-folder `.picasa.ini`
  files (stars, edits, crops, faces, albums). No dependencies, no UI.

- `crates/library` (`mosaic-library`): finds photo folders and watches them,
  renders photos with camera orientation plus the edits Picasa recorded for
  them, reads the RAW files of cameras, lists videos and says what their
  files say of them, saves edits into the files the way Picasa did, writes
  captions and
  tags into them, moves, renames and deletes them along with what the ini
  says of them, exports copies of them, lays them out on pages to print,
  makes posters, collages, movies and web pages of them, looks for faces in
  them and tells which of them look alike, reads what their cameras
  recorded in them, counts the histogram of a picture, and keeps an on-disk
  thumbnail cache and an index of the library. No UI.

- `crates/app` (`mosaic`): the window, built with gpui (through `gpui-kit`)
  and laid out like Picasa's library.

## Building

    cargo build --release -p mosaic

The first build fetches one file that is too large to keep here (39 MB):
the network that tells faces apart, `face_recognition_sface_2021dec.onnx`
(see Faces, below). The build script of `crates/library` gets it with the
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

What develops the sensor data of RAW files, the crate
[rawler](https://crates.io/crates/rawler), is under the LGPL 2.1, unlike
everything else Mosaic is built from. It is a feature of the build,
`raw-develop`, which is on unless it is left out:

    cargo build --release -p mosaic --no-default-features

Without it RAW files are still shown, from the picture the camera put
inside each (see RAW files, below), and never larger than that.

## Installing

Every [release](https://github.com/acrilique/mosaic/releases) has an
installer for Windows (`.msi`), a disk image for each kind of Mac (`.dmg`,
`aarch64` for Apple's processors and `x64` for Intel's) and an AppImage
for Linux, which is made executable and run from wherever it is kept. The
Mac ones are signed and notarised; Windows warns of the installer, which
is not signed.

A copy installed from one of these asks GitHub, when it starts, whether a
newer release is out: one request for a small file, which says nothing of
the computer or the library. If there is one, a dialog says so with what
the release says is new, and nothing more happens unless it is told to:
Download fetches the new version, which is used only if it carries the
signature of the release workflow, and Restart Now puts it in place and
starts it. Windows asks for permission then, as it did for the installer.
Tools > Check for Updates… asks at any time, and Tools > Check for
Updates at Startup turns the asking off.

A copy built as above has neither entry in its Tools menu and asks
nothing of the network: it could not replace itself. The releases are
built with `--features self-update`.

### Making a release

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
the copies on a Mac are told of none. Whoever
has the first can have every installed copy run what they like: with
another key, copies installed before can no longer be updated.

## Running

    cargo run --release -p mosaic                    # remembers folders added with "Add Folder…"
    cargo run --release -p mosaic -- /path/to/photos # just this folder, nothing remembered

Starring, rotating, editing, hiding, albums and the names of people write
to the folder's `.picasa.ini`, as Picasa did. Photos themselves are only modified by File >
Save, by a caption or a tag, and by moving, renaming or deleting them. A
RAW file and a video are never written into, by anything.
Thumbnails, the index, the faces found in the photos with what each looks
like and which look alike, and the pages of the last print go to the user
cache directory (`~/.cache/mosaic` on Linux); which folders are shown, the
settings, the lists of albums and of people, the faces to ignore, what
you said a face is not and the picture that is the desktop's background to
the configuration directory (`~/.config/mosaic`). What the Create menu
makes goes to `Mosaic` in your Pictures folder (see Creating, below), and
so do the pictures and the clips taken out of videos.

On a Mac the keys written here with Ctrl are with Command, as the clicks
are.

## Organising

- The Photo Tray, at the bottom left, shows the selected photos, as
  Picasa's did, the more of them the smaller. At its right are Picasa's
  three buttons, one over the other. Hold (the green pin, Ctrl+H) keeps
  what is selected in the tray: a held photo has a green dot in its corner
  and stays there while photos are selected in another folder or album, or
  found by another search, so that photos from several places are gathered
  and then used together. Photos dragged into the tray are held too. Clear
  (the red circle) takes out of the tray the photos clicked in it (Ctrl or
  Shift adds to them), held or only selected; with none clicked it empties
  the tray, after asking if photos are held. Add To (the blue album) puts
  everything in the tray in an album, or in a new one. What takes the whole
  tray: the star and the turns beside it, albums, tags, Batch Edit, Copy
  and Paste All Effects, Undo and Redo, Save and Revert, Rename (which
  numbers them across their folders), Move to New Folder and a drag onto a
  folder, an album or the starred photos, Export, Print, and Picture
  Collage, Movie and Add to Screensaver of the Create menu, with their Get
  More; the status bar and the Tags, People and Properties panels count it
  too. What is about the photos selected where you are looking, and leaves
  the held ones alone: Delete, Remove from Album, Hide and Unhide, View and
  Edit, the slideshow, and Set as Desktop and Make a Poster, which are
  about one photo. With a photo open the tray shows it beside what is
  held, and Hold holds it, so photos can be gathered as they are looked
  at; a star, a turn, an edit, a caption or a tag is then the open photo's
  alone, while albums, Export, Print and the Create menu still take the
  tray. A held photo that is renamed or moved is held under its new name;
  one that is deleted, hidden, or whose folder leaves the library, leaves
  the tray. What is held is not kept when Mosaic is closed.
- Albums: File > New Album (Ctrl+N) makes one of the photos in the tray.
  Photos are added with the tray's Add To button, from the menu of a right
  click, or by dragging them onto the album in the list; in an album, Delete
  takes them out of it. An album's definition is written, like Picasa's, to
  the ini of every folder holding one of its photos; Mosaic also keeps its
  own list, so that an album still exists when it is empty.
- People: View > People shows Picasa's People panel. With a photo open it
  lists the faces the ini has for it and the ones found by looking at it
  (see Faces, below), each with a small picture and a field
  for its name. Typing offers the people there are; Enter, or a click on
  one of them, names the face. The X beside a face takes its name off: the face stays
  marked, as a face of nobody that can be named again. The X of
  such a face ignores it: it is not shown again, and is listed under
  "Ignored" at the end of the panel, with a button to have it back. "Add
  a person manually" lets a box be dragged around a face on the picture,
  which is then named the same way. View > Show Faces frames the faces on
  the picture itself, each with its name. In the list on the left, a right
  click on a person renames them (to the name of somebody else: merges the
  two, after asking) or removes them, which takes the name off their faces. A face Mosaic
  thinks it knows has a question under it ("Is this Maria?") with a button
  for yes and one for no, and the people it looks like come first among
  those offered as you type (see Faces, below). A name is written, like Picasa's, as
  the face's rectangle and a contact id in `faces=` and the id's name under
  `[Contacts2]`, in the ini of each folder with a face of theirs; Mosaic
  also keeps its own list of people, so that a person is still known when
  no photo shows them.
- Captions and tags: the line under an open photo is its caption (Enter
  keeps it), and View > Tags (Ctrl+T) shows the tags of the selection and a
  field to add one. Both are written into the JPEG as IPTC, where Picasa put
  them and reads them from. Other formats, RAW files and videos among them,
  get their caption in the ini, as in Picasa, and cannot be tagged.
- Properties: View > Properties (Alt+Enter), the button with an i at the
  bottom right, or Properties in the menu of a right click, shows Picasa's
  Properties panel, in the place of the Tags and People panels. It says
  whose properties they are ("Properties of IMG_0001.JPG:") and lists them,
  each name over its value: where the file is, its size and its dimensions,
  then what the camera recorded in it, in Picasa's order and written as
  Picasa wrote it (Camera Make, Camera Model, the three dates as the file
  has them, File Date, Orientation, Flash, Focal Length, Focal Length in
  35mm Film, Exposure Time as `0.004s (1/250)`, F Number as `f/2.8`, ISO,
  White Balance, Metering Mode, Exposure Program), then the exposure bias
  and mode, the widest aperture, the lens, the place and height GPS gave,
  the JPEG quality, the Unique ID, the resolution, the software, the colour
  space, the artist and the copyright. What a file does not have is not
  listed: a drawing has a place, a size, dimensions and a date. A RAW file
  lists what its camera recorded like any photo, and a video what its file
  says (dimensions, duration, when it was made) or, open, what ffmpeg says
  of it. Under them are the edits the ini has for the photo, with those
  Mosaic cannot draw marked. With several photos selected the panel says
  how many they are, their folder if they share one and what they take on
  the disk; with none, the same of the album or folder being looked at.
  The file is read behind the window, and again when it changes.
- Files: File > Rename (F2) renames one photo, or numbers several (`Name`,
  `Name-1`, `Name-2`…), optionally with the date and the size in pixels.
  Dragging photos onto a folder moves them there, and File > Move to New
  Folder makes the folder first. Delete sends them to the system's trash.
  In each case the photo's part of the ini, its albums, the names of the
  people in it and the original Picasa set aside for it go along. Picture >
  Hide keeps a photo out of sight until View > Hidden Pictures.
- Folders: Tools > Folder Manager has Picasa's three choices for each folder
  of the disk: Scan Once, Scan Always, and Remove. Watched folders are
  followed as they change, with no refresh; a folder scanned once is only
  looked at again by Folder > Refresh.
- Views: View > Folder View (also the buttons above the list) switches
  between the flat list and the tree, and sorts the flat list by creation
  date, recent changes, size or name. Folder > Sort By orders the photos.
  The slider beside the filters leaves out photos older than a date, and
  the search also looks through tags and the names of people. The three
  buttons beside "Filters" show only the starred, only the photos with
  faces, and only the movies, as Picasa's did.

What was found is remembered in an index, so the library is shown at once
on the next start (50,000 photos: well under a tenth of a second) and the
folders are looked through again behind it.

## Faces

Mosaic looks for faces in every photo of the library, as Picasa did, and
works out which of them look alike, on this computer alone: nothing is
sent anywhere, and nothing is fetched.

- The scan starts once the library has been read and goes on behind
  everything else, on a quarter of the processors (four at most), after
  whatever else is waiting for one. The status bar says how far it is, with
  a button to hold it and let it go on (also Tools > Pause Face Scan).
  Photos that come or change later are looked at as they do, and the photo
  you open is looked at first. Tools > Enable Face Detection switches it
  off and on; switched off, what was found before is still shown. A 12
  megapixel JPEG without faces takes about a twelfth of a second of one
  processor, as it did before faces were told apart. One with faces takes
  most of that again to be read a second time, larger, if they are small
  in it, and about a thirtieth of a second more for each face.
- A face found is listed in the People panel and framed on the picture like
  one of the ini that has no name. The filter of photos with faces counts
  them too. The search does not: it is about names.
- "Unnamed", at the end of the people on the left, shows the faces nobody
  has named, as Picasa did: those that look like one person's together,
  the largest groups first, each group with a field ("Add a name") that
  names all its faces at once; then the faces that are like no other, each
  with a field of its own. A double click on a face opens its photo. The
  two small buttons on a face of a group take it out of the group (it is
  somebody else's, and stays on its own) and ignore it.
- A person's page shows, under their photos, the faces that could be
  theirs ("Is this Maria?"), the likeliest first, each with a button to
  say that it is and one to say that it is not. Three rows of them are
  laid out at a time; as they are answered the next ones come up, and
  "Show More" lays out three rows more. The button that says yes to all
  at once is about the faces laid out and no other, and says how many
  they are ("Confirm These 12"); once more were asked for than the three
  rows, it asks first ("Name 37 faces as Maria?"). "Undo Confirm" beside
  it takes the last such yes back, until the app is closed: each face is
  in the ini as it was before, or out of it, and is asked about again.
  A face is asked about under one person only, the one it is most like.
  The same question is under the face in the People panel of its photo,
  and beside the field of its group under "Unnamed".
- Mosaic never names a face by itself. A name is written when you type it
  or say yes, and then as any name is: to the ini of the photo's folder.
  The faces just named are examples at once, and what is asked about the
  others follows. A no is kept for good, for that face and that person:
  the face is not asked about for them again, and is not named with its
  group when the group is given their name. A person renamed, or merged
  into another, takes what was said of their faces along; for one who is
  removed it is let go of, and their faces are faces of nobody again, to
  be grouped and asked about like the others.
- Tools > Name Tags has Picasa's two sliders: the suggestion threshold
  (how alike a face must be to a person's to be asked about, 40 at first)
  and the cluster threshold (how alike unnamed faces must be to be shown
  together, 50 at first), each from 30 to 80. Moving the second makes the
  groups again from nothing.
- Nothing found is written to a folder's ini. A face goes there when it
  gets a name, as Picasa wrote one: the rectangle, relative to the picture
  as the file stores it, and the contact. The rectangle is drawn around
  the head, as Picasa's were, not around the face alone as the detector
  gives it (see below). A face the ini already has, named
  or not, is not shown a second time when it is also found: two rectangles
  are of one face when each has the middle of the other inside it.
- What was found is kept in `faces.bin` in the cache directory, by the
  photo's path, size and time of change: for each photo the rectangle, the
  score and five points (eyes, nose, corners of the mouth) of each face,
  as the detector gave them, and in a record of its own what each face
  looks like, 128 numbers of a byte each.
  It is only added to while a scan runs, so a crash loses at most the
  photos of the last second, and a damaged file loses only what follows the
  damage. Deleting it costs another scan and nothing else. A file left by
  a version that only found faces is completed, without the faces being
  looked for again. What it keeps
  for photos that are gone is let go of when the folders have been looked
  through, unless their folder cannot be reached (a disk that is not
  plugged in), and not in a run with folders given on the command line.
- Which unnamed faces are shown together is kept in `groups.bin` beside
  it, so that the next start shows the same groups without comparing every
  face again; deleting it costs that comparison. The small pictures of the
  faces are kept with the thumbnails.
- What a face looks like is as personal as a fingerprint. It is in
  `faces.bin`, in the cache directory of this computer, and nowhere else:
  never in a photo, an ini, an export, or anything else that leaves the
  machine. Deleting the cache directory deletes all of it.
- What you ignored is kept in `ignored-faces.txt` in the configuration
  directory, a line for each photo, since it is your doing and cannot be
  found again: it holds whatever becomes of the cache. Nothing is ever
  taken off it but by "Stop ignoring": the line of a photo that was
  deleted stays, and counts again if a photo comes back under that name.
  What you said a face is not is in `refused-faces.txt` beside it, for the
  same reason: a line for each answer, with the face's rectangle, the
  person's name (none for a face taken out of its group) and the photo's
  path.
- A photo renamed or moved from Mosaic keeps what was found in it, what
  was ignored of that and what was said of its faces; so does one whose
  caption or tags are written. A
  photo that is saved with its edits, or changed by another program, is
  looked at again.

The detector is YuNet, by Shiqi Yu and others
([libfacedetection](https://github.com/ShiqiYu/libfacedetection)), in the
file the [OpenCV model zoo](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet)
publishes as `face_detection_yunet_2026may.onnx`: Copyright (c) 2020 Shiqi
Yu, under the MIT licence, whose text is in `crates/library/models/LICENSE`
beside the file and inside the program. It is built into the program
(230 KB) and run by [tract](https://github.com/sonos/tract). A photo is
shown to it shrunk to 640 pixels on its longer side, never enlarged; a find
counts from a score of 0.65, and from a face 6 of those pixels wide.

What tells faces apart is SFace, by Yaoyao Zhong and others ("SFace:
Sigmoid-Constrained Hypersphere Loss for Robust Face Recognition",
[zhongyy/SFace](https://github.com/zhongyy/SFace)), converted by Chengrui
Wang, in the file the [OpenCV model zoo](https://github.com/opencv/opencv_zoo/tree/main/models/face_recognition_sface)
publishes as `face_recognition_sface_2021dec.onnx`, unchanged: under the
Apache License 2.0, whose text is in `crates/library/models/LICENSE-SFace`
and inside the program. It is built into the program too (39 MB, fetched
when it is built: see Building) and run by tract. Each face is turned and
sized by its five points to the 112 pixels the network wants, as OpenCV's
`FaceRecognizerSF` does it (for the same pixels, what comes out has a
cosine of 0.99999 with what OpenCV says), except that a face much larger
than that is first made smaller by averaging: what is said of one face read
from a large and from a small picture then agrees better (0.985 against
0.965).
A face under 48 pixels wide in the detector's picture has the photo read
again, at up to 1920 pixels, and one that is still under 36 pixels wide is
not described: it is found, and can be named, but is never grouped or
asked about.

How alike two faces are is the cosine of their numbers, and a face is as
like a group as it is like its faces on average. An unnamed face joins the
group it is most like, if that is at least the cluster threshold, and two
groups that are that much alike become one; a group only ever grows, so
what is on the screen is not shuffled while a scan goes on. A person is
remembered as a few such groups of their named faces, the looks they had
over the years, and a group of unnamed faces is as like a person as it is
like the nearest of those.

The thresholds were chosen on 165 faces of 37 people from Wikimedia
Commons (public domain or CC0; mostly official portraits of American
politicians, several of each across up to fifty years). That is little,
and kinder than a family's photos: adults, facing the camera, in good
light. On them two photos of one person are 0.59 alike in the middle, and
under 0.15 for one pair in twenty (decades apart, mostly); two people are
under 0.30 for 99 pairs in a hundred, and 0.51 at most. At 50 no group
mixed two people, in any of six orders the faces were told in, and a
person came out as 1.7 groups on average. With a third of each person's
faces named and half of the people known to nobody, 95.5% of the questions
asked at 40 were right, and 86.5% of the faces that could be asked about
were (7 of 237 faces of strangers were asked about); at 45 every question
was right, and 82.4% were asked about. Remembering a person as one average
of all their faces asked about 84.1%, as right as often; as each face on
its own 88.8%, and was right 91% of the time. Faces made smaller are told
as well down to 44 pixels; at 20 pixels a fifth fewer are asked about.
Expect less of children, of faces turned away and of old prints, and move
the sliders.

To see what the detector finds in some photos, and how that compares with
the faces their ini has (nothing is written):

    cargo run --release -p mosaic-library --example faces -- /path/to/photos

## Looking at photos

Double-click a photo to open it.

- Zoom: the wheel zooms around the pointer, and dragging moves a picture
  larger than the view. The slider at the bottom right does the same, with
  buttons for the whole picture (Ctrl+0) and its actual size (1:1, Ctrl+1);
  Ctrl+= and Ctrl+- zoom in steps. A photo is shown whole from a picture
  of at most 2048 pixels a side; zoomed further in than that has pixels
  for, it is read again at full size, behind the window.
- Histogram: the button at the left above an open photo shows and hides
  Picasa's "Histogram & Camera Information" at the foot of the edit panel:
  how many pixels of the picture have each level of red, green and blue,
  as three shapes over each other, and under it the camera, its focal
  length (and the 35mm equivalent), the exposure time, the aperture and
  the ISO, as Picasa set them out. It is of the picture as it is shown,
  edits included, and follows each edit, a slider while it is dragged too.
  Whether it is shown is remembered.
- Full screen: View > Full Screen (F11) shows the open or selected photo
  alone on the screen. The arrow keys step, the wheel zooms, Esc leaves.
- Slideshow: View > Slideshow (Ctrl+4), or the play button beside the
  tray, starts from the open or selected photo and goes through
  its album or folder as listed, edits and filters included. Space pauses,
  the arrow keys step, Esc leaves. The buttons that come up when the
  pointer moves also set how long each photo stays (1 to 20 seconds),
  which is remembered.

## RAW files

The files cameras write of what their sensor saw, before making a picture
of it, are listed with the photos: Picasa's own list (CR2 and CRW, NEF and
NRW, ARW, SRF and SR2, DNG, ORF, RAF, RW2 and RAW, PEF, MRW, DCR and KDC,
3FR, X3F) and CR3, SRW, ERF, MEF, MOS, RWL and IIQ, which came after it.
They have thumbnails, the date they were taken and the way up the camera
was held; they open, zoom and play in slideshows, are starred, captioned,
put in albums, looked at for faces, moved, renamed, deleted, exported,
printed and used by the Create menu like any photo. One with a JPEG of the
same name beside it is one photo and the JPEG is another, as in Picasa.

- Where the picture comes from. Nearly every RAW file holds the picture
  the camera itself made, as a JPEG for its own screen. Mosaic shows that
  one wherever it has the pixels asked for: for the thumbnails and the
  face scan whenever it is at least 480 pixels on its longer side (the
  first digital cameras left one the size of a stamp), and for the open
  photo, a save, an export or a print
  when it is as large as the sensor's picture (within a tenth), which it
  is in the files of most Canon, Nikon, Pentax and Samsung cameras and in
  many DNGs. It looks exactly as the camera's own JPEG would, lens
  corrections included, and takes a few hundredths of a second to read.
- Where it has not the pixels (many Sony, Panasonic, Olympus and Fuji
  cameras keep a picture of about two megapixels; a telephone's DNG often
  keeps none), the sensor's data is developed, by
  [rawler](https://crates.io/crates/rawler): two or three tenths of a
  second for the 3 to 8 megapixel files it was tried on, and more in
  proportion for larger ones. The result is then
  given the tones and colours of the camera's small picture (each of red,
  green and blue gets the curve that makes its values as often dark and as
  often light as they are there) and cut to its shape, so that a photo
  does not change its look, or its edges, between its thumbnail and its
  full size.
- What to expect of a developed picture: the camera's brightness, contrast
  and colour as a whole, since they are taken from its own picture. Not
  what a camera does in places: no correction of the lens (distortion and
  dark corners stay, which matters most for small cameras with zooms), no
  noise reduction, plainer sharpening, and highlights the camera recovered
  may be burnt out. A file with no picture of the camera's is developed
  plainly, and comes out darker and flatter than a camera would show it.
  A camera too new for rawler is shown from its own picture only.
- Edits are recorded in the ini like any photo's and drawn on the picture
  above. File > Save cannot write them into the RAW file: it writes the
  picture with its edits as a JPEG beside it, under the same name
  (`IMG_0001.jpg`, or `IMG_0001-1.jpg` if that is taken), with the date it
  was taken and its caption, and says so. The RAW file, its edit list and
  its place stay as they were. An export always writes a JPEG.

To see what is found in some RAW files, where each picture would come from
and how long it takes (nothing is written beside them):

    cargo run --release -p mosaic-library --example raw -- /some/dir FILE...

## Movies

Videos (AVI, MPG, WMV, ASF, MOV, MP4, M4V, 3GP, MKV, MTS, WebM) are listed
among the photos, each with a small film in the corner of its thumbnail,
and are starred, captioned, put in albums, hidden, moved, renamed and
deleted like photos. A video is dated by what its file says (MOV, MP4, 3GP
and AVI are read for it, with their length and size), or else by when the
file last changed.

- Double-click one, or press Enter on it, to play it. Mosaic does not play
  videos itself: it hands the file to the player your system has for it,
  which has the sound, and the status bar says so. If the system has
  nothing to open it with, or what it has fails, the status bar says that
  instead.
- A video opens in Mosaic like a photo from its menu (right click, View
  and Edit), and with the arrows or the filmstrip from the photo beside
  it. There it is one picture at a time. Under the picture is a bar with
  Play (also the space bar), which again hands it to the system's player;
  the place in the video, which is dragged to choose the picture shown;
  and the time. At its right are Picasa's Start and End, which mark the
  ends of a clip at the picture shown. On the left, where a photo has its
  edits, are Take Snapshot (the picture shown is written, whole, as a
  JPEG into `Captured Videos`), Export Clip (the part between Start and
  End is written into `Exported Videos`, as a video of the same kind, not
  coded again) and Reset Start and End. Both folders are in `Mosaic` in
  your Pictures folder and join the library, as Picasa's were under
  Projects.
- A slideshow leaves videos out, as everything else that shows pictures
  does: it goes from the photo before one to the photo after it, and one
  begun at a video begins with the next photo. Full screen (F11) on a
  video does nothing but say so.
- Mosaic has nothing in it that reads video: the pictures (the thumbnail,
  the one shown, a snapshot) and the clips come from the program
  `ffmpeg`, if it is installed and on the PATH, the same that writes the
  Movie Maker's movies. On a computer without it a video is still played,
  since that needs only the system's player, and the library works as
  before: a video has a plain dark thumbnail with its mark, and opened in
  Mosaic it has no picture, says why, and has Play. This is said once, in
  a dialog, the first time there is a video and no ffmpeg.
- No edit applies to a video, as in Picasa, and nothing looks for faces in
  one. Whatever draws pictures leaves videos out and says so: Print, the
  contact sheet, Picture Collage, the Movie Maker, Export as HTML Page,
  Make a Poster and Set as Desktop. Export copies a video as it is. Add to
  Screensaver puts it in the album and not in the folder of copies.

## Exporting and printing

Both work on the photos in the tray (those selected and those held, see
Organising), as they look with their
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
  original. A RAW file is always written as a JPEG, and a video is always
  copied as it is. A file already there is never replaced: the new one gets a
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

## Creating

The Create menu, between Picture and Tools as in Picasa, works on the
photos in the tray, as they look with their edits; Set as Desktop and Make
a Poster on the one selected or open. It leaves
the photos and the ini as they are, except that Add to Screensaver makes
an album, as it did in Picasa. Photos with edits Mosaic cannot draw are
left out, and said to be. What is made goes to folders in `Mosaic` in your
Pictures folder, as Picasa's went to `Picasa` there: `Collages`, `Movies`,
`HTML Exports` and `Screensaver`. Nothing is sent anywhere, and nothing is
fetched.

- Set as Desktop asks, then makes the photo the background of the desktop.
  A copy of it with its edits (3840 pixels on the longer side at most) is
  kept for that in `desktop` in the configuration directory. The copy that
  was there is cleared away only once the desktop has taken the new one;
  if the desktop refuses, the new copy goes instead and the old one stays.
  How the desktop is told depends on the system. On Windows the system is
  asked itself. On macOS System Events is, through `osascript`, for every
  desktop. On Linux each desktop has its own program: `gsettings` for GNOME
  (and Unity, Budgie and Pantheon), Cinnamon and MATE,
  `plasma-apply-wallpaperimage` for KDE Plasma, `xfconf-query` for Xfce,
  `pcmanfm-qt` and `pcmanfm` for LXQt and LXDE, `swaymsg` for sway, and
  under X `feh` for anything else, if it is installed. On a desktop that is
  none of these, Mosaic says where the picture is, for you to set it from
  the system's settings; the copy before it is kept too, since it may be
  the one you set the last time, and older ones are cleared away.
- Make a Poster has Picasa's dialog: the poster size (200% to 1000%), the
  paper size (4 × 6 or 8.5 × 11) and Overlap tiles. The photo is cut into
  sheets of the paper's shape, each written beside it as a new JPEG
  (`name_poster_1_1.jpg` is the first of the first row), to be printed one
  to a sheet and put together. At 200% the poster is two sheets across and
  two down, and so on; sheets the photo does not reach are not made. With
  Overlap tiles a sixteenth of each sheet is on its neighbour too.
- Picture Collage opens Picasa's collage screen. The Settings tab has the
  six kinds (Picture Pile, Mosaic, Frame Mosaic, Grid, Contact Sheet,
  Multiple Exposure), Grid Spacing, Picture Borders (none, white,
  polaroid), the background (a colour, or one of the photos), the Page
  Format with Current Display among its shapes, landscape or portrait,
  Draw Shadows and Show Captions. On the right is the collage as it will
  be made. A picture pile starts with every photo whole on the page, the
  fewer there are the larger, and Scramble Collage scatters them so again.
  In a picture pile a photo is dragged where it should go, and the handle
  beside the selected one turns and sizes it; in the other kinds a photo
  dragged onto another trades places with it. The buttons above are
  Shuffle Pictures, Scramble Collage, Bring to Top, Send to Bottom, Set as
  Frame Center, Set as Background and Remove (also the Delete key: the
  photo goes back to the clips, nothing is deleted). The Clips tab lists
  the photos to use, with a plus to put the picked ones on the collage, a
  cross to drop them, and Get More, which shows the library to select in
  and a Back to Collage button in the tray. Create Collage writes
  `collage.jpg` (then `collage-1.jpg`…) into `Collages`, 3000 pixels on
  its longer side, or the screen's own size for Current Display; the
  folder joins the library if it is not in it, and the collage is shown
  there. Desktop Background does the same and sets it as the desktop's.
  Close, and the Escape key, leave the screen: at once if nothing was done
  there, and after asking if something was, since nothing is kept of a
  collage that is not created.
- Add to Screensaver adds the photos to the album "Screensaver", which is
  made if there is none of that name. Mosaic has no screensaver of its own
  and no system can be handed an album, so it also keeps copies of the
  album's photos, with their edits, in `Screensaver`: choose that folder in
  the settings of your system's screensaver. The copies are brought up to
  date each time photos are added; what else is in the folder is left
  alone.
- Movie > From Selection opens Picasa's Movie Maker. The Movie tab has the
  audio track (Load, and whether the audio is cut off, the photos are made
  to fill it, or shown again until it ends), the Transition Style (Cut,
  Dissolve, Pan and Zoom, Wipe, Circle, Rectangle), Slide Duration,
  Overlap, Dimensions (320 × 240 to 1080p), Show Captions and Full frame
  photo crop. The Slide tab has the text of the slide shown, its font,
  size, style, colours and where it goes; text too long for the frame is
  broken into lines, and made smaller if the lines are too many or a word
  too long, so that all of it is shown with a margin around it. The Clips
  tab is as in the collage. Under the slide are Play, "Add a new text
  slide" and the cross that removes a slide, then the film strip, where
  slides are dragged into another order. A movie begins with a slide that
  says what it is of and from when. Create Movie writes an MP4 into
  `Movies`; the folder joins the library, and the movie is shown there
  like any other video. Close and Escape ask first, as in the collage, if anything was
  done to the movie.

  Mosaic draws every frame itself but has nothing in it that writes video:
  that is left to the program `ffmpeg`, if it is installed and on the
  PATH. Without it the movie can be put together and played in the Movie
  Maker, and Create Movie says what is missing. The status bar says how far
  the writing is, with a button to stop it.
- Folder > Export as HTML Page, where Picasa had it, exports the album or
  folder being looked at in Picasa's two steps: the picture size (320, 640,
  800 or 1024 pixels, or the original), the page's title and the folder;
  then the template (two pages or one, on grey, black or white, or "XML
  code"). It writes a new folder with `index.html`, the photos in `images`
  and small pictures of them in `thumbnails`, and with two pages a
  `target0.html`… for each photo. The pages use nothing from the network.
  Every picture is one a browser shows: a JPEG, PNG, GIF or WebP that is
  neither edited nor made smaller is copied as it is, and any other photo
  is written as a JPEG. The small pictures are all JPEGs. A file ends in
  what it holds, whatever the photo's name said, and two photos of one
  name (`a.png` and `a.jpg`) become `a` and `a-1`, each with the small
  picture of the same name.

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
- What tells faces apart is not Picasa's, so neither are the groups nor
  the suggestions: faces Picasa put together may be apart here, and the
  other way round. The two thresholds have Picasa's names and not its
  scale: they are the cosine described under Faces, times a hundred.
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
  desktops listed under Creating are known; on the others the picture is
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
- A RAW file's picture is the camera's own where that is large enough, and
  otherwise one developed here and matched to it (see RAW files). Picasa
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
  of a video is not known: what it says here is described under
  Organising. The list of edits under the properties was never in
  Picasa's panel; it was Mosaic's own "Properties" tab of the edit panel
  before there was this one. The tags and the people of a photo, which
  that tab also listed, are in their own panels.
- Alt+Enter shows and hides the panel, as in Picasa, but not while a
  field or a menu has the keys: the panel would take the place of the one
  being typed in.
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
- A RAW file's properties are read from the file itself where it is a
  TIFF (most are, Olympus's and Panasonic's under a number of their own),
  from the camera's own picture inside it for Fuji's, and from the boxes
  Canon's CR3 keeps them in, without what GPS gave. Only Adobe's DNG and
  Canon's boxes were tried, and on files made up for the tests, not on a
  camera's.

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

To make copies of the ini files of a real library that say nothing of
anybody (names, addresses, ids, file and folder names are replaced by
stand-ins of the same shape, the rest is kept byte for byte):

    cargo run -p picasa-format --example sanitise -- /path/to/inis /path/to/out

Its summary lists what it replaced without knowing what it was: look at
that, and at the output, before sharing it. The files in
`crates/picasa-format/tests/fixtures/library` were made this way: 31 of the
1,308 of one library, chosen so that every key, filter and form of line
found in it is in one of them.

The tests that need a real library are left out of a plain `cargo test`.
To run them (`MOSAIC_SAMPLES` holds `ini`, `test` and `test_export`,
`MOSAIC_SAMPLES_TREE` is a photo tree):

    MOSAIC_SAMPLES=/path/to/samples MOSAIC_SAMPLES_TREE=/path/to/photos cargo test --workspace -- --ignored

To build every thumbnail and see how long it takes (writes only to the
cache directory, never to the photo tree):

    cargo run --release -p mosaic-library --example thumbs -- /path/to/photos /path/to/cache
