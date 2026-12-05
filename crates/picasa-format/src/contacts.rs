//! `contacts.xml`: Picasa's central list of the people it knows.
//!
//! Lives in Picasa's data folder, at `Picasa2/contacts/contacts.xml`, and
//! holds the current name for each contact id used in `faces=` entries:
//!
//! ```xml
//! <contacts>
//!  <contact id="aebed1e9054a1d9e" name="Toya" modified_time="..." local_contact="1"/>
//! </contacts>
//! ```
//!
//! Folder ini files carry their own copy of the names, but only as of the
//! last time Picasa wrote them, so this file is the authority after a rename.

use std::collections::BTreeMap;

#[must_use]
pub fn parse(xml: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for element in xml.split("<contact ").skip(1) {
        let element = element.split('>').next().unwrap_or("");
        if let (Some(id), Some(name)) = (attribute(element, "id"), attribute(element, "name")) {
            let name = unescape(name);
            if !name.trim().is_empty() {
                out.insert(id.to_owned(), name.trim().to_owned());
            }
        }
    }
    out
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = element;
    loop {
        let at = rest.find(name)?;
        let after = &rest[at + name.len()..];
        // A whole attribute name, not the tail of another one.
        let starts_word = at == 0 || rest[..at].ends_with(char::is_whitespace);
        if starts_word && let Some(value) = after.strip_prefix("=\"") {
            return value.split('"').next();
        }
        rest = after;
    }
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#')?.parse().ok())
                .and_then(char::from_u32),
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_and_entities() {
        let xml = r#"<contacts>
 <contact id="aa11" name="Pepa Escriv&#xE0;" modified_time="2023-09-03T18:43:24+02:00" local_contact="1"/>
 <contact name="Tom &amp; Jerry &unknown; &quot;x&quot;" id="bb22"/>
 <contact id="cc33" name="  " local_contact="1"/>
 <contact display_name="wrong" id="dd44" name="Right"/>
</contacts>"#;
        let contacts = parse(xml);
        assert_eq!(contacts.len(), 3);
        assert_eq!(contacts["aa11"], "Pepa Escrivà");
        assert_eq!(contacts["bb22"], "Tom & Jerry &unknown; \"x\"");
        assert_eq!(contacts["dd44"], "Right");
    }
}
