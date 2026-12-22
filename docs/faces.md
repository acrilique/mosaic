# Faces

Mosaic looks for faces in every photo of the library, as Picasa did, and
works out which of them look alike, on this computer alone: nothing is
sent anywhere, and nothing is fetched.

How the scan, the groups and the suggestions are used is in the
[manual](manual.md#faces); what differs from Picasa is in
[How close Mosaic is to Picasa](picasa-differences.md#faces). This page is
about what is kept, what does the looking, and how well it does it.

## What is kept, and where

- Nothing found is written to a folder's ini. A face goes there when it
  gets a name, as Picasa wrote one: the rectangle, relative to the picture
  as the file stores it, and the contact. The rectangle is drawn around
  the head, as Picasa's were, not around the face alone as the detector
  gives it (see [the differences](picasa-differences.md#faces)). A face
  the ini already has, named or not, is not shown a second time when it is
  also found: two rectangles are of one face when each has the middle of
  the other inside it.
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

## The models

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
when it is built: see [Building](development.md#building)) and run by tract. Each face is turned and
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

A 12 megapixel JPEG without faces takes about a twelfth of a second of one
processor. One with faces takes most of that again to be read a second
time, larger, if they are small in it, and about a thirtieth of a second
more for each face.

## How faces are compared

How alike two faces are is the cosine of their numbers, and a face is as
like a group as it is like its faces on average. An unnamed face joins the
group it is most like, if that is at least the cluster threshold, and two
groups that are that much alike become one; a group only ever grows, so
what is on the screen is not shuffled while a scan goes on. A person is
remembered as a few such groups of their named faces, the looks they had
over the years, and a group of unnamed faces is as like a person as it is
like the nearest of those.

## How the thresholds were chosen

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
