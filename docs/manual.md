# Using Mosaic

Mosaic is laid out like Picasa, and most of it is found by looking: the
folders, albums and people on the left, the thumbnails in the middle, the
Photo Tray and its buttons at the bottom. This page is about what is not on
the screen: what each thing acts on, what it writes, and where.

On a Mac the keys written here with Ctrl are with Command, as the clicks
are.

## What is written, and where

- Stars, turns, edits, hiding, albums and the names of people go to the
  folder's `.picasa.ini`, as in Picasa.
- A photo itself is only modified by File > Save, by a caption or a tag,
  and by moving, renaming or deleting it. A RAW file and a video are never
  written into, by anything.
- The cache directory (`~/.cache/mosaic` on Linux) has the thumbnails, the
  index of the library, the faces found and the pages of the last print.
  Deleting it costs time and nothing else.
- The configuration directory (`~/.config/mosaic`) has the folders shown,
  the settings, the lists of albums and of people, the faces you ignored
  and what you said a face is not.
- `Mosaic` in your Pictures folder gets what the Create menu makes, the
  exports until you choose another place, and the pictures and clips taken
  out of videos.

## Folders

`mosaic /path/to/photos` shows that folder alone and remembers nothing.
Started without a path, Mosaic shows the folders added with Add Folder… and
in Tools > Folder Manager, which has Picasa's three choices for each folder
of the disk: Scan Once, Scan Always, and Remove. A folder scanned always is
followed as it changes; one scanned once is only looked at again by Folder
> Refresh.

What was found is kept in an index, so the library is shown at once on the
next start and the folders are looked through again behind it.

## The Photo Tray

The tray, at the bottom left, shows the selected photos. Hold (the green
pin, Ctrl+H) keeps them there while you select in another folder, album or
search, so that photos from several places are gathered and used together.
Photos dragged into the tray are held too. Clear takes out the photos
clicked in the tray, or all of them, after asking if any is held. What is
held is not kept when Mosaic is closed.

- The whole tray, held photos included, is taken by: the star and the
  turns, albums, tags, Batch Edit, Copy and Paste All Effects, Undo and
  Redo, Save and Revert, Rename, Move to New Folder and a drag onto a
  folder or an album, Export, Print, and Picture Collage, Movie and Add to
  Screensaver.
- Only the photos selected where you are looking are taken by: Delete,
  Remove from Album, Hide and Unhide, View and Edit, and the slideshow. Set
  as Desktop and Make a Poster are about one photo.
- With a photo open, the tray shows it beside what is held. A star, a turn,
  an edit, a caption or a tag is then the open photo's alone; albums,
  Export, Print and the Create menu still take the tray.
- A held photo that is renamed or moved stays held. One that is deleted or
  hidden, or whose folder leaves the library, leaves the tray.

## Albums, captions and tags

- File > New Album (Ctrl+N) makes an album of the photos in the tray. In an
  album, Delete takes photos out of it and deletes nothing. An album is
  written, like Picasa's, to the ini of every folder holding one of its
  photos; Mosaic also keeps its own list, so that an empty album still
  exists.
- The line under an open photo is its caption, and View > Tags (Ctrl+T)
  shows the tags of the tray. Both are written into a JPEG as IPTC, where
  Picasa put them. Other formats, RAW files and videos among them, get
  their caption in the ini and cannot be tagged.
- The search looks through file names, captions, tags and the names of
  people.

## Files

- File > Rename (F2) renames one photo, or numbers several (`Name`,
  `Name-1`, `Name-2`…) across their folders, optionally with the date and
  the size in pixels.
- Dragging photos onto a folder moves them there. Delete sends them to the
  system's trash.
- In each case the photo's part of the ini, its albums, the names of the
  people in it and the original Picasa set aside for it go along.
- Picture > Hide keeps a photo out of sight until View > Hidden Pictures.

## People

View > People shows the faces of the open photo: those the ini has and
those Mosaic found. Typing a name in a face's field names it. The X beside
a named face takes the name off; the X of a face of nobody ignores it, and
it is then listed under "Ignored" at the end of the panel, with a button to
have it back. "Add a person manually" lets a box be dragged around a face
that was not found.

In the list on the left, a right click on a person renames them or removes
them, which takes the name off their faces. Renaming to the name of
somebody else merges the two, after asking.

A name is written as Picasa wrote one: the face's rectangle and a contact
id in the ini of the photo's folder. Naming, renaming and removing people
cannot be undone with Ctrl+Z, which is about edits.

## Faces

Mosaic looks for faces in every photo of the library and works out which
of them look alike, on this computer alone: nothing is sent anywhere.

- The scan starts once every photo has been read for its date, caption and
  tags, which on a large library takes a while the first time; the status
  bar says how far that is. The scan then runs behind everything else, on a
  quarter of the processors. The status bar says how far it is, with a
  button to pause it. Tools > Enable Face Detection switches it off;
  what was found before is still shown.
