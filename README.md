# Mosaic

A photo organiser for Windows, macOS and Linux that opens a library
previously managed by Picasa and keeps working with it: the stars, edits,
crops, albums, captions and people Picasa recorded are shown as they were,
and what you do in Mosaic is written the way Picasa wrote it.

![The library: folders, albums and people on the left, thumbnails, and the Photo Tray at the bottom](docs/screenshot.png)

## Installing

Every [release](https://github.com/acrilique/mosaic/releases) has:

- Windows: an installer (`.msi`). It is not signed, so Windows warns of it.
- macOS: a disk image (`.dmg`), `aarch64` for Apple's processors and `x64`
  for Intel's, signed and notarised.
- Linux: an AppImage, which is made executable and run from wherever it is
  kept.

An installed copy asks GitHub, when it starts, whether a newer release is
out, and installs nothing unless told to. Tools > Check for Updates at
Startup turns the asking off.

The pictures of videos and the Movie Maker need [ffmpeg](https://ffmpeg.org)
installed and on the PATH; everything else works without it.

## What it does

- Shows the folders you choose and follows them as they change, with
  Picasa's albums, stars, captions, tags and hidden photos.
- Draws the edits Picasa recorded and makes new ones in the same form:
  crop, straighten, fill light, tuning and twelve effects, with undo that
  survives a restart.
- Finds faces, groups the ones that look alike and suggests who they are,
  and names them as Picasa did.
- Reads the RAW files of cameras, and lists videos among the photos.
- Renames, moves and deletes photos along with everything recorded of them.
- Exports, prints, and makes collages, posters, movies and web pages.
- Has Picasa's Photo Tray, slideshow, histogram and Properties panel.

How each of these works is in the [manual](docs/manual.md), and what
differs from Picasa in [How close Mosaic is to Picasa](docs/picasa-differences.md).

## What it touches

- Stars, edits, albums and names go to each folder's `.picasa.ini`. A photo
  itself is only modified by File > Save, by a caption or a tag, and by
  moving, renaming or deleting it. RAW files and videos are never written
  into.
- Faces are looked for and told apart on your computer. What a face looks
  like is kept in the cache directory and nowhere else, and Mosaic never
  names a face by itself.
- The check for a newer release is the only thing Mosaic asks of the
  network: one request for a small file, which says nothing of the computer
  or the library.

## Building

    cargo build --release -p mosaic
    cargo run --release -p mosaic                    # the folders added with "Add Folder…"
    cargo run --release -p mosaic -- /path/to/photos # just this folder, nothing remembered

The first build fetches the network that tells faces apart (39 MB) and
checks its SHA-256. Building without a connection, without the LGPL code
that develops RAW files, making a release, the tests and translating are
in [Developing Mosaic](docs/development.md).

## Licence

Mosaic is free software under the [GNU General Public License, version
3](LICENSE).

It includes the face detector YuNet, by Shiqi Yu and others (MIT), and the
face recogniser SFace, by Yaoyao Zhong and others (Apache 2.0), both as
published by the OpenCV model zoo; see [Faces](docs/faces.md).
