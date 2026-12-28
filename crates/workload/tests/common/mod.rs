//! Helpers shared by the conformance runner and the oracle comparer: subset
//! matching of an expected JSON value against an actual one, and the id each
//! diagnostic is reported by.

use workload::Expected;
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

pub(crate) fn expected_id(expected: Expected) -> String {
    let debug = format!("{expected:?}");
    let is_name = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
    let parts = debug
        .strip_suffix(')')
        .and_then(|rest| rest.split_once('('));
    let Some((group, variant)) = parts.filter(|(g, v)| is_name(g) && is_name(v)) else {
        panic!("cannot derive a diagnostic id from `{debug}`; expected the form `Group(Variant)`");
    };
    format!("{}.{}", kebab_case(group), kebab_case(variant))
}

fn kebab_case(name: &str) -> String {
    let mut out = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}