- "Unnamed", at the end of the people on the left, shows the faces nobody
  has named: those that look like one person's together, each group with a
  field that names all its faces at once, then the faces that are like no
  other. The two small buttons on a face of a group take it out of the
  group and ignore it.
- To ignore many at once, pick them as you would photos: a click, Ctrl or
  Shift and a click, Ctrl+A for all of them, Escape for none. Then press
  Delete, or the button in the status bar. A group has a button that ignores
  all of it. Both ask first.
- A person's page shows, under their photos, the faces that could be theirs
  ("Is this Maria?"), the likeliest first, each with a yes and a no. The
  button that says yes to all is about the faces laid out and no other, and
  "Undo Confirm" takes the last such yes back until the app is closed. The
  same question is under the face in the People panel of its photo.
- Mosaic never names a face by itself. A name is written when you type it
  or say yes. A no is kept for good, for that face and that person.
- Tools > Name Tags has Picasa's two sliders: how alike a face must be to a
  person's to be asked about (40 at first), and how alike unnamed faces
  must be to be shown together (50 at first). If the groups mix people,
  raise the second; if one person is spread over many groups, lower it.
- What a face looks like is as personal as a fingerprint. It is kept in the
  cache directory of this computer and nowhere else: never in a photo, an
  ini or an export.

What does the looking, what is kept in which file, and how the thresholds
were chosen is in [Faces](faces.md).

## Looking at photos

Double-click a photo to open it.

- The wheel zooms around the pointer, and dragging moves a picture larger
  than the view. Ctrl+0 shows the whole picture and Ctrl+1 its actual size;
  Ctrl+= and Ctrl+- zoom in steps.
- The button at the left above an open photo shows Picasa's histogram and
  camera information at the foot of the edit panel. It is of the picture as
  it is shown, edits included.
- View > Show Faces frames the faces on the picture, each with its name.
- View > Full Screen (F11) shows the photo alone. The arrow keys step, Esc
  leaves.
- View > Slideshow (Ctrl+4) starts from the open or selected photo and goes
  through its album or folder. Space pauses, the arrow keys step, Esc
  leaves. How long each photo stays (1 to 20 seconds) is set with the
  buttons that come up when the pointer moves.

## Properties

View > Properties (Alt+Enter) shows where the file is, its size and
dimensions, and what the camera recorded in it, in Picasa's order and
written as Picasa wrote it. Under them are the edits the ini has for the
photo, with those Mosaic cannot draw marked. With several photos selected
the panel says how many they are, their folder if they share one and what
they take on the disk; with none, the same of the album or folder being
looked at.

## Editing

The panel on the left of an open photo has Picasa's tabs:

- Basic Fixes: Crop, Straighten, I'm Feeling Lucky, Text and Fill Light.
- Tuning: Fill Light, Highlights, Shadows, Color Temperature and the Neutral
  Color Picker.
- Effects: Sharpen, Sepia, B&W, Warmify, Film Grain, Tint, Saturation, Soft
  Focus, Glow, Filtered B&W, Focal B&W and Graduated Tint.

Every edit is added to the photo's `filters=` list in the ini, in Picasa's
own form, so Picasa shows the same edits and Mosaic shows Picasa's. The
file is not touched. Undo (Ctrl+Z) takes the last edit off the list and
keeps it in `redo=`, as Picasa does, so Redo (Ctrl+Y) still works after a
restart.

File > Save (Ctrl+S) writes the edits into the photo and moves the
untouched file to the folder's `.picasaoriginals`. File > Revert brings the
original back; Undo Save also makes the edits unsaved edits again.

Photos with edits Mosaic cannot draw (Picasa's Auto Contrast, Auto Color
and its later effects) say so under Properties, are not saved over, and are
left out of exports and of what the Create menu makes.

## RAW files

The RAW files of cameras are listed with the photos: CR2, CRW, CR3, NEF,
NRW, ARW, SRF, SR2, SRW, DNG, ORF, RAF, RW2, RAW, PEF, MRW, DCR, KDC, ERF,
MEF, MOS, RWL, IIQ, 3FR and X3F. They are used like any photo. One with a
JPEG of the same name beside it is one photo and the JPEG is another, as in
Picasa.

- Nearly every RAW file holds the picture the camera itself made of it.
  Mosaic shows that one wherever it is large enough: it looks exactly as
  the camera's own JPEG would, lens corrections included.
