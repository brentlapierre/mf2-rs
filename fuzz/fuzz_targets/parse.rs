//! Parses any text.
//!
//! The parser must return a message or an error for every input, and never panic, overflow the stack or hang.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(source) = std::str::from_utf8(data) {
        let _ = mf2_rs::parse(source);
    }
});
