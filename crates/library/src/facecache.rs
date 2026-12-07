//! What the detector found in each photo, kept in one file so that a
//! library is only looked through once.
//!
//! Like the index, the file is only ever a copy of what the photos say:
//! losing it costs a scan and nothing else. Unlike the index it is not
//! written whole after a change. A scan adds to it for an hour, a few
//! photos at a time, so each addition is put at the end of the file, and
//! the file is only written afresh, when it is opened, once much of it has
//! been superseded.
//!
//! The file is a row of records, each with its length and a checksum, so
//! that a file cut short or damaged is good up to the damage and what
//! comes after is looked for again. A record says what kind it is; kinds
//! this version does not know are passed over, which is how what a face
//! looks like came to be kept beside where it is: in a record of its own,
//! so that the file of a version that only found faces is still good, and
//! is only added to.

use std::collections::HashMap;
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::detect::{Detection, Scanned, VERSION};
use crate::recognise::{self, Embedding, Looked};
use crate::scan::{Photo, Stamp};

/// Followed by a number that changes whenever the layout of the file
/// does, as opposed to what a record holds.
const MAGIC: &[u8] = b"mosaic-faces\x00\x01";

/// A record that says what a photo was found to show.
const FOUND: u8 = 1;
/// A record that says a photo is no longer where an earlier record has
/// it: its path follows.
const GONE: u8 = 2;

/// A record that says what the faces found in a photo look like, for the
/// record of the first kind that came before it for the same file.
const LOOKS: u8 = 3;

/// Superseded records the file may hold before it is written afresh, as
/// a multiple of the records in use, and a number under which it is not
/// worth the while.
const WASTE: usize = 2;
const SMALL: usize = 1000;

/// What the detector found in one photo.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The file as it was when it was looked at.
    pub stamp: Stamp,
    /// The [`VERSION`] of the detector that looked.
    pub detector: u32,
    pub scanned: Scanned,
    /// What each face looks like, in the order of `scanned`: `None` for
    /// one too small to say. Missing as a whole until somebody worked it
    /// out with the recogniser the cache is for.
    pub embeddings: Option<Vec<Option<Embedding>>>,
}

#[derive(Debug)]
pub struct FaceCache {
    file: Option<PathBuf>,
    /// The detector whose finds are kept.
    detector: u32,
    /// The [`recognise::VERSION`] whose descriptions are kept.
    recogniser: u32,
    entries: HashMap<PathBuf, Entry>,
    /// Records made since the file was last written to.
    unwritten: Vec<u8>,
    /// How much of the file is good: what is after is written over.
    good: u64,
    /// Records in the good part of the file, superseded ones included.
    records: usize,
}

impl Default for FaceCache {
    /// One that keeps nothing beyond the run of the program.
    fn default() -> Self {
        FaceCache {
            file: None,
            detector: VERSION,
            recogniser: recognise::VERSION,
            entries: HashMap::new(),
            unwritten: Vec::new(),
            good: 0,
            records: 0,
        }
    }
}

impl FaceCache {
    /// Reads what the file has. A file that is missing, damaged or of
    /// another version gives what of it can be trusted, which may be
    /// nothing.
    #[must_use]
    pub fn open(file: PathBuf) -> Self {
        Self::open_for(file, VERSION)
    }

    /// Like [`FaceCache::open`], for a detector of another version than
    /// the one this program has.
    #[must_use]
    pub fn open_for(file: PathBuf, detector: u32) -> Self {
        Self::open_with(file, detector, recognise::VERSION)
    }

    /// Like [`FaceCache::open_for`], for a recogniser of another version
    /// too. What another one said of the faces is left out; the faces
    /// themselves are still good.
    #[must_use]
    pub fn open_with(file: PathBuf, detector: u32, recogniser: u32) -> Self {
        let read = std::fs::read(&file);
        let mut cache = FaceCache {
            file: Some(file),
            detector,
            recogniser,
            ..FaceCache::default()
        };
        let Ok(bytes) = read else {
            return cache;
        };
        let Some(mut data) = bytes.strip_prefix(MAGIC) else {
            return cache;
        };
        cache.good = MAGIC.len() as u64;
        while let Some((payload, rest)) = next_record(data) {
            if let Some((path, entry)) = read_found(payload) {
                // What another detector found is of no use to this one.
                if entry.detector == detector {
                    cache.entries.insert(path, entry);
                }
            } else if let Some(path) = read_gone(payload) {
                cache.entries.remove(&path);
            } else if let Some((path, looks)) = read_looks(payload)
                && looks.detector == detector
                && looks.recogniser == recogniser
            {
                cache.attach(&path, looks.stamp, looks.embeddings);
            }
            cache.good += (data.len() - rest.len()) as u64;
            cache.records += 1;
            data = rest;
        }
        if cache.records > SMALL && cache.records > cache.in_use() * WASTE {
            // Without it the file is only larger than it need be.
            let _ = cache.compact();
        }
        cache
    }

