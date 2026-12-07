//! Fuzz target for the parser.
//!
//! The parser doesn't exist yet, so this target only decodes the input. When
//! the parser is implemented, replace the body with the properties from the design
//! notes: parsing never panics, and printing the lossless tree returns the
//! input byte for byte.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    // TODO(parser): let tree = workload::parse(text); assert_eq!(tree.print(), text);
    let _ = text;
});
