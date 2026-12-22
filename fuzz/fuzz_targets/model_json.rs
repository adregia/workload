#![no_main]

use libfuzzer_sys::fuzz_target;
use workload::ParseMode;
use workload::json::{self, Object, Value};
use workload::model::Program;

fn object(fields: Vec<(String, Value)>) -> Value {
    Value::Object(Object::new(fields).expect("no key is repeated"))
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = (fields.fields().iter())
                .map(|(key, value)| (key.clone(), sorted(value)))
                .collect();
            fields.sort_by(|(a, _), (b, _)| a.cmp(b));
            object(fields)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

fn reversed(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let fields = fields.fields().iter().rev();
            object(fields.map(|(k, v)| (k.clone(), reversed(v))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for mode in [ParseMode::Strict, ParseMode::Extended] {
        let program = Program::from_tree(&workload::parse_with_mode(text, mode).tree);
        let value = program.to_json();
        assert_eq!(Program::from_json(&value), Ok(program.clone()), "{text:?}");
        assert_eq!(
            Program::from_json(&reversed(&value)),
            Ok(program),
            "{text:?}"
        );
    }
    let Ok(value) = json::parse(text) else {
        return;
    };
    if let Ok(program) = Program::from_json(&value) {
        assert_eq!(sorted(&program.to_json()), sorted(&value), "{text:?}");
    }
});
