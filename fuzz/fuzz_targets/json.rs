#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::CompletedWorkout;
use workload::json;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(value) = json::parse(text) else {
        return;
    };
    let printed = value.to_string();
    assert_eq!(json::parse(&printed).as_ref(), Ok(&value), "{text:?}");
    if let Ok(workout) = CompletedWorkout::from_json(&value) {
        let decoded = CompletedWorkout::from_json(&workout.to_json());
        assert_eq!(decoded.as_ref(), Ok(&workout), "{text:?}");
    }
});
