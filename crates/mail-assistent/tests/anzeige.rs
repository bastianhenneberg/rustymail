//! Unsichtbares steht hier genauso ausgeschrieben wie bei den Vorschlägen
//! aus nanohive (`nanohive_zugang::anzeige`). Die Liste ist dort und hier
//! abgeschrieben, weil diese Kiste ohne nanohive-zugang bauen soll; dieser
//! Test merkt, wenn sie auseinanderlaufen.

use mail_assistent::bereinigen;
use nanohive_zugang::anzeige::ausgeschrieben;

/// Richtungszeichen und Steuerzeichen nimmt `bereinigen` heraus, statt sie
/// auszuschreiben. Für alle anderen Zeichen muss dasselbe herauskommen.
/// Zeilenumbruch und Tabulator bleiben bei beiden.
fn dreht_oder_steuert(zeichen: char) -> bool {
    (zeichen.is_control() && !matches!(zeichen, '\n' | '\t'))
        || matches!(zeichen,
            '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{206F}')
}

#[test]
fn unsichtbares_wie_bei_nanohive() {
    let mut verglichen = 0;
    for code in 0..=0x10FFFF_u32 {
        let Some(zeichen) = char::from_u32(code) else {
            continue;
        };
        if dreht_oder_steuert(zeichen) {
            assert_eq!(bereinigen(&zeichen.to_string()), "", "U+{code:04X}");
            continue;
        }
        let text = format!("a{zeichen}b");
        assert_eq!(bereinigen(&text), ausgeschrieben(&text), "U+{code:04X}");
        verglichen += 1;
    }
    assert!(verglichen > 1_000_000);
}
