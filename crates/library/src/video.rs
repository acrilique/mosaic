//! Videos among the photos.
//!
//! When a video was made, how long it is and how large is read here from
//! the two kinds of file cameras and telephones write (`QuickTime` and MP4,
//! and AVI), so that a library with videos is listed, dated and sorted on
//! any computer. Looking at one is another matter: nothing in this crate
//! decodes video. A picture out of one, or a part of one cut out, is
//! left to the program `ffmpeg` if it is installed, behind [`Tools`], as
//! writing a movie is in [`crate::movie`]; playing one is left to the
//! system's player, which has its sound ([`crate::open`]).

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{DateTime, Local, NaiveDateTime};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;

use crate::metadata::Metadata;

/// Extensions (lowercase) of the videos Picasa listed, and of what
/// cameras have written since.
pub const VIDEO_EXTENSIONS: [&str; 14] = [
    "avi", "mpg", "mpeg", "wmv", "asf", "mov", "mp4", "m4v", "3gp", "3g2", "mkv", "mts", "m2ts",
    "webm",
];

/// Seconds from the start of 1904, which `QuickTime` counts from, to 1970.
const QUICKTIME_EPOCH: i64 = 2_082_844_800;
/// More than any index of a video's contents takes.
const LARGEST_INDEX: u64 = 64 * 1024 * 1024;
/// How much of an AVI is read: its header comes first.
const AVI_HEAD: u64 = 256 * 1024;

#[must_use]
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// What a video's file says of it, as far as it can be read here.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Facts {
    /// When it was made, in this computer's time.
    pub taken: Option<NaiveDateTime>,
    pub seconds: Option<f32>,
    /// As it is shown: a video held upright is taller than wide.
    pub size: Option<(u32, u32)>,
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*data.get(at..)?.first_chunk::<4>()?))
}

fn be64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(*data.get(at..)?.first_chunk::<8>()?))
}

fn le32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk::<4>()?))
}

/// The boxes a `QuickTime` or MP4 structure is made of, one after the
/// other: each with its four-letter name.
fn boxes(mut data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = be32(data, 0)? as usize;
        let name = *data.get(4..)?.first_chunk::<4>()?;
        let (start, size) = match size {
            0 => (8, data.len()),
            1 => (16, usize::try_from(be64(data, 8)?).ok()?),
            size => (8, size),
        };
        let body = data.get(start..size)?;
        data = &data[size..];
        Some((name, body))
    })
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a length in seconds"
)]
fn read_movie_header(body: &[u8], facts: &mut Facts) -> Option<()> {
    let (made, scale, length) = if *body.first()? == 1 {
        (be64(body, 4)?, be32(body, 20)?, be64(body, 24)?)
    } else {
        (
            u64::from(be32(body, 4)?),
            be32(body, 12)?,
            u64::from(be32(body, 16)?),
        )
    };
    if scale > 0 && length > 0 {
        facts.seconds = Some((length as f64 / f64::from(scale)) as f32);
    }
    // Written as zero by what has no clock.
    let since_1970 = i64::try_from(made).ok()? - QUICKTIME_EPOCH;
    if made > 0 && since_1970 > 0 {
        let moment = DateTime::from_timestamp(since_1970, 0)?;
        facts.taken = Some(moment.with_timezone(&Local).naive_local());
    }
    Some(())
}

/// The size a track is shown at, if it is one of pictures.
fn read_track_header(body: &[u8]) -> Option<(u32, u32)> {
    let matrix = if *body.first()? == 1 { 52 } else { 40 };
    // Sixteen bits of whole pixels, then sixteen of parts of one.
    let width = be32(body, matrix + 36)? >> 16;
    let height = be32(body, matrix + 40)? >> 16;
    if width == 0 || height == 0 {
        return None;
    }
    // A telephone held upright records lying down, and says to turn it.
    let turned = be32(body, matrix)? == 0 && be32(body, matrix + 4)? != 0;
    Some(if turned {
        (height, width)
    } else {
        (width, height)
    })
}

