#![no_main]
//! Below the server's lines a stranger may write whatever they want: the
//! verdict does not change. The first byte chooses after which server line
//! their part begins.
use libfuzzer_sys::fuzz_target;
use mail_provenance_fuzz::{BANK, SHOP, proven};

const FORGED: &str = include_str!("../../samples/header-continuation.eml");
const REAL: &str = include_str!("../../samples/dkimok-real.eml");

fuzz_target!(|data: &[u8]| {
    let Some((choice, rest)) = data.split_first() else {
        return;
    };
    for (sample, bank, shop) in [(FORGED, false, false), (REAL, false, true)] {
        let from =
            ["X-Spam-Result:", "X-Spam-Score:", "Return-Path:", "From:"][usize::from(choice % 4)];
        let end = sample.find(&format!("\n{from}")).unwrap() + 1;
        let mut raw = sample.as_bytes()[..end].to_vec();
        raw.extend_from_slice(rest);
        assert_eq!(proven(&raw, BANK), bank);
        assert_eq!(proven(&raw, SHOP), shop);
    }
});