    /// What is known of a photo, if it was looked at as it is now.
    #[must_use]
    pub fn get(&self, photo: &Photo) -> Option<&Scanned> {
        self.entries
            .get(&photo.path)
            .filter(|entry| {
                entry.stamp
                    == Stamp {
                        modified: photo.modified,
                        size: photo.size,
                    }
            })
            .map(|entry| &entry.scanned)
    }

    /// What the faces of a photo look like, one answer for each face of
    /// [`FaceCache::get`]; `None` if that is still to be worked out. For
    /// a photo without faces there is nothing to.
    #[must_use]
    pub fn embeddings(&self, photo: &Photo) -> Option<&[Option<Embedding>]> {
        let entry = self.entries.get(&photo.path).filter(|entry| {
            entry.stamp
                == Stamp {
                    modified: photo.modified,
                    size: photo.size,
                }
        })?;
        match &entry.embeddings {
            Some(embeddings) => Some(embeddings),
            None if entry.scanned.faces.is_empty() => Some(&[]),
            None => None,
        }
    }

    /// The records the entries in use take in the file.
    fn in_use(&self) -> usize {
        let described = self.entries.values().filter(|e| e.embeddings.is_some());
        self.entries.len() + described.count()
    }

    fn attach(&mut self, path: &Path, stamp: Stamp, embeddings: Vec<Option<Embedding>>) -> bool {
        match self.entries.get_mut(path) {
            Some(entry)
                if entry.stamp == stamp && entry.scanned.faces.len() == embeddings.len() =>
            {
                entry.embeddings = Some(embeddings);
                true
            }
            _ => false,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Takes in what was found in the file at `path` when it was as
    /// `stamp` says. Kept in memory until [`FaceCache::flush`].
    pub fn insert(&mut self, path: PathBuf, stamp: Stamp, scanned: Scanned) {
        let entry = Entry {
            stamp,
            detector: self.detector,
            scanned,
            embeddings: None,
        };
        write_found(&mut self.unwritten, &path, &entry);
        self.entries.insert(path, entry);
    }

    /// Like [`FaceCache::insert`], with what the faces look like. Where
    /// the same faces are already kept for the file as it is, only what
    /// they look like is added.
    pub fn insert_looked(&mut self, path: &Path, stamp: Stamp, looked: Looked) {
        let Looked {
            scanned,
            embeddings,
        } = looked;
        let known = self.entries.get(path);
        if !known.is_some_and(|known| known.stamp == stamp && known.scanned == scanned) {
            self.insert(path.to_owned(), stamp, scanned);
        }
        if embeddings.is_empty() {
            return;
        }
        if self.attach(path, stamp, embeddings)
            && let Some(entry) = self.entries.get(path)
        {
            write_looks(&mut self.unwritten, path, entry, self.recogniser);
        }
    }

    /// For a photo that was renamed or moved as it is: what was found in
    /// it is still true of it.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        if let Some(entry) = self.entries.remove(from) {
            write_gone(&mut self.unwritten, from);
            write_found(&mut self.unwritten, to, &entry);
            write_looks(&mut self.unwritten, to, &entry, self.recogniser);
            self.entries.insert(to.to_owned(), entry);
        }
    }

