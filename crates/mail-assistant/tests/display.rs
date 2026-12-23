//! Unsichtbares wird ausgeschrieben wie bei den Vorschlägen aus nanohive
//! (Stand 22.12.2026, damals `nanohive_zugang::anzeige`). Die Tabelle hier
//! ist eine feste Abschrift, unabhängig von der in `src/pruefung.rs`: Ändert
//! sich dort ein Bereich, wird dieser Test rot, und die Änderung ist eine
//! Entscheidung, kein Versehen.

use mail_assistant::sanitize;

/// Ausgeschrieben als `<U+XXXX>`.
const ESCAPED: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x0600, 0x0605),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200D),
    (0x2028, 0x2029),
    (0x2060, 0x2065),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// Entfernt: Richtungszeichen und Steuerzeichen außer Zeilenumbruch und
/// Tabulator.
const REMOVED: &[(u32, u32)] = &[
    (0x0000, 0x0008),
    (0x000B, 0x001F),
    (0x007F, 0x009F),
    (0x061C, 0x061C),
    (0x200E, 0x200F),
    (0x202A, 0x202E),
    (0x2066, 0x206F),
];

fn in_table(table: &[(u32, u32)], code: u32) -> bool {
    table.iter().any(|(from, to)| (*from..=*to).contains(&code))
}

#[test]
fn invisible_chars_match_fixed_table() {
    let (mut escaped, mut removed, mut kept) = (0, 0, 0);
    for code in 0..=0x10FFFF_u32 {
        let Some(char_count) = char::from_u32(code) else {
            continue;
        };
        // \r fasst `bereinigen` mit \n zusammen; das prüft ein eigener Test.
        if char_count == '\r' {
            continue;
        }
        let expected = if in_table(REMOVED, code) {
            removed += 1;
            "ab".to_owned()
        } else if in_table(ESCAPED, code) {
            escaped += 1;
            format!("a<U+{code:04X}>b")
        } else {
            kept += 1;
            format!("a{char_count}b")
        };
        assert_eq!(
            sanitize(&format!("a{char_count}b")),
            expected,
            "U+{code:04X}"
        );
    }
    assert_eq!((escaped, removed), (4191, 80));
    assert!(kept > 1_000_000);
}