fn read_quicktime(file: &mut std::fs::File, length: u64) -> io::Result<Option<Facts>> {
    let mut at = 0u64;
    let mut first = true;
    while at + 8 <= length {
        let mut head = [0u8; 16];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head[..8])?;
        let name = [head[4], head[5], head[6], head[7]];
        let known = [
            b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"pnot",
        ];
        if first && !known.contains(&&name) {
            return Ok(None);
        }
        first = false;
        let (start, size) = match be32(&head, 0).unwrap_or(0) {
            0 => (8, length - at),
            1 => {
                file.read_exact(&mut head[8..])?;
                (16, be64(&head, 8).unwrap_or(0))
            }
            size => (8, u64::from(size)),
        };
        if size < start {
            break;
        }
        if &name == b"moov" {
            if size > LARGEST_INDEX {
                break;
            }
            let mut index = vec![0u8; usize::try_from(size - start).unwrap_or(0)];
            file.read_exact(&mut index)?;
            let mut facts = Facts::default();
            for (name, body) in boxes(&index) {
                match &name {
                    b"mvhd" => drop(read_movie_header(body, &mut facts)),
                    b"trak" => {
                        let header = boxes(body).find(|(name, _)| name == b"tkhd");
                        let size = header.and_then(|(_, body)| read_track_header(body));
                        facts.size = facts.size.or(size);
                    }
                    _ => {}
                }
            }
            return Ok(Some(facts));
        }
        at += size;
    }
    Ok(Some(Facts::default()))
}

/// The date an AVI carries, which cameras have written in several ways.
fn avi_date(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    [
        "%a %b %d %H:%M:%S %Y",
        "%Y:%m:%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y/%m/%d %H:%M:%S",
    ]
    .iter()
    .find_map(|form| NaiveDateTime::parse_from_str(text, form).ok())
}

fn find(data: &[u8], name: [u8; 4]) -> Option<usize> {
    data.windows(4).position(|window| window == name)
}

#[expect(clippy::cast_possible_truncation, reason = "a length in seconds")]
fn read_avi(head: &[u8]) -> Facts {
    let mut facts = Facts::default();
    if let Some(at) = find(head, *b"avih") {
        let body = at + 8;
        let per_frame = le32(head, body).unwrap_or(0);
        let frames = le32(head, body + 16).unwrap_or(0);
        if per_frame > 0 && frames > 0 {
            facts.seconds = Some((f64::from(per_frame) * f64::from(frames) / 1e6) as f32);
        }
        if let (Some(width), Some(height)) = (le32(head, body + 32), le32(head, body + 36))
            && width > 0
            && height > 0
        {
            facts.size = Some((width, height));
        }
    }
    if let Some(at) = find(head, *b"IDIT") {
        let size = le32(head, at + 4).unwrap_or(0).min(64) as usize;
        let text = head.get(at + 8..at + 8 + size).unwrap_or_default();
        facts.taken = avi_date(&String::from_utf8_lossy(text));
    }
    facts
}

/// Reads what the file says of the video. Of a kind of file that is not
/// understood here, nothing is known, which is no error.
pub fn facts(path: &Path) -> io::Result<Facts> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let mut start = [0u8; 12];
    if file.read_exact(&mut start).is_err() {
        return Ok(Facts::default());
    }
    if &start[..4] == b"RIFF" && &start[8..] == b"AVI " {
        let mut head = Vec::new();
        file.seek(SeekFrom::Start(0))?;
        file.take(AVI_HEAD).read_to_end(&mut head)?;
        return Ok(read_avi(&head));
    }
    // A file cut short is still a video of that name.
    Ok(read_quicktime(&mut file, length)
        .ok()
        .flatten()
        .unwrap_or_default())
}

/// What the library keeps of a video, in the form it keeps it of a photo.
pub fn metadata(path: &Path) -> io::Result<Metadata> {
    Ok(Metadata {
        taken: facts(path)?.taken,
        ..Metadata::default()
    })
}

/// What a program that decodes video says of one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    pub seconds: f32,
    /// As it is shown, turned upright.
    pub size: (u32, u32),
    pub sound: bool,
}

