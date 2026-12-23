#![no_main]
//! What `prove_by` proves, the cross reader must read too.
use libfuzzer_sys::fuzz_target;
use mail_provenance_fuzz::{US, cross_reader, domains, proven};

fuzz_target!(|raw: &[u8]| {
    for domain in domains(raw) {
        if proven(raw, &domain) {
            assert!(cross_reader(raw, US, &domain), "{domain}");
        }
    }
});