    /// The photos something is kept for, whatever has become of them.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.entries.keys().map(PathBuf::as_path)
    }

    /// Lets go of what is kept for photos that are no more. Like what is
    /// taken in, it reaches the file with [`FaceCache::flush`], as a note
    /// at its end; the records themselves go when the file is next
    /// written afresh.
    pub fn forget(&mut self, gone: &[PathBuf]) {
        for path in gone {
            if self.entries.remove(path).is_some() {
                write_gone(&mut self.unwritten, path);
            }
        }
    }

    /// Adds to the file what was taken in since the last time.
    pub fn flush(&mut self) -> io::Result<()> {
        let Some(file) = &self.file else {
            self.unwritten.clear();
            return Ok(());
        };
        if self.unwritten.is_empty() {
            return Ok(());
        }
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(file)?;
        if self.good < MAGIC.len() as u64 {
            out.set_len(0)?;
            out.write_all(MAGIC)?;
            self.good = MAGIC.len() as u64;
            self.records = 0;
        }
        // Over whatever follows the last good record.
        out.set_len(self.good)?;
        out.seek(SeekFrom::Start(self.good))?;
        out.write_all(&self.unwritten)?;
        self.good += self.unwritten.len() as u64;
        self.records += count_records(&self.unwritten);
        self.unwritten.clear();
        Ok(())
    }

    /// Writes the file afresh with only what is in use.
    pub fn compact(&mut self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut out = MAGIC.to_vec();
        for (path, entry) in &self.entries {
            write_found(&mut out, path, entry);
            write_looks(&mut out, path, entry, self.recogniser);
        }
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // In one step, so a crash cannot leave half of it.
        let temporary = file.with_extension("tmp");
        std::fs::write(&temporary, &out)?;
        std::fs::rename(temporary, file)?;
        self.good = out.len() as u64;
        self.records = count_records(&out[MAGIC.len()..]);
        self.unwritten.clear();
        Ok(())
    }
}

/// FNV-1a, folded to 32 bits: enough to tell a record from what a crash
/// or a bad disk left in its place.
fn checksum(bytes: &[u8]) -> u32 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    #[expect(clippy::cast_possible_truncation, reason = "folded on purpose")]
    let folded = (hash ^ (hash >> 32)) as u32;
    folded
}

/// The first record of `data` and what follows it; `None` at the end, or
/// where the data stops being records.
fn next_record(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = data.split_first_chunk::<4>()?;
    let (sum, rest) = rest.split_first_chunk::<4>()?;
    let (payload, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    (checksum(payload) == u32::from_le_bytes(*sum)).then_some((payload, rest))
}

fn count_records(mut data: &[u8]) -> usize {
    let mut count = 0;
    while let Some((_, rest)) = next_record(data) {
        count += 1;
        data = rest;
    }
    count
}

/// A photo whose path is not valid Unicode is left out, and so looked at
/// again every time, as the index does with such a folder.
fn write_found(out: &mut Vec<u8>, path: &Path, entry: &Entry) {
    let Some(mut payload) = start_record(FOUND, path, entry) else {
        return;
    };
    payload.push(entry.scanned.orientation);
    let faces = &entry.scanned.faces;
    payload.extend(u32::try_from(faces.len()).unwrap_or(u32::MAX).to_le_bytes());
    for face in faces {
        let numbers = face.rect.iter().chain(face.landmarks.as_flattened());
        for number in numbers.chain([&face.score]) {
            payload.extend(number.to_le_bytes());
        }
    }
    write_record(out, &payload);
}

/// What the records about a file as it was begin with: which file, and
/// which detector looked at it.
fn start_record(kind: u8, path: &Path, entry: &Entry) -> Option<Vec<u8>> {
    let path = path.to_str()?;
    let mut payload = vec![kind];
    payload.extend(u32::try_from(path.len()).unwrap_or(u32::MAX).to_le_bytes());
    payload.extend(path.as_bytes());
    let since = entry.stamp.modified.duration_since(UNIX_EPOCH);
    let since = since.unwrap_or_default();
    payload.extend(since.as_secs().to_le_bytes());
    payload.extend(since.subsec_nanos().to_le_bytes());
    payload.extend(entry.stamp.size.to_le_bytes());
    payload.extend(entry.detector.to_le_bytes());
    Some(payload)
}

/// Nothing for an entry whose faces nobody described yet.
fn write_looks(out: &mut Vec<u8>, path: &Path, entry: &Entry, recogniser: u32) {
    let Some(embeddings) = &entry.embeddings else {
        return;
    };
    let Some(mut payload) = start_record(LOOKS, path, entry) else {
        return;
    };
    payload.extend(recogniser.to_le_bytes());
    let count = u32::try_from(embeddings.len()).unwrap_or(u32::MAX);
    payload.extend(count.to_le_bytes());
    for embedding in embeddings {
        payload.push(u8::from(embedding.is_some()));
        if let Some(embedding) = embedding {
            payload.extend(embedding.0.map(i8::cast_unsigned));
        }
    }
    write_record(out, &payload);
}

struct Looks {
    stamp: Stamp,
    detector: u32,
    recogniser: u32,
    embeddings: Vec<Option<Embedding>>,
}

fn read_looks(payload: &[u8]) -> Option<(PathBuf, Looks)> {
    let mut data = payload.strip_prefix(&[LOOKS])?;
    let mut take = |count: usize| {
        let (head, rest) = data.split_at_checked(count)?;
        data = rest;
        Some(head)
    };
    let u32_of = |bytes: &[u8]| bytes.try_into().ok().map(u32::from_le_bytes);
    let u64_of = |bytes: &[u8]| bytes.try_into().ok().map(u64::from_le_bytes);
    let length = u32_of(take(4)?)? as usize;
    let path = PathBuf::from(std::str::from_utf8(take(length)?).ok()?);
    let seconds = u64_of(take(8)?)?;
    let nanos = u32_of(take(4)?)?;
    let modified = UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))?;
    let size = u64_of(take(8)?)?;
    let detector = u32_of(take(4)?)?;
    let recogniser = u32_of(take(4)?)?;
    let count = u32_of(take(4)?)? as usize;
    let mut embeddings = Vec::with_capacity(count.min(1000));
    for _ in 0..count {
        embeddings.push(if take(1)?[0] == 0 {
            None
        } else {
            let bytes: [u8; recognise::SIZE] = take(recognise::SIZE)?.try_into().ok()?;
            Some(Embedding(bytes.map(u8::cast_signed)))
        });
    }
    let looks = Looks {
        stamp: Stamp { modified, size },
        detector,
        recogniser,
        embeddings,
    };
    Some((path, looks))
}