- Where it is too small (many Sony, Panasonic, Olympus and Fuji cameras
  keep one of about two megapixels; a telephone's DNG often keeps none),
  the sensor's data is developed and given the tones and colours of the
  camera's small picture. Expect the camera's brightness and colour as a
  whole, but no correction of the lens, no noise reduction, and highlights
  that may be burnt out. A file with no picture of the camera's comes out
  darker and flatter than a camera would show it.
- File > Save cannot write edits into a RAW file: it writes the picture
  with its edits as a JPEG beside it (`IMG_0001.jpg`, or `IMG_0001-1.jpg`
  if that is taken) and leaves the RAW file as it was. An export always
  writes a JPEG.

## Videos

Videos (AVI, MPG, WMV, ASF, MOV, MP4, M4V, 3GP, MKV, MTS, WebM) are listed
among the photos and are starred, captioned, put in albums, hidden, moved,
renamed and deleted like them.

- Mosaic does not play videos itself. A double click, or Enter, hands the
  file to the player your system has for it.
- View and Edit, in the menu of a right click, opens a video in Mosaic one
  picture at a time, with a bar to choose the picture. Start and End mark
  the ends of a clip. Take Snapshot writes the picture shown as a JPEG
  into `Captured Videos`; Export Clip writes the part between Start and End
  into `Exported Videos`, not coded again. Both folders are in `Mosaic` in
  your Pictures folder and join the library.
- The thumbnails, the pictures and the clips come from the program
  `ffmpeg`, if it is installed and on the PATH. Without it a video is still
  listed and played, with a plain dark thumbnail and no picture.
- No edit applies to a video, and nothing looks for faces in one. Slideshows
  and whatever draws pictures (Print, the collage, the Movie Maker, Export
  as HTML Page, Make a Poster, Set as Desktop) leave videos out and say so.
  Export copies a video as it is.

## Exporting and printing

Both take the photos in the tray, as they look with their edits, and leave
the photos and the ini as they are.

- File > Export Picture to Folder (Ctrl+Shift+S) writes copies into a new
  folder, in `Mosaic/Exports` in your Pictures folder until you choose
  another place. They can be made smaller, written at another JPEG quality
  and given a line of text as a watermark. A photo for which none of that
  changes anything is copied byte for byte; any other is written as a JPEG
  with the EXIF, the caption and the tags of the original. A file already
  there is never replaced: the new one gets a number.
- File > Print (Ctrl+P) lays the photos out on A4 or Letter paper at
  Picasa's sizes (Wallet, 3.5 × 5, 4 × 6, 5 × 7, 8 × 10, Full Page), and
  Folder > Print Contact Sheet does the whole album or folder, thirty to a
  sheet. The sheets are written as a PDF. On Linux and macOS it can be sent
  straight to a printer the system knows; otherwise, and always on Windows,
  "Open as a PDF" opens it in your PDF viewer. Print it from there at
  actual size (100%, not "fit to page"), or the 4 × 6 will not be 4 × 6.

## Creating

The Create menu takes the photos in the tray, as they look with their
edits. What it makes goes to folders in `Mosaic` in your Pictures folder:
`Collages`, `Movies`, `HTML Exports` and `Screensaver`.

- Set as Desktop makes the open or selected photo the background of the
  desktop. On Linux this is done through the desktop's own program:
  `gsettings` for GNOME (and Unity, Budgie and Pantheon), Cinnamon and
  MATE, `plasma-apply-wallpaperimage` for KDE Plasma, `xfconf-query` for
  Xfce, `pcmanfm-qt` and `pcmanfm` for LXQt and LXDE, `swaymsg` for sway,
  and under X `feh` for anything else. On any other desktop Mosaic says
  where the picture is, for you to set it from the system's settings.
- Make a Poster cuts the photo into sheets of 4 × 6 or 8.5 × 11, written
  beside it as new JPEGs (`name_poster_1_1.jpg` is the first of the first
  row), to be printed one to a sheet and put together. At 200% the poster
  is two sheets across and two down.
- Picture Collage opens Picasa's collage screen, with its six kinds
  (Picture Pile, Mosaic, Frame Mosaic, Grid, Contact Sheet, Multiple
  Exposure). In a picture pile a photo is dragged where it should go, and
  the handle beside the selected one turns and sizes it; in the other kinds
  a photo dragged onto another trades places with it. Create Collage writes
  `collage.jpg` into `Collages`. Nothing is kept of a collage that is not
  created.
- Add to Screensaver adds the photos to the album "Screensaver" and keeps
  copies of that album's photos in `Screensaver`. Mosaic has no screensaver
  of its own: choose that folder in the settings of your system's.
- Movie > From Selection opens Picasa's Movie Maker: an audio track,
  transitions, text slides, and a film strip where slides are dragged into
  another order. Create Movie writes an MP4 into `Movies`, which needs
  `ffmpeg` installed and on the PATH; without it the movie can still be put
  together and played in the Movie Maker.
- Folder > Export as HTML Page writes the album or folder being looked at
  as a folder with `index.html`, the photos in `images` and small pictures
  of them in `thumbnails`. The pages use nothing from the network.
