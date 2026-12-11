//!     cargo run -p picasa-format --example sanitise -- /path/to/inis /path/to/out
//!
//! Copies every `.picasa.ini` under the first folder into the second with
//! whatever says something of somebody replaced by a stand-in of the same
//! shape, so that inis of a real library can be kept beside the tests.
//!
//! It works on the lines themselves, not through the parser it helps to
//! test, and by what it knows to be harmless: a value is kept only when its
//! key is one of [`KEPT`], and every other one is replaced. The summary
//! says what was replaced without knowing what it was, which is what to
//! look at before the output is trusted.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Keys of a photo whose values are numbers, flags and rectangles.
const KEPT: [&str; 13] = [
    "backuphash",
    "crop",
    "filters",
    "redo",
    "rotate",
    "star",
    "hidden",
    "moddate",
    "width",
    "height",
    "textactive",
    "screensaver",
    "utf8",
];

const CATEGORY_KEYS: [&str; 2] = ["P2category", "category"];

/// What Picasa itself called the kinds of folder. A folder can also be of
/// a kind somebody made up.
const CATEGORIES: [&str; 5] = [
    "Folders on Disk",
    "Hidden Folders",
    "Exported Pictures",
    "Other Stuff",
    "Projects (internal)",
];

const SECTIONS: [&str; 4] = ["Picasa", "Contacts", "Contacts2", "encoding"];

const UNKNOWN_CONTACT: &str = "ffffffffffffffff";

/// Stand-ins that are the same wherever the real thing comes up again, so
/// that a person or an album of several folders is still one.
#[derive(Default)]
struct Names {
    ids: HashMap<String, String>,
    given: HashSet<String>,
    people: HashMap<String, usize>,
    accounts: HashMap<String, usize>,
    made: u64,
    replaced: BTreeMap<String, usize>,
    words: BTreeMap<String, usize>,
}

impl Names {
    /// Counts the words of a line that was written, numbers aside: all of
    /// them should be Picasa's or a stand-in's, and they are few enough to
    /// be read.
    fn read(&mut self, line: &str) {
        let words = line
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.chars().any(|c| !c.is_ascii_hexdigit()));
        for word in words {
            let word = word.trim_matches(|c: char| c.is_ascii_digit());
            // What `mask` leaves says nothing, in a thousand shapes.
            let word = if word.chars().all(|c| "xXéÉ0".contains(c)) {
                "(masked)"
            } else {
                word
            };
            *self.words.entry(word.to_owned()).or_default() += 1;
        }
    }

    fn note(&mut self, what: &str) {
        *self.replaced.entry(what.to_owned()).or_default() += 1;
    }

    /// Digits in the place of an id: as many, of the same kind, and not
    /// worked out from the real ones.
    fn id(&mut self, real: &str) -> String {
        if real.is_empty() || real == UNKNOWN_CONTACT {
            return real.to_owned();
        }
        if let Some(known) = self.ids.get(real) {
            return known.clone();
        }
        let decimal = real.bytes().all(|b| b.is_ascii_digit());
        let stand_in = loop {
            let candidate = self.digits(real.len(), decimal);
            if self.given.insert(candidate.clone()) {
                break candidate;
            }
        };
        self.ids.insert(real.to_owned(), stand_in.clone());
        stand_in
    }

    fn digits(&mut self, len: usize, decimal: bool) -> String {
        let mut out = String::with_capacity(len);
        while out.len() < len {
            // SplitMix64: all that is asked of it is to look like an id.
            self.made = self.made.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.made;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            let _ = if decimal {
                write!(out, "{z:020}")
            } else {
                write!(out, "{z:016x}")
            };
        }
        out.truncate(len);
        // Picasa printed its ids without leading zeros.
        if out.starts_with('0') {
            out.replace_range(0..1, "1");
        }
        out
    }

    fn person(&mut self, real: &str) -> String {
        let next = self.people.len() + 1;
        let number = *self.people.entry(real.to_owned()).or_insert(next);
        // Names with accents are what an ini is in UTF-8 for.
        if real.is_ascii() {
            format!("Person {number}")
        } else {
            format!("Pérson {number}")
        }
    }

    /// The online account some keys and values are named after.
    fn account(&mut self, real: &str) -> String {
        let (name, suffix) = match real.strip_suffix("_lh") {
            Some(name) => (name, "_lh"),
            None => (real, ""),
        };
        let next = self.accounts.len() + 1;
        let number = *self.accounts.entry(name.to_owned()).or_insert(next);
        format!("account{number}{suffix}")
    }
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The same punctuation and the same lengths, and no word left.
fn mask(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_ascii_digit() => '0',
            c if c.is_ascii_uppercase() => 'X',
            c if c.is_ascii_lowercase() => 'x',
            c if c.is_uppercase() => 'É',
            c if c.is_alphanumeric() => 'é',
            c => c,
        })
        .collect()
}