/// What takes pictures and clips out of videos, for which this crate has
/// nothing of its own. Each call may take a while and is made off the
/// window's thread.
pub trait Tools: Send + Sync {
    fn probe(&self, video: &Path) -> io::Result<Probe>;
    /// The picture at `at` seconds, upright, with no side longer than
    /// `longest` unless the video is smaller.
    fn frame(&self, video: &Path, at: f32, longest: u32) -> io::Result<RgbImage>;
    /// Writes the part between two moments as a video of its own, of
    /// the same kind, without coding it again.
    fn clip(&self, video: &Path, from: f32, to: f32, out: &Path) -> io::Result<()>;
}

/// The `ffmpeg` program, which this crate does not come with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ffmpeg {
    program: PathBuf,
}

/// A whole number of pixels by another, as in "1920x1080".
fn parse_size(token: &str) -> Option<(u32, u32)> {
    let (width, height) = token.split_once('x')?;
    let (width, height) = (width.parse().ok()?, height.parse().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// Reads what ffmpeg says of a file it was only asked to open.
fn parse_probe(said: &str) -> Option<Probe> {
    let video = said.lines().find(|line| line.contains("Video:"))?;
    let (_, described) = video.split_once("Video:")?;
    let size = described.split([',', ' ']).find_map(parse_size)?;
    // Said once for each stream it turns: "rotation of -90.00 degrees".
    let turned = said.lines().any(|line| {
        let degrees = line
            .split_once("rotation of ")
            .and_then(|(_, rest)| rest.split_whitespace().next()?.parse::<f32>().ok());
        #[expect(clippy::cast_possible_truncation, reason = "a quarter turn or not")]
        degrees.is_some_and(|degrees| (degrees.round() as i32).rem_euclid(180) == 90)
    });
    Some(Probe {
        seconds: crate::movie::parse_duration(said).unwrap_or(0.0),
        size: if turned { (size.1, size.0) } else { size },
        sound: said.lines().any(|line| line.contains("Audio:")),
    })
}

/// A picture in the form ffmpeg is asked to write it in here: a short
/// header that says the size, then red, green and blue for each pixel.
fn read_picture(mut from: &[u8]) -> io::Result<RgbImage> {
    let damaged = || io::Error::new(io::ErrorKind::InvalidData, "not a picture from ffmpeg");
    let mut word = || -> io::Result<&[u8]> {
        let start = from.iter().position(|byte| !byte.is_ascii_whitespace());
        let rest = &from[start.ok_or_else(damaged)?..];
        let end = rest.iter().position(u8::is_ascii_whitespace);
        let (word, rest) = rest.split_at(end.ok_or_else(damaged)?);
        // One space ends the header: the next byte is a pixel's, even
        // where it is itself a space.
        from = &rest[1..];
        Ok(word)
    };
    let kind = word()?;
    let mut number = || -> io::Result<u32> {
        let said = std::str::from_utf8(word()?).map_err(|_| damaged())?;
        said.parse().map_err(|_| damaged())
    };
    let (width, height, most) = (number()?, number()?, number()?);
    if kind != b"P6" || most != 255 || width == 0 || height == 0 || width.max(height) > 32768 {
        return Err(damaged());
    }
    let pixels = from.get(..width as usize * height as usize * 3);
    RgbImage::from_raw(width, height, pixels.ok_or_else(damaged)?.to_vec()).ok_or_else(damaged)
}

impl Ffmpeg {
    /// The ffmpeg found by the name `program` (looked for on the PATH)
    /// or at that path, if it runs.
    #[must_use]
    pub fn find(program: &Path) -> Option<Self> {
        Command::new(program)
            .args(["-hide_banner", "-version"])
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        Some(Ffmpeg {
            program: program.to_owned(),
        })
    }

    /// What is asked of ffmpeg to have a picture of a video on its output.
    fn picture_arguments(video: &Path, at: f32, longest: u32) -> Vec<std::ffi::OsString> {
        let mut arguments: Vec<std::ffi::OsString> = Vec::new();
        let mut add = |values: &[&str]| arguments.extend(values.iter().map(Into::into));
        add(&["-hide_banner", "-loglevel", "error"]);
        // Before the file: ffmpeg then goes straight to that moment.
        add(&["-ss", &format!("{:.3}", at.max(0.0)), "-i"]);
        arguments.push(video.into());
        let mut add = |values: &[&str]| arguments.extend(values.iter().map(Into::into));
        add(&["-an", "-sn", "-dn", "-map", "0:v:0", "-frames:v", "1"]);
        if longest < 32768 {
            let scale = format!(
                "scale=w='min({longest},iw)':h='min({longest},ih)':force_original_aspect_ratio=decrease"
            );
            add(&["-vf", &scale]);
        }
        add(&["-f", "image2pipe", "-c:v", "ppm", "-"]);
        arguments
    }

    fn clip_arguments(video: &Path, from: f32, to: f32, out: &Path) -> Vec<std::ffi::OsString> {
        let mut arguments: Vec<std::ffi::OsString> = Vec::new();
        let mut add = |values: &[&str]| arguments.extend(values.iter().map(Into::into));
        add(&["-hide_banner", "-loglevel", "error", "-n"]);
        add(&["-ss", &format!("{:.3}", from.max(0.0))]);
        add(&["-t", &format!("{:.3}", (to - from).max(0.0)), "-i"]);
        arguments.push(video.into());
        let mut add = |values: &[&str]| arguments.extend(values.iter().map(Into::into));
        // The picture and the sound as they are: nothing is coded again,
        // so nothing is lost and it takes a moment.
        add(&["-map", "0:v:0", "-map", "0:a?", "-c", "copy"]);
        add(&["-avoid_negative_ts", "make_zero"]);
        arguments.push(out.into());
        arguments
    }
}

fn complaint(said: &[u8], otherwise: &str) -> io::Error {
    let said = String::from_utf8_lossy(said);
    let line = said.lines().rev().find(|line| !line.trim().is_empty());
    io::Error::other(line.unwrap_or(otherwise).trim().to_owned())
}

impl Tools for Ffmpeg {
    fn probe(&self, video: &Path) -> io::Result<Probe> {
        // With nothing to write it fails, having said what the file is.
        let output = Command::new(&self.program)
            .arg("-hide_banner")
            .arg("-i")
            .arg(video)
            .stdin(Stdio::null())
            .output()?;
        parse_probe(&String::from_utf8_lossy(&output.stderr)).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not a video ffmpeg can read", video.display()),
            )
        })
    }

    fn frame(&self, video: &Path, at: f32, longest: u32) -> io::Result<RgbImage> {
        let output = Command::new(&self.program)
            .args(Self::picture_arguments(video, at, longest))
            .stdin(Stdio::null())
            .output()?;
        read_picture(&output.stdout)
            .map_err(|_| complaint(&output.stderr, "ffmpeg gave no picture"))
    }

    fn clip(&self, video: &Path, from: f32, to: f32, out: &Path) -> io::Result<()> {
        // Asked first: what is cleared away after a failure must be
        // what this call wrote.
        if out.symlink_metadata().is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", out.display()),
            ));
        }
        let output = Command::new(&self.program)
            .args(Self::clip_arguments(video, from, to, out))
            .stdin(Stdio::null())
            .output()?;
        if output.status.success() {
            Ok(())
        } else {
            let _ = std::fs::remove_file(out);
            Err(complaint(&output.stderr, "ffmpeg could not write the clip"))
        }
    }
}

