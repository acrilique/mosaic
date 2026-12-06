//! Parsing never fails: lines that are not understood are kept verbatim.
//! Writing an unmodified document reproduces the input bytes, provided the
//! file used one line-ending style throughout (mixed endings are normalised
//! to the first one seen).

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    name: String,
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq)]
enum Entry {
    KeyValue { key: String, value: String },
    Other(String),
}

impl Section {
    fn new(name: &str) -> Self {
        Section {
            name: name.to_owned(),
            entries: Vec::new(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find_map(|e| match e {
            Entry::KeyValue { key: k, value } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    pub fn set(&mut self, key: &str, value: &str) {
        for e in &mut self.entries {
            if let Entry::KeyValue { key: k, value: v } = e
                && k == key
            {
                value.clone_into(v);
                return;
            }
        }
        self.entries.push(Entry::KeyValue {
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|e| !matches!(e, Entry::KeyValue { key: k, .. } if k == key));
        self.entries.len() != before
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().filter_map(|e| match e {
            Entry::KeyValue { key, value } => Some((key.as_str(), value.as_str())),
            Entry::Other(_) => None,
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    /// The same entries under another name: how a photo's record follows
    /// the photo when it is renamed or moved.
    #[must_use]
    pub fn renamed(mut self, name: &str) -> Self {
        name.clone_into(&mut self.name);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Encoding {
    Utf8,
    /// Not valid UTF-8: each byte is mapped to the char with the same code,
    /// which round-trips exactly. (Text in the 0x80..0xA0 range may display
    /// wrongly if the file was really Windows-1252.)
    Latin1,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IniDocument {
    preamble: Vec<String>,
    sections: Vec<Section>,
    crlf: bool,
    trailing_newline: bool,
    bom: bool,
    encoding: Encoding,
}

impl Default for IniDocument {
    /// An empty document in the style Picasa writes on Windows.
    fn default() -> Self {
        IniDocument {
            preamble: Vec::new(),
            sections: Vec::new(),
            crlf: true,
            trailing_newline: true,
            bom: false,
            encoding: Encoding::Utf8,
        }
    }
}

impl IniDocument {
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        let (bom, bytes) = match bytes.strip_prefix(b"\xEF\xBB\xBF") {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let (text, encoding) = match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_owned(), Encoding::Utf8),
            Err(_) => (bytes.iter().map(|&b| b as char).collect(), Encoding::Latin1),
        };

        let mut lines: Vec<&str> = text.split('\n').collect();
        let trailing_newline = lines.last() == Some(&"");
        if trailing_newline {
            lines.pop();
        }
        let crlf = lines.first().is_some_and(|l| l.ends_with('\r'));

        let mut doc = IniDocument {
            preamble: Vec::new(),
            sections: Vec::new(),
            crlf,
            trailing_newline: trailing_newline || text.is_empty(),
            bom,
            encoding,
        };

        for line in lines {
            let line = line.strip_suffix('\r').unwrap_or(line);
            // File names may contain brackets, so the name runs to the last `]`.
            if line.len() >= 2 && line.starts_with('[') && line.ends_with(']') {
                doc.sections.push(Section::new(&line[1..line.len() - 1]));
                continue;
            }
            let entry = match line.split_once('=') {
                Some((key, value)) => Entry::KeyValue {
                    key: key.to_owned(),
                    value: value.to_owned(),
                },
                None => Entry::Other(line.to_owned()),
            };
            match (doc.sections.last_mut(), entry) {
                (Some(section), entry) => section.entries.push(entry),
                (None, Entry::KeyValue { key, value }) => {
                    doc.preamble.push(format!("{key}={value}"));
                }
                (None, Entry::Other(raw)) => doc.preamble.push(raw),
            }
        }
        doc
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let mut lines: Vec<String> = self.preamble.clone();
        for section in &self.sections {
            lines.push(format!("[{}]", section.name));
            for entry in &section.entries {
                lines.push(match entry {
                    Entry::KeyValue { key, value } => format!("{key}={value}"),
                    Entry::Other(raw) => raw.clone(),
                });
            }
        }
        let mut text = lines.join(eol);
        if self.trailing_newline && !lines.is_empty() {
            text.push_str(eol);
        }

        let mut out = Vec::with_capacity(text.len() + 3);
        if self.bom {
            out.extend_from_slice(b"\xEF\xBB\xBF");
        }
        // A Latin-1 file stays Latin-1 unless an edit added a char it can't hold.
        if self.encoding == Encoding::Latin1 && text.chars().all(|c| (c as u32) < 256) {
            out.extend(text.chars().map(|c| c as u8));
        } else {
            out.extend_from_slice(text.as_bytes());
        }
        out
    }

    pub fn sections(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter()
    }

    #[must_use]
    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn section_mut(&mut self, name: &str) -> Option<&mut Section> {
        self.sections.iter_mut().find(|s| s.name == name)
    }

    pub fn section_or_insert(&mut self, name: &str) -> &mut Section {
        let index = if let Some(i) = self.sections.iter().position(|s| s.name == name) {
            i
        } else {
            self.sections.push(Section::new(name));
            self.sections.len() - 1
        };
        &mut self.sections[index]
    }

    pub fn remove_section(&mut self, name: &str) -> bool {
        let before = self.sections.len();
        self.sections.retain(|s| s.name != name);
        self.sections.len() != before
    }

    pub fn take_section(&mut self, name: &str) -> Option<Section> {
        let index = self.sections.iter().position(|s| s.name == name)?;
        Some(self.sections.remove(index))
    }

    /// Takes the place of a section of the same name, if there is one.
    pub fn put_section(&mut self, section: Section) {
        match self.sections.iter_mut().find(|s| s.name == section.name) {
            Some(existing) => *existing = section,
            None => self.sections.push(section),
        }
    }

    pub fn sections_mut(&mut self) -> impl Iterator<Item = &mut Section> {
        self.sections.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_odd_input() {
        for input in [
            &b""[..],
            b"stray line\n[a]\nk=v\n\n; comment\n[b]",
            b"\xEF\xBB\xBF[a]\r\nk=v=w\r\n",
            b"[caf\xE9.jpg]\r\nstar=yes\r\n",
            b"[a [1].jpg]\nk=\n",
        ] {
            assert_eq!(IniDocument::parse(input).to_bytes(), input);
        }
    }

    #[test]
    fn set_and_remove() {
        let mut doc = IniDocument::parse(b"[a]\nk=1\nother=2\n");
        doc.section_mut("a").unwrap().set("k", "3");
        doc.section_or_insert("b").set("x", "y");
        assert!(doc.section_mut("a").unwrap().remove("other"));
        assert_eq!(doc.to_bytes(), b"[a]\nk=3\n[b]\nx=y\n");
    }
}