fn write_record(out: &mut Vec<u8>, payload: &[u8]) {
    out.extend(
        u32::try_from(payload.len())
            .unwrap_or(u32::MAX)
            .to_le_bytes(),
    );
    out.extend(checksum(payload).to_le_bytes());
    out.extend(payload);
}

fn write_gone(out: &mut Vec<u8>, path: &Path) {
    if let Some(path) = path.to_str() {
        let mut payload = vec![GONE];
        payload.extend(path.as_bytes());
        write_record(out, &payload);
    }
}

fn read_gone(payload: &[u8]) -> Option<PathBuf> {
    let path = payload.strip_prefix(&[GONE])?;
    Some(PathBuf::from(std::str::from_utf8(path).ok()?))
}

/// `None` for a record of another kind, or one this version cannot read.
fn read_found(payload: &[u8]) -> Option<(PathBuf, Entry)> {
    let (&kind, mut data) = payload.split_first()?;
    if kind != FOUND {
        return None;
    }
    let mut take = |count: usize| {
        let (head, rest) = data.split_at_checked(count)?;
        data = rest;
        Some(head)
    };
    let u32_of = |bytes: &[u8]| bytes.try_into().ok().map(u32::from_le_bytes);
    let u64_of = |bytes: &[u8]| bytes.try_into().ok().map(u64::from_le_bytes);
    let length = u32_of(take(4)?)? as usize;
    let path = PathBuf::from(std::str::from_utf8(take(length)?).ok()?);
    let seconds = u64_of(take(8)?)?;
    let nanos = u32_of(take(4)?)?;
    let modified = UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))?;
    let size = u64_of(take(8)?)?;
    let detector = u32_of(take(4)?)?;
    let orientation = take(1)?[0];
    let count = u32_of(take(4)?)? as usize;
    let mut faces = Vec::with_capacity(count.min(1000));
    for _ in 0..count {
        let mut numbers = [0f32; 15];
        for number in &mut numbers {
            *number = f32::from_le_bytes(take(4)?.try_into().ok()?);
        }
        let [left, top, right, bottom, rest @ ..] = numbers;
        let mut landmarks = [[0.0; 2]; 5];
        landmarks.as_flattened_mut().copy_from_slice(&rest[..10]);
        faces.push(Detection {
            rect: [left, top, right, bottom],
            landmarks,
            score: rest[10],
        });
    }
    let entry = Entry {
        stamp: Stamp { modified, size },
        detector,
        scanned: Scanned { orientation, faces },
        embeddings: None,
    };
    Some((path, entry))
}
