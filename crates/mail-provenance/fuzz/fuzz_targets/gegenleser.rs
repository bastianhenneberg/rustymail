#![no_main]
//! Was `prove_by` beweist, muss auch der Gegenleser lesen.
use libfuzzer_sys::fuzz_target;
use mail_provenance_fuzz::{WIR, bewiesen, domains, gegenleser};

fuzz_target!(|roh: &[u8]| {
    for domain in domains(roh) {
        if bewiesen(roh, &domain) {
            assert!(gegenleser(roh, WIR, &domain), "{domain}");
        }
    }
});
