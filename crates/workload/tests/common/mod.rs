//! Subset matching of an expected JSON value against an actual one, shared by
//! the conformance runner and the oracle comparer.

use workload::json::Value;

pub(crate) fn match_expectation(
    expected: &Value,
    actual: &Value,
    path: &str,
    messages: &mut Vec<String>,
) {
    match (expected, actual) {
        (Value::Object(expected_object), Value::Object(actual_object)) => {
            for (key, expected_field) in expected_object.fields() {
                let at = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                match actual.get(key) {
                    Some(actual) => match_expectation(expected_field, actual, &at, messages),
                    None => {
                        let fields = actual_object.fields().iter();
                        let keys: Vec<_> = fields.map(|(k, _)| k.as_str()).collect();
                        messages.push(format!(
                            "{at}: no such key in the output; the keys here are {}",
                            keys.join(", ")
                        ));
                    }
                }
            }
        }
        (Value::Array(expected_items), Value::Array(actual_items))
            if expected_items.len() == actual_items.len() =>
        {
            for (index, (expected_item, actual_item)) in
                expected_items.iter().zip(actual_items).enumerate()
            {
                match_expectation(expected_item, actual_item, &format!("{path}[{index}]"), messages);
            }
        }
        (Value::Array(expected_items), Value::Array(actual_items)) => messages.push(format!(
            "{path}: expected length {}, actual length {}\n  expected: {expected}\n  actual:   {actual}",
            expected_items.len(),
            actual_items.len()
        )),
        _ if expected == actual => {}
        _ => messages.push(format!(
            "{path}: values differ\n  expected: {expected}\n  actual:   {actual}"
        )),
    }
}
