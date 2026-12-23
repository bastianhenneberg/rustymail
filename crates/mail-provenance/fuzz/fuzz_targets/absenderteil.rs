#![no_main]
//! Unter die Zeilen des Servers darf ein Fremder schreiben, was er will: Das
//! Urteil ändert sich nicht. Das erste Byte wählt, nach welcher Zeile des
//! Servers sein Teil beginnt.
use libfuzzer_sys::fuzz_target;
use mail_provenance_fuzz::{BANK, LADEN, bewiesen};

const FALSCH: &str = include_str!("../../proben/kopf-fortsetzung.eml");
const ECHT: &str = include_str!("../../proben/dkimok-echt.eml");

fuzz_target!(|daten: &[u8]| {
    let Some((wahl, rest)) = daten.split_first() else {
        return;
    };
    for (probe, bank, laden) in [(FALSCH, false, false), (ECHT, false, true)] {
        let ab =
            ["X-Spam-Result:", "X-Spam-Score:", "Return-Path:", "From:"][usize::from(wahl % 4)];
        let ende = probe.find(&format!("\n{ab}")).unwrap() + 1;
        let mut roh = probe.as_bytes()[..ende].to_vec();
        roh.extend_from_slice(rest);
        assert_eq!(bewiesen(&roh, BANK), bank);
        assert_eq!(bewiesen(&roh, LADEN), laden);
    }
});
