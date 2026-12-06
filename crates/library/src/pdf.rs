//! Just enough of PDF for printing photos: pages that hold JPEG pictures,
//! which PDF takes as they are, and outlines filled in black for the text
//! under them. Written by hand because that much is small, and nothing
//! else in the app needs a PDF library.

use std::fmt::Write as _;
use std::io::{self, Write};

use tiny_skia::{Path, PathSegment};

/// The parts of a page, in points from its bottom left corner, as PDF
/// counts them.
#[derive(Default)]
pub(crate) struct Content {
    text: String,
    images: Vec<u32>,
}

impl Content {
    /// Draws the picture `image` (from [`Writer::image`]) in the
    /// rectangle whose bottom left corner is at `x`, `y`.
    pub fn image(&mut self, image: u32, x: f32, y: f32, width: f32, height: f32) {
        if !self.images.contains(&image) {
            self.images.push(image);
        }
        let _ = writeln!(
            self.text,
            "q {width:.2} 0 0 {height:.2} {x:.2} {y:.2} cm /Im{image} Do Q"
        );
    }

    /// Fills an outline in black. `place` turns the outline's own points
    /// into the page's.
    pub fn fill(&mut self, path: &Path, place: impl Fn(f32, f32) -> (f32, f32)) {
        let mut last = (0.0, 0.0);
        let out = &mut self.text;
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(to) => {
                    last = place(to.x, to.y);
                    let _ = writeln!(out, "{:.2} {:.2} m", last.0, last.1);
                }
                PathSegment::LineTo(to) => {
                    last = place(to.x, to.y);
                    let _ = writeln!(out, "{:.2} {:.2} l", last.0, last.1);
                }
                // PDF only has the curve with two control points.
                PathSegment::QuadTo(control, to) => {
                    let control = place(control.x, control.y);
                    let to = place(to.x, to.y);
                    let toward = |from: f32, control: f32| from + (control - from) * 2.0 / 3.0;
                    let _ = writeln!(
                        out,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                        toward(last.0, control.0),
                        toward(last.1, control.1),
                        toward(to.0, control.0),
                        toward(to.1, control.1),
                        to.0,
                        to.1
                    );
                    last = to;
                }
                PathSegment::CubicTo(first, second, to) => {
                    let first = place(first.x, first.y);
                    let second = place(second.x, second.y);
                    last = place(to.x, to.y);
                    let _ = writeln!(
                        out,
                        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                        first.0, first.1, second.0, second.1, last.0, last.1
                    );
                }
                PathSegment::Close => out.push_str("h\n"),
            }
        }
        out.push_str("f\n");
    }
}

const CATALOG: u32 = 1;
const PAGES: u32 = 2;

