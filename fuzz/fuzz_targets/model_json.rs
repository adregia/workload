#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::json::{self, Value};
use workload::model::Program;

fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = (fields.iter())
                .map(|(key, value)| (key.clone(), sorted(value)))
                .collect();
            fields.sort_by(|(a, _), (b, _)| a.cmp(b));
            Value::Object(fields)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

fn reversed(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let fields = fields.iter().rev();
            Value::Object(fields.map(|(k, v)| (k.clone(), reversed(v))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let program = Program::from_tree(&workload::parse(text).tree);
    let value = program.to_json();
    assert_eq!(Program::from_json(&value), Ok(program.clone()), "{text:?}");
    assert_eq!(
        Program::from_json(&reversed(&value)),
        Ok(program),
        "{text:?}"
    );
    let Ok(value) = json::parse(text) else {
        return;
    };
    if let Ok(program) = Program::from_json(&value) {
        assert_eq!(sorted(&program.to_json()), sorted(&value), "{text:?}");
    }
});