/// Picasa's Take Snapshot: the picture a video shows at `at` seconds,
/// whole, written as a JPEG into `dir` under the video's name, or the
/// first with a number that is free.
pub fn snapshot(tools: &dyn Tools, video: &Path, at: f32, dir: &Path) -> io::Result<PathBuf> {
    let picture = tools.frame(video, at, u32::MAX)?;
    let mut encoded = Vec::new();
    JpegEncoder::new_with_quality(&mut encoded, crate::save::JPEG_QUALITY)
        .encode_image(&picture)
        .map_err(io::Error::other)?;
    // Dated as the moment it shows, so that it is filed with its video.
    let taken = facts(video)
        .ok()
        .and_then(|facts| facts.taken)
        .and_then(|made| {
            #[expect(clippy::cast_possible_truncation, reason = "seconds into a video")]
            made.checked_add_signed(chrono::TimeDelta::seconds(at.max(0.0) as i64))
        });
    let encoded = crate::raw::date_jpeg(encoded, taken);
    std::fs::create_dir_all(dir)?;
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    crate::export::write_new(dir, &format!("{stem}.jpg"), &encoded)
}

/// Picasa's Export Clip: the part of a video between two moments,
/// written into `dir` under the video's name, or the first with a
/// number that is free. The video itself is left as it is.
pub fn export_clip(
    tools: &dyn Tools,
    video: &Path,
    from: f32,
    to: f32,
    dir: &Path,
) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = video.file_name().unwrap_or_default().to_string_lossy();
    // Taken, then given up for the clip to be written under: what
    // writes it does not write over a file.
    let (file, path) = crate::export::create_new(dir, &name)?;
    drop(file);
    std::fs::remove_file(&path)?;
    tools.clip(video, from, to, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    use crate::fixtures::quicktime;

    fn written(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mosaic-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_telephones_video_says_when_how_long_and_how_large() {
        let made = NaiveDate::from_ymd_opt(2019, 8, 3)
            .unwrap()
            .and_hms_opt(17, 20, 5)
            .unwrap();
        let stamp = made.and_local_timezone(Local).unwrap().timestamp();
        let path = written("a.mp4", &quicktime(stamp, false));
        let read = facts(&path).unwrap();
        assert_eq!(read.taken, Some(made));
        assert_eq!(read.seconds, Some(12.5));
        assert_eq!(read.size, Some((1920, 1080)));
        assert_eq!(metadata(&path).unwrap().taken, Some(made));

        let path = written("b.mov", &quicktime(stamp, true));
        assert_eq!(facts(&path).unwrap().size, Some((1080, 1920)));

        // A file that is none, or is cut short, is still listed.
        let whole = quicktime(stamp, false);
        for end in [0, 5, 30, whole.len() - 40] {
            let path = written("c.mp4", &whole[..end]);
            assert_eq!(facts(&path).unwrap().taken, None, "{end}");
        }
        let path = written("d.mkv", b"\x1a\x45\xdf\xa3 something else entirely");
        assert_eq!(facts(&path).unwrap(), Facts::default());
        assert!(is_video(Path::new("/x/Estiu.MOV")));
        assert!(!is_video(Path::new("/x/estiu.jpg")));
    }

    #[test]
    fn an_old_cameras_video_says_the_same() {
        let mut header = Vec::new();
        for value in [40_000u32, 0, 0, 0, 250, 0, 1, 0, 640, 480] {
            header.extend(value.to_le_bytes());
        }
        let mut file = b"RIFF\0\0\0\0AVI LIST\0\0\0\0hdrlavih".to_vec();
        file.extend(u32::try_from(header.len()).unwrap().to_le_bytes());
        file.extend(header);
        file.extend(b"IDIT\x1a\0\0\0Sun Aug 31 12:15:22 2008\n\0");
        let read = facts(&written("e.avi", &file)).unwrap();
        assert_eq!(read.seconds, Some(10.0));
        assert_eq!(read.size, Some((640, 480)));
        assert_eq!(
            read.taken.map(|t| t.to_string()).as_deref(),
            Some("2008-08-31 12:15:22")
        );
        assert_eq!(
            avi_date("2008:08:31 12:15:22")
                .map(|t| t.to_string())
                .as_deref(),
            Some("2008-08-31 12:15:22")
        );
    }

    #[test]
    fn what_ffmpeg_says_of_a_video_is_understood() {
        let said = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':\n  Metadata:\n    \
            creation_time   : 2019-08-03T15:20:05.000000Z\n  \
            Duration: 00:01:02.50, start: 0.000000, bitrate: 17012 kb/s\n  \
            Stream #0:0[0x1](eng): Video: h264 (High) (avc1 / 0x31637661), \
            yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 16883 kb/s, \
            29.97 fps, 29.97 tbr, 30k tbn (default)\n    \
            Side data:\n      displaymatrix: rotation of -90.00 degrees\n  \
            Stream #0:1[0x2](eng): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo\n\
            At least one output file must be specified\n";
        let probe = parse_probe(said).unwrap();
        assert_eq!(probe.seconds, 62.5);
        assert_eq!(probe.size, (1080, 1920));
        assert!(probe.sound);

        let silent = "  Duration: N/A, start: 0.000000, bitrate: N/A\n  \
            Stream #0:0: Video: mjpeg, yuvj422p(pc), 640x480, 25 tbr, 25 tbn\n";
        let probe = parse_probe(silent).unwrap();
        assert_eq!((probe.seconds, probe.size), (0.0, (640, 480)));
        assert!(!probe.sound);
        assert_eq!(
            parse_probe("a.jpg: Invalid data found when processing input"),
            None
        );
    }

    #[test]
    fn a_picture_from_ffmpeg_is_read() {
        let mut stream = b"P6\n2 1\n255\n".to_vec();
        stream.extend([1, 2, 3, 4, 5, 6]);
        assert_eq!(read_picture(&stream).unwrap().dimensions(), (2, 1));
        // The first byte of a picture may itself be a space or a line end.
        let picture = read_picture(b"P6\n1 1\n255\n\x0a\x0b\x0c").unwrap();
        assert_eq!(picture.as_raw(), &[10, 11, 12]);
        assert!(read_picture(b"").is_err());
        assert!(read_picture(b"P6\n2 2\n255\n\0\0").is_err());
        assert!(read_picture(b"GIF89a and so on, far too long").is_err());
    }

    #[test]
    fn ffmpeg_is_asked_for_what_is_shown() {
        let words = |arguments: Vec<std::ffi::OsString>| {
            let words: Vec<String> = arguments
                .iter()
                .map(|word| word.to_string_lossy().into_owned())
                .collect();
            words.join(" ")
        };
        let one = words(Ffmpeg::picture_arguments(Path::new("a.mov"), 2.5, 640));
        assert!(one.contains("-ss 2.500 -i a.mov"), "{one}");
        assert!(one.contains("-frames:v 1"), "{one}");
        assert!(one.contains("min(640,iw)"), "{one}");
        assert!(one.ends_with("-f image2pipe -c:v ppm -"), "{one}");

        let whole = words(Ffmpeg::picture_arguments(Path::new("a.mov"), 0., u32::MAX));
        assert!(!whole.contains("scale"), "{whole}");

        let clip = words(Ffmpeg::clip_arguments(
            Path::new("a.mov"),
            3.,
            7.5,
            Path::new("b.mov"),
        ));
        assert!(clip.contains("-ss 3.000 -t 4.500 -i a.mov"), "{clip}");
        assert!(
            clip.ends_with("-c copy -avoid_negative_ts make_zero b.mov"),
            "{clip}"
        );
    }

    /// Gives the same grey picture for every moment but those before
    /// `from`, where it has none.
    struct Still {
        from: f32,
        asked: std::sync::Mutex<Vec<(f32, u32)>>,
    }

    impl Tools for Still {
        fn probe(&self, _: &Path) -> io::Result<Probe> {
            Err(io::Error::other("no"))
        }

        fn frame(&self, _: &Path, at: f32, longest: u32) -> io::Result<RgbImage> {
            self.asked.lock().unwrap().push((at, longest));
            if at > self.from {
                return Err(io::Error::other("the video is shorter"));
            }
            let width = longest.min(64);
            Ok(RgbImage::from_pixel(width, width / 2, image::Rgb([90; 3])))
        }

        fn clip(&self, _: &Path, _: f32, _: f32, _: &Path) -> io::Result<()> {
            Err(io::Error::other("no"))
        }
    }

    #[test]
    fn a_videos_thumbnail_is_a_picture_from_near_its_start() {
        let path = written("f.mp4", &quicktime(1_564_845_605, false));
        let meta = std::fs::metadata(&path).unwrap();
        let photo = crate::Photo {
            file_name: "f.mp4".to_owned(),
            modified: meta.modified().unwrap(),
            size: meta.len(),
            original: None,
            embedded: None,
            path: path.clone(),
        };
        let dir = path.with_file_name("thumbs");
        let _ = std::fs::remove_dir_all(&dir);
        let cache = crate::ThumbCache::new(&dir, 64);
        // Nothing here reads a video's pictures, and nothing pretends to.
        assert!(cache.get(&photo, &crate::Edits::default()).is_err());

        let short = Still {
            from: 0.5,
            asked: std::sync::Mutex::default(),
        };
        let thumb = cache.get_video(&photo, &short).unwrap();
        assert_eq!(image::image_dimensions(&thumb).unwrap(), (64, 32));
        assert_eq!(*short.asked.lock().unwrap(), [(1.0, 64), (0.0, 64)]);
        // A snapshot is the whole picture, under the video's name, and
        // dated as the moment it shows.
        let shots = path.with_file_name("shots");
        let _ = std::fs::remove_dir_all(&shots);
        let taken = snapshot(&short, &path, 0.25, &shots).unwrap();
        assert_eq!(taken, shots.join("f.jpg"));
        assert_eq!(image::image_dimensions(&taken).unwrap(), (64, 32));
        let made = facts(&path).unwrap().taken;
        assert_eq!(crate::metadata::read(&taken).unwrap().taken, made);
        assert_eq!(
            snapshot(&short, &path, 0.5, &shots).unwrap(),
            shots.join("f-1.jpg")
        );
        assert!(snapshot(&short, &path, 3.0, &shots).is_err());
        // A clip that could not be cut leaves nothing behind.
        assert!(export_clip(&short, &path, 1.0, 2.0, &shots).is_err());
        assert!(!shots.join("f.mp4").exists());
        short.asked.lock().unwrap().clear();

        // Kept: the second time nothing is asked of anybody.
        assert_eq!(cache.get_video(&photo, &short).unwrap(), thumb);
        assert!(short.asked.lock().unwrap().is_empty());
    }

    /// Only where ffmpeg is installed; elsewhere the test passes unrun.
    #[test]
    fn a_real_ffmpeg_shows_and_cuts_a_video() {
        let Some(ffmpeg) = Ffmpeg::find(Path::new("ffmpeg")) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("mosaic-video-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("prova.mp4");
        // Four seconds that go from red to blue, with a tone.
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("color=c=red:s=320x240:d=2:r=10,format=yuv420p")
            .args(["-f", "lavfi", "-i"])
            .arg("color=c=blue:s=320x240:d=2:r=10,format=yuv420p")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4"])
            .args(["-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0[v]"])
            .args(["-map", "[v]", "-map", "2:a", "-c:v", "mpeg4", "-g", "5"])
            .args(["-c:a", "aac", "-shortest"])
            .arg(&video)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            // An ffmpeg built without what the test's own video needs.
            return;
        }

        let read = facts(&video).unwrap();
        assert_eq!(read.size, Some((320, 240)));
        assert!((read.seconds.unwrap() - 4.0).abs() < 0.3, "{read:?}");

        let probe = ffmpeg.probe(&video).unwrap();
        assert_eq!(probe.size, (320, 240));
        assert!((probe.seconds - 4.0).abs() < 0.3, "{probe:?}");
        assert!(probe.sound, "{probe:?}");

        let is_red = |picture: &RgbImage| {
            let pixel = picture
                .get_pixel(picture.width() / 2, picture.height() / 2)
                .0;
            pixel[0] > 150 && pixel[2] < 100
        };
        let early = ffmpeg.frame(&video, 0.5, 160).unwrap();
        assert_eq!(early.dimensions(), (160, 120));
        assert!(is_red(&early));
        let late = ffmpeg.frame(&video, 3.0, u32::MAX).unwrap();
        assert_eq!(late.dimensions(), (320, 240));
        assert!(!is_red(&late));
        assert!(ffmpeg.frame(&video, 60.0, 160).is_err());

        let clip = dir.join("tall.mp4");
        ffmpeg.clip(&video, 1.0, 3.0, &clip).unwrap();
        let cut = ffmpeg.probe(&clip).unwrap();
        assert!((cut.seconds - 2.0).abs() < 0.7, "{cut:?}");
        assert!(cut.sound);
        // Never over a file that is there.
        assert!(ffmpeg.clip(&video, 0.0, 1.0, &clip).is_err());
        assert!(clip.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