/// Writes the file from start to end as its parts come, so that only one
/// picture at a time is held in memory.
pub(crate) struct Writer<W: Write> {
    out: W,
    written: u64,
    /// Where each object begins in the file, by its number less one.
    offsets: Vec<u64>,
    pages: Vec<u32>,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> io::Result<Self> {
        let mut writer = Writer {
            out,
            written: 0,
            // The catalogue and the list of pages are written last, when
            // the pages are known, but referred to from the start.
            offsets: vec![0, 0],
            pages: Vec::new(),
        };
        // The second line tells programs that guess that this is not text.
        writer.put(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        Ok(writer)
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn begin(&mut self, number: u32) -> io::Result<()> {
        self.offsets[number as usize - 1] = self.written;
        self.put(format!("{number} 0 obj\n").as_bytes())
    }

    fn object(&mut self, dictionary: &str, stream: Option<&[u8]>) -> io::Result<u32> {
        self.offsets.push(0);
        let number = u32::try_from(self.offsets.len()).unwrap_or(u32::MAX);
        self.begin(number)?;
        self.put(dictionary.as_bytes())?;
        if let Some(stream) = stream {
            self.put(b"\nstream\n")?;
            self.put(stream)?;
            self.put(b"\nendstream")?;
        }
        self.put(b"\nendobj\n")?;
        Ok(number)
    }

    /// Takes a JPEG of three colours as it is.
    pub fn image(&mut self, jpeg: &[u8], width: u32, height: u32) -> io::Result<u32> {
        let dictionary = format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
            jpeg.len()
        );
        self.object(&dictionary, Some(jpeg))
    }

    pub fn page(&mut self, width: f32, height: f32, content: &Content) -> io::Result<()> {
        let stream = content.text.as_bytes();
        let contents = self.object(&format!("<< /Length {} >>", stream.len()), Some(stream))?;
        let mut images = String::new();
        for image in &content.images {
            let _ = write!(images, "/Im{image} {image} 0 R ");
        }
        let page = self.object(
            &format!(
                "<< /Type /Page /Parent {PAGES} 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
                 /Resources << /XObject << {images}>> >> /Contents {contents} 0 R >>"
            ),
            None,
        )?;
        self.pages.push(page);
        Ok(())
    }

    /// Writes what ties the pages together, and returns how many there are.
    pub fn finish(mut self) -> io::Result<usize> {
        let mut kids = String::new();
        for page in &self.pages {
            let _ = write!(kids, "{page} 0 R ");
        }
        let count = self.pages.len();
        self.begin(CATALOG)?;
        self.put(format!("<< /Type /Catalog /Pages {PAGES} 0 R >>\nendobj\n").as_bytes())?;
        self.begin(PAGES)?;
        self.put(format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>\nendobj\n").as_bytes())?;
        let start = self.written;
        let size = self.offsets.len() + 1;
        // Every entry is exactly twenty bytes, which is how they are found.
        let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for offset in &self.offsets {
            let _ = writeln!(table, "{offset:010} 00000 n ");
        }
        let _ = write!(
            table,
            "trailer\n<< /Size {size} /Root {CATALOG} 0 R >>\nstartxref\n{start}\n%%EOF\n"
        );
        self.put(table.as_bytes())?;
        self.out.flush()?;
        Ok(count)
    }
}

/// Reads back what [`Writer`] wrote, as a PDF reader would begin to: from
/// the end to the table of objects, and from the catalogue to the pages.
#[cfg(test)]
pub(crate) mod check {
    fn number_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        let rest = text[text.find(key)? + key.len()..].trim_start();
        Some(rest.split(|c: char| !c.is_ascii_digit()).next().unwrap())
    }

    pub struct Read<'a> {
        bytes: &'a [u8],
        offsets: Vec<usize>,
    }

    impl<'a> Read<'a> {
        pub fn new(bytes: &'a [u8]) -> Self {
            assert!(bytes.starts_with(b"%PDF-1.4\n"));
            assert!(bytes.ends_with(b"%%EOF\n"));
            let text = String::from_utf8_lossy(bytes);
            let tail = &text[text.rfind("startxref").expect("startxref")..];
            let start: usize = tail.lines().nth(1).unwrap().parse().unwrap();
            let table = std::str::from_utf8(&bytes[start..]).expect("a table of text");
            let mut lines = table.lines();
            assert_eq!(lines.next(), Some("xref"));
            let size: usize = lines
                .next()
                .unwrap()
                .strip_prefix("0 ")
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(lines.next(), Some("0000000000 65535 f "));
            let offsets: Vec<usize> = lines
                .by_ref()
                .take(size - 1)
                .map(|line| {
                    assert_eq!(line.len(), 19, "{line:?}");
                    assert!(line.ends_with(" 00000 n "), "{line:?}");
                    line[..10].parse().unwrap()
                })
                .collect();
            assert_eq!(offsets.len(), size - 1);
            assert_eq!(lines.next(), Some("trailer"));
            let trailer = lines.next().unwrap();
            assert_eq!(
                number_after(trailer, "/Size"),
                Some(size.to_string().as_str())
            );
            assert_eq!(number_after(trailer, "/Root"), Some("1"));
            let read = Read { bytes, offsets };
            // Each entry of the table points at the object it says.
            for number in 1..size {
                let object = read.object(number);
                assert!(object.windows(7).any(|w| w == b"endobj\n"), "{number}");
            }
            read
        }