/// The photos of one ini: each name masked, then numbered in the places a
/// letter or a digit had, so that two photos stay two.
#[derive(Default)]
struct Photos {
    numbers: HashMap<String, usize>,
    shapes: HashMap<String, usize>,
}

impl Photos {
    fn name(&mut self, real: &str) -> String {
        let (stem, extension) = match real.rsplit_once('.') {
            Some((stem, extension))
                if !stem.is_empty()
                    && (1..=5).contains(&extension.len())
                    && extension.bytes().all(|b| b.is_ascii_alphanumeric()) =>
            {
                (stem, Some(extension))
            }
            _ => (real, None),
        };
        let shape = mask(stem);
        // One number for a name however it is cased: a section is looked
        // up without regard to case.
        let number = if let Some(number) = self.numbers.get(&real.to_lowercase()) {
            *number
        } else {
            let count = self.shapes.entry(shape.to_lowercase()).or_default();
            let number = *count;
            *count += 1;
            self.numbers.insert(real.to_lowercase(), number);
            number
        };

        let mut chars: Vec<char> = shape.chars().collect();
        let mut left = number;
        for c in chars.iter_mut().rev() {
            let (first, radix) = match *c {
                '0' => (b'0', 10),
                'x' => (b'a', 26),
                'X' => (b'A', 26),
                _ => continue,
            };
            *c = char::from(first + u8::try_from(left % radix).unwrap_or(0));
            left /= radix;
        }
        let mut name: String = chars.into_iter().collect();
        if left > 0 {
            let _ = write!(name, "~{number}");
        }
        if let Some(extension) = extension {
            name.push('.');
            name.push_str(extension);
        }
        name
    }
}

fn section_name(real: &str, names: &mut Names, photos: &mut Photos) -> String {
    if SECTIONS.contains(&real) {
        real.to_owned()
    } else if let Some(token) = real.strip_prefix(".album:") {
        format!(".album:{}", names.id(token))
    } else {
        photos.name(real)
    }
}

/// `id=Name;e-mail;…`
fn contact(key: &str, value: &str, names: &mut Names) -> (String, String) {
    let mut fields = value.split(';');
    let name = fields.next().unwrap_or("");
    let mut out = if name.is_empty() {
        String::new()
    } else {
        names.person(name)
    };
    let number = names.people.get(name).copied().unwrap_or(0);
    for field in fields {
        out.push(';');
        if field.contains('@') {
            let _ = write!(out, "person{number}@example.org");
        } else {
            out.push_str(&mask(field));
        }
    }
    (names.id(key), out)
}

/// `id=account_lh,id`
fn old_contact(key: &str, value: &str, names: &mut Names) -> (String, String) {
    let parts: Vec<String> = value
        .split(',')
        .map(|part| {
            if is_hex(part) && part.len() >= 8 {
                names.id(part)
            } else if part.is_empty() {
                String::new()
            } else {
                names.account(part)
            }
        })
        .collect();
    (names.id(key), parts.join(","))
}

/// `rect64(…),id;rect64(…),id`
fn faces(value: &str, names: &mut Names) -> String {
    let entries: Vec<String> = value
        .split(';')
        .map(|entry| match entry.rsplit_once(',') {
            Some((rect, id)) if is_hex(id) => format!("{rect},{}", names.id(id)),
            Some((rect, id)) => format!("{rect},{}", mask(id)),
            None => entry.to_owned(),
        })
        .collect();
    entries.join(";")
}

