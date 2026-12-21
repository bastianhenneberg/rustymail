#![no_main]
//! Was `prove_by` beweist, muss auch der Gegenleser lesen.
use libfuzzer_sys::fuzz_target;
use mail_beweis_fuzz::{WIR, bekannte_luecke, bewiesen, domains, gegenleser};

fuzz_target!(|roh: &[u8]| {
    for domain in domains(roh) {
        if bewiesen(roh, &domain) && !bekannte_luecke(roh) {
            assert!(gegenleser(roh, WIR, &domain), "{domain}");
        }
    }
});
