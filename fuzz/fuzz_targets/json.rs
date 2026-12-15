#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::json;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(value) = json::parse(text) else {
        return;
    };
    let printed = value.to_string();
    assert_eq!(json::parse(&printed), Ok(value), "{text:?}");
});