fn entry(section: &str, key: &str, value: &str, names: &mut Names) -> (String, String) {
    if section == "Contacts2" {
        return contact(key, value, names);
    }
    if section == "Contacts" {
        return old_contact(key, value, names);
    }
    // An id Picasa Web Albums gave, under the name of the account.
    let online = |names: &mut Names, value: &str| {
        if is_hex(value) {
            names.id(value)
        } else {
            mask(value)
        }
    };
    if let Some(account) = key.strip_prefix("IIDLIST_") {
        let key = format!("IIDLIST_{}", names.account(account));
        return (key, online(names, value));
    }
    if key.ends_with("_lh") {
        return (names.account(key), online(names, value));
    }

    let album = section.starts_with(".album:");
    let folder = section == "Picasa";
    let value = match key {
        "token" if album => names.id(value),
        "albums" if !album && !folder => {
            let tokens: Vec<String> = value.split(',').map(|token| names.id(token)).collect();
            tokens.join(",")
        }
        "faces" if !album && !folder => faces(value, names),
        // When a folder or an album was made says little, and its two
        // forms are worth keeping.
        "date" if album || folder => value.to_owned(),
        key if folder && CATEGORY_KEYS.contains(&key) && CATEGORIES.contains(&value) => {
            value.to_owned()
        }
        key if KEPT.contains(&key) => value.to_owned(),
        key => {
            let kind = if album {
                "album"
            } else if folder {
                "folder"
            } else {
                "photo"
            };
            names.note(&format!("{kind} {key}="));
            mask(value)
        }
    };
    let key = if key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        key.to_owned()
    } else {
        names.note("a key of other than letters");
        mask(key)
    };
    (key, value)
}

fn sanitise(text: &str, names: &mut Names) -> String {
    let mut photos = Photos::default();
    let mut section: Option<String> = None;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, eol) = match line.strip_suffix("\r\n") {
            Some(body) => (body, "\r\n"),
            None => match line.strip_suffix('\n') {
                Some(body) => (body, "\n"),
                None => (line, ""),
            },
        };
        if body.len() >= 2 && body.starts_with('[') && body.ends_with(']') {
            let real = &body[1..body.len() - 1];
            let name = section_name(real, names, &mut photos);
            // The names of photos are counters: there is a word in none.
            if SECTIONS.contains(&real) || real.starts_with(".album:") {
                names.read(&name);
            }
            out.push('[');
            out.push_str(&name);
            out.push(']');
            section = Some(real.to_owned());
        } else if let (Some(section), Some((key, value))) = (&section, body.split_once('=')) {
            let (key, value) = entry(section, key, value, names);
            names.read(&key);
            names.read(&value);
            out.push_str(&key);
            out.push('=');
            out.push_str(&value);
        } else {
            if !body.is_empty() {
                names.note("a line that is neither a section nor a key");
            }
            out.push_str(&mask(body));
        }
        out.push_str(eol);
    }
    out
}

fn find(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        eprintln!("{}: cannot be read", dir.display());
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else {
        eprintln!("usage: sanitise <folder with ini files> <folder to write to>");
        std::process::exit(2);
    };
    let to = PathBuf::from(to);
    std::fs::create_dir_all(&to)?;
    if std::fs::read_dir(&to)?.next().is_some() {
        eprintln!("{}: not empty, nothing written", to.display());
        std::process::exit(1);
    }

    let mut files = Vec::new();
    find(Path::new(&from), &mut files);
    // The stand-ins follow the order the files are read in.
    files.sort();

    let mut names = Names::default();
    let (mut written, mut skipped) = (0, 0);
    for path in &files {
        let bytes = std::fs::read(path)?;
        let bom = bytes.starts_with(b"\xEF\xBB\xBF");
        let Ok(text) = std::str::from_utf8(&bytes[if bom { 3 } else { 0 }..]) else {
            // Which bytes are letters is not known, so none can be kept.
            eprintln!("{}: not UTF-8, left out", path.display());
            skipped += 1;
            continue;
        };
        let mut out = if bom {
            b"\xEF\xBB\xBF".to_vec()
        } else {
            Vec::new()
        };
        out.extend_from_slice(sanitise(text, &mut names).as_bytes());
        written += 1;
        // Where the ini was says whose it is; which of Picasa's two names
        // it had does not.
        let old = path.file_name().is_some_and(|name| name == "Picasa.ini");
        let kind = if old { "Picasa" } else { "picasa" };
        std::fs::write(to.join(format!("{written:04}.{kind}.ini")), out)?;
    }

    println!("{written} files written, {skipped} left out");
    println!(
        "{} people, {} accounts, {} ids",
        names.people.len(),
        names.accounts.len(),
        names.ids.len()
    );
    if !names.replaced.is_empty() {
        println!("replaced by their shape, letter for letter:");
        for (what, count) in &names.replaced {
            println!("  {what} ({count})");
        }
    }
    println!("every word written, the names of photos aside:");
    let words: Vec<String> = names
        .words
        .iter()
        .map(|(word, count)| format!("{word} ({count})"))
        .collect();
    println!("  {}", words.join(", "));
    Ok(())
}