        /// The object's bytes, from after its heading to where the next
        /// thing in the file begins.
        pub fn object(&self, number: usize) -> &'a [u8] {
            let at = self.offsets[number - 1];
            let heading = format!("{number} 0 obj\n");
            assert!(
                self.bytes[at..].starts_with(heading.as_bytes()),
                "object {number} is not at {at}"
            );
            let mut ends: Vec<usize> = self.offsets.iter().copied().filter(|o| *o > at).collect();
            ends.push(self.bytes.len());
            let end = ends.into_iter().min().unwrap();
            &self.bytes[at + heading.len()..end]
        }

        fn dictionary(&self, number: usize) -> String {
            let object = self.object(number);
            let end = object
                .windows(6)
                .position(|w| w == b"stream" || w == b"endobj")
                .unwrap();
            String::from_utf8_lossy(&object[..end]).into_owned()
        }

        /// The numbers of the page objects, in order.
        pub fn pages(&self) -> Vec<usize> {
            let catalog = self.dictionary(1);
            assert!(catalog.contains("/Type /Catalog"), "{catalog}");
            let pages: usize = number_after(&catalog, "/Pages").unwrap().parse().unwrap();
            let list = self.dictionary(pages);
            let kids = &list[list.find('[').unwrap() + 1..list.find(']').unwrap()];
            let kids: Vec<usize> = kids
                .split(" 0 R")
                .filter_map(|kid| kid.trim().parse().ok())
                .collect();
            let count = number_after(&list, "/Count").unwrap();
            assert_eq!(count, kids.len().to_string());
            for kid in &kids {
                assert!(self.dictionary(*kid).contains("/Type /Page "));
            }
            kids
        }

        /// A page's size in points, the pictures it shows as `(object,
        /// pixels, JPEG)`, and what draws it.
        pub fn page(&self, number: usize) -> Page<'a> {
            let page = self.dictionary(number);
            let media = &page[page.find("/MediaBox [").unwrap() + 11..];
            let sizes: Vec<f32> = media[..media.find(']').unwrap()]
                .split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect();
            let contents: usize = number_after(&page, "/Contents").unwrap().parse().unwrap();
            let resources = &page[page.find("/XObject <<").unwrap() + 11..];
            let resources = &resources[..resources.find(">>").unwrap()];
            let images = resources
                .split(" 0 R")
                .filter_map(|entry| entry.split_whitespace().nth(1)?.parse().ok())
                .map(|image: usize| {
                    let dictionary = self.dictionary(image);
                    assert!(dictionary.contains("/Filter /DCTDecode"));
                    let size = |key| number_after(&dictionary, key).unwrap().parse().unwrap();
                    (image, (size("/Width"), size("/Height")), self.stream(image))
                })
                .collect();
            Page {
                size: (sizes[2], sizes[3]),
                images,
                content: String::from_utf8_lossy(self.stream(contents)).into_owned(),
            }
        }

        /// A stream is as long as its dictionary says.
        fn stream(&self, number: usize) -> &'a [u8] {
            let object = self.object(number);
            let dictionary = self.dictionary(number);
            let length: usize = number_after(&dictionary, "/Length")
                .unwrap()
                .parse()
                .unwrap();
            let start = object.windows(7).position(|w| w == b"stream\n").unwrap() + 7;
            assert!(object[start + length..].starts_with(b"\nendstream\nendobj\n"));
            &object[start..start + length]
        }
    }

    pub struct Page<'a> {
        pub size: (f32, f32),
        pub images: Vec<(usize, (u32, u32), &'a [u8])>,
        pub content: String,
    }
}
