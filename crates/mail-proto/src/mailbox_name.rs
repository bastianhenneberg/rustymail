//! Folder names on the wire: modified UTF-7 (RFC 3501, 5.1.3).
//!
//! IMAP writes "Müller" as `M&APw-ller` and "&" as `&-`. Only the name a
//! person reads is decoded. The path stays as the server sent it, because
//! that is what the server is addressed with.

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::general_purpose::{GeneralPurpose, NO_PAD};

const BASE64: GeneralPurpose = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);

/// The readable form of a name from the server. A name that is not valid
/// modified UTF-7 is returned as it is: some servers and programs store
/// plain UTF-8 or a bare "&", and showing that beats showing nothing.
pub(crate) fn decode(wire: &str) -> String {
    try_decode(wire).unwrap_or_else(|| wire.to_owned())
}

fn try_decode(wire: &str) -> Option<String> {
    let mut name = String::with_capacity(wire.len());
    let mut rest = wire;
    while let Some((plain, shifted)) = rest.split_once('&') {
        name.push_str(plain);
        let (encoded, after) = shifted.split_once('-')?;
        if encoded.is_empty() {
            name.push('&');
        } else {
            let bytes = BASE64.decode(encoded).ok()?;
            let (units, []) = bytes.as_chunks::<2>() else {
                return None;
            };
            for char in char::decode_utf16(units.iter().map(|unit| u16::from_be_bytes(*unit))) {
                // A line break has no place in a folder list.
                name.push(char.ok().filter(|char| !char.is_control())?);
            }
        }
        rest = after;
    }
    name.push_str(rest);
    Some(name)
}

/// The form in which the server takes a name a person chose.
pub(crate) fn encode(name: &str) -> String {
    let mut wire = String::with_capacity(name.len());
    let mut shifted = Vec::new();
    for char in name.chars() {
        if matches!(char, ' '..='~') {
            unshift(&mut wire, &mut shifted);
            wire.push(char);
            if char == '&' {
                wire.push('-');
            }
        } else {
            for unit in char.encode_utf16(&mut [0; 2]) {
                shifted.extend(unit.to_be_bytes());
            }
        }
    }
    unshift(&mut wire, &mut shifted);
    wire
}

/// Writes the characters collected so far as one base64 section.
fn unshift(wire: &mut String, shifted: &mut Vec<u8>) {
    if !shifted.is_empty() {
        wire.push('&');
        BASE64.encode_string(&*shifted, wire);
        wire.push('-');
        shifted.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    /// The right-hand sides are written out, not computed with `encode`.
    const PAIRS: [(&str, &str); 8] = [
        ("INBOX", "INBOX"),
        ("Müller", "M&APw-ller"),
        ("Ärger & Co", "&AMQ-rger &- Co"),
        ("Entwürfe", "Entw&APw-rfe"),
        // A surrogate pair.
        ("🚀 Reisen", "&2D3egA- Reisen"),
        // The example of RFC 3501.
        ("~peter/mail/台北/日本語", "~peter/mail/&U,BTFw-/&ZeVnLIqe-"),
        // Modified base64 has "," in place of "/".
        ("ￏ", "&,88-"),
        ("&", "&-"),
    ];

    #[test]
    fn names_are_read_and_written_as_rfc_3501_says() {
        for (name, wire) in PAIRS {
            assert_eq!(decode(wire), name);
            assert_eq!(encode(name), wire);
        }
    }

    /// Plain UTF-8, a bare "&", a section without an end, half a character,
    /// half a surrogate pair, a line break.
    #[test]
    fn what_is_not_modified_utf_7_stays_as_it_is() {
        for wire in [
            "Müller",
            "Ärger & Co",
            "R&D-Team",
            "M&APw",
            "x&AP-y",
            "x&2D0-y",
            "x&AAo-y",
        ] {
            assert_eq!(decode(wire), wire);
        }
    }

    /// A name that looks encoded is a name too.
    #[test]
    fn a_name_that_looks_encoded_survives_the_round_trip() {
        assert_eq!(encode("M&APw-ller"), "M&-APw-ller");
        assert_eq!(decode("M&-APw-ller"), "M&APw-ller");
    }
}
