//! A zero-dependency JSON value representation, parser, and compact formatter.
//!
//! The parser conforms to RFC 8259 with two additional constraints: objects
//! forbid duplicate keys, and arrays and objects may nest at most
//! [`MAX_DEPTH`] levels deep. Numbers preserve their exact token text so no
//! precision is lost.

use std::collections::HashSet;
use std::fmt;

/// The maximum nesting depth for arrays and objects accepted by [`parse`].
pub const MAX_DEPTH: usize = 64;

/// A JSON value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A JSON `null` literal.
    Null,
    /// A JSON boolean (`true` or `false`).
    Bool(bool),
    /// A JSON number.
    Number(Number),
    /// A JSON string.
    String(String),
    /// A JSON array.
    Array(Vec<Value>),
    /// A JSON object.
    Object(Object),
}

impl Value {
    /// Returns the value associated with `key` if `self` is an object
    /// containing it.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(object) => {
                let mut fields = object.fields.iter();
                fields.find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }
}

/// An ordered collection of JSON object fields with unique keys.
///
/// Two objects are equal only when their fields match in both value and order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Object {
    fields: Vec<(String, Value)>,
}

impl Object {
    /// Constructs an object from `fields` in the given order, returning `None`
    /// if any key appears more than once.
    pub fn new(fields: Vec<(String, Value)>) -> Option<Self> {
        let mut seen = HashSet::with_capacity(fields.len());
        let unique = fields.iter().all(|(key, _)| seen.insert(key.as_str()));
        unique.then_some(Self { fields })
    }

    /// The object's key-value pairs in insertion order.
    pub fn fields(&self) -> &[(String, Value)] {
        &self.fields
    }

    /// Iterates mutably over each key-value pair in order, allowing values to
    /// be updated while keeping keys immutable.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Value)> {
        let fields = self.fields.iter_mut();
        fields.map(|(key, value)| (key.as_str(), value))
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Self {
        Self::Number(value.into())
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Number(Number {
            text: value.to_string(),
        })
    }
}

impl From<u64> for Value {
    fn from(value: u64) -> Self {
        Self::Number(value.into())
    }
}

impl From<usize> for Value {
    fn from(value: usize) -> Self {
        Self::Number(Number {
            text: value.to_string(),
        })
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

/// A JSON number stored as its exact token text to avoid precision loss.
///
/// Equality compares token text verbatim, so `1.0` and `1` aren't equal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    text: String,
}

impl Number {
    /// Parses `text` as a single JSON number token (such as `-12`, `0.5`, or
    /// `6e-3`), returning `None` if it isn't an exact match.
    pub fn new(text: &str) -> Option<Self> {
        let mut parser = Parser { text, pos: 0 };
        let number = parser.number().ok()?;
        (parser.pos == text.len()).then_some(number)
    }

    /// The raw JSON number token as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Parses the number as a `u64` if its token consists solely of ASCII
    /// digits and fits within `u64`. Any sign, fraction, or exponent yields
    /// `None` (even for `-0`, `2.0`, or `1e2`).
    pub fn as_u64(&self) -> Option<u64> {
        let digits_only = self.text.bytes().all(|b| b.is_ascii_digit());
        digits_only.then(|| self.text.parse().ok()).flatten()
    }
}

impl From<u32> for Number {
    fn from(value: u32) -> Self {
        Self {
            text: value.to_string(),
        }
    }
}

impl From<u64> for Number {
    fn from(value: u64) -> Self {
        Self {
            text: value.to_string(),
        }
    }
}

/// A diagnostic describing why and where [`parse`] rejected its input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The 1-based line number (split on `\n` only).
    pub line: usize,
    /// The 1-based column offset, measured in Unicode scalar values.
    pub column: usize,
    /// A description of the error (for example, ``expected `:`, found `1` ``).
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for Error {}

/// Parses `text` as a single JSON value, allowing surrounding whitespace.
///
/// # Errors
///
/// Returns the first error encountered in `text`: malformed JSON, a duplicate
/// object key, or nesting deeper than [`MAX_DEPTH`] levels.
pub fn parse(text: &str) -> Result<Value, Error> {
    let mut parser = Parser { text, pos: 0 };
    parser.skip_whitespace();
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.pos < text.len() {
        return Err(parser.expected("the end of the input"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, message: &str) -> Error {
        let before = &self.text[..self.pos];
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        Error {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
            message: message.to_owned(),
        }
    }

    fn expected(&self, what: &str) -> Error {
        let found = self.text[self.pos..]
            .chars()
            .next()
            .map_or("the end of the input".to_owned(), |c| format!("`{c}`"));
        self.error(&format!("expected {what}, found {found}"))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn eat(&mut self, token: &str) -> bool {
        let found = self.text[self.pos..].starts_with(token);
        if found {
            self.pos += token.len();
        }
        found
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, Error> {
        match self.peek() {
            Some(b'{' | b'[') if depth == MAX_DEPTH => Err(self.error(&format!(
                "arrays and objects nest more than {MAX_DEPTH} levels deep"
            ))),
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Value::String),
            Some(b'-' | b'0'..=b'9') => self.number().map(Value::Number),
            _ if self.eat("true") => Ok(Value::Bool(true)),
            _ if self.eat("false") => Ok(Value::Bool(false)),
            _ if self.eat("null") => Ok(Value::Null),
            _ => Err(self.expected("a JSON value")),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, Error> {
        self.pos += 1;
        let mut fields: Vec<(String, Value)> = Vec::new();
        let mut seen = HashSet::new();
        self.skip_whitespace();
        if self.eat("}") {
            return Ok(Value::Object(Object { fields }));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.expected("a key in double quotes"));
            }
            let key_start = self.pos;
            let key = self.string()?;
            if !seen.insert(key.clone()) {
                self.pos = key_start;
                return Err(self.error(&format!("duplicate key `{key}`")));
            }
            self.skip_whitespace();
            if !self.eat(":") {
                return Err(self.expected("`:`"));
            }
            self.skip_whitespace();
            let value = self.value(depth)?;
            fields.push((key, value));
            self.skip_whitespace();
            if self.eat("}") {
                return Ok(Value::Object(Object { fields }));
            }
            if !self.eat(",") {
                return Err(self.expected("`,` or `}`"));
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, Error> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.eat("]") {
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.value(depth)?);
            self.skip_whitespace();
            if self.eat("]") {
                return Ok(Value::Array(items));
            }
            if !self.eat(",") {
                return Err(self.expected("`,` or `]`"));
            }
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.text[self.pos..].chars().next() {
                None => return Err(self.expected("`\"` to close the string")),
                Some('"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some('\\') => {
                    self.pos += 1;
                    out.push(self.escape()?);
                }
                Some(c) if c < ' ' => {
                    return Err(self.expected("a control character written as an escape"));
                }
                Some(c) => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    fn escape(&mut self) -> Result<char, Error> {
        let c = match self.peek() {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                self.pos += 1;
                return self.unicode_escape();
            }
            _ => {
                return Err(
                    self.expected("an escape: `\"`, `\\`, `/`, `b`, `f`, `n`, `r`, `t`, or `u`")
                );
            }
        };
        self.pos += 1;
        Ok(c)
    }

    fn unicode_escape(&mut self) -> Result<char, Error> {
        let start = self.pos;
        let high = self.hex4()?;
        let code = if (0xD800..0xDC00).contains(&high) {
            if !self.eat("\\u") {
                return Err(self.expected("`\\u` and the low half of a surrogate pair"));
            }
            let low = self.hex4()?;
            if !(0xDC00..0xE000).contains(&low) {
                self.pos -= 4;
                return Err(self.error("expected the low half of a surrogate pair"));
            }
            0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
        } else {
            high
        };
        char::from_u32(code).ok_or_else(|| {
            self.pos = start;
            self.error("a low surrogate without a high one before it")
        })
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let digits = self.text.get(self.pos..self.pos + 4);
        let Some(digits) = digits.filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit())) else {
            return Err(self.expected("four hex digits"));
        };
        self.pos += 4;
        Ok(u32::from_str_radix(digits, 16).expect("four hex digits fit in a u32"))
    }

    fn number(&mut self) -> Result<Number, Error> {
        let start = self.pos;
        self.eat("-");
        if !self.eat("0") {
            self.digits("a digit")?;
        }
        if self.eat(".") {
            self.digits("a digit after the decimal point")?;
        }
        if self.eat("e") || self.eat("E") {
            if !self.eat("+") {
                self.eat("-");
            }
            self.digits("a digit in the exponent")?;
        }
        Ok(Number {
            text: self.text[start..self.pos].to_owned(),
        })
    }

    fn digits(&mut self, what: &str) -> Result<(), Error> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.expected(what));
        }
        Ok(())
    }
}

impl fmt::Display for Value {
    /// Formats the value as compact JSON. Passing the output to [`parse`]
    /// round-trips to an equal value unless nesting exceeds [`MAX_DEPTH`]
    /// levels.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Number(number) => f.write_str(number.as_str()),
            Self::String(value) => write_visible_string(f, value),
            Self::Array(items) => {
                f.write_str("[")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Self::Object(object) => {
                f.write_str("{")?;
                for (index, (key, value)) in object.fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    write_visible_string(f, key)?;
                    write!(f, ":{value}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn write_visible_string(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    f.write_str("\"")?;
    for c in text.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\r' => f.write_str("\\r")?,
            '\t' => f.write_str("\\t")?,
            c if c.is_control() || (c.is_whitespace() && c != ' ') => {
                write!(f, "\\u{:04x}", u32::from(c))?;
            }
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    fn number(text: &str) -> Value {
        Value::Number(Number::new(text).expect("the text is a JSON number"))
    }

    fn object(fields: Vec<(String, Value)>) -> Value {
        Value::Object(Object::new(fields).expect("no key is repeated"))
    }

    #[test]
    fn parses_every_kind_of_value() {
        let text = r#" { "a": [null, true, false, 0, 7, 18446744073709551615], "b": {"c": "d"}, "e": [ ], "f": { } } "#;
        let items = vec![
            Value::Null,
            Value::Bool(true),
            Value::Bool(false),
            number("0"),
            number("7"),
            number("18446744073709551615"),
        ];
        let expected = object(vec![
            ("a".to_owned(), Value::Array(items)),
            ("b".to_owned(), object(vec![("c".to_owned(), string("d"))])),
            ("e".to_owned(), Value::Array(vec![])),
            ("f".to_owned(), object(vec![])),
        ]);
        assert_eq!(parse(text), Ok(expected));
    }

    #[test]
    fn parses_every_form_of_number_and_keeps_its_token() {
        let tokens = [
            "0",
            "-0",
            "41",
            "-905",
            "0.125",
            "-3.50",
            "8e3",
            "8E3",
            "2e+11",
            "7.25E-4",
            "-0.0e0",
            "123456789012345678901234567890",
            "0.1000000000000000000000000001",
        ];
        for token in tokens {
            let value = parse(&format!(" {token} ")).expect(token);
            assert_eq!(value, number(token));
            assert_eq!(value.to_string(), token);
        }
    }

    #[test]
    fn numbers_equal_only_when_their_tokens_do() {
        assert_ne!(number("1"), number("1.0"));
        assert_ne!(number("100"), number("1e2"));
        assert_ne!(number("0"), number("-0"));
        assert_ne!(
            number("9007199254740993"),
            number("9007199254740992"),
            "no precision is lost to a float"
        );
    }

    #[test]
    fn parses_string_escapes() {
        let text = r#""\" \\ \/ \b \f \n \r \t \u00e9 \uD83D\udc3b é""#;
        let expected = "\" \\ / \u{8} \u{c} \n \r \t é 🐻 é";
        assert_eq!(parse(text), Ok(string(expected)));
    }

    #[test]
    fn rejects_malformed_input_at_its_position() {
        let cases = [
            (
                "",
                "line 1, column 1: expected a JSON value, found the end of the input",
            ),
            ("nul", "line 1, column 1: expected a JSON value, found `n`"),
            ("[1 2]", "line 1, column 4: expected `,` or `]`, found `2`"),
            ("[1,]", "line 1, column 4: expected a JSON value, found `]`"),
            (
                "[\n  1,\n  x\n]",
                "line 3, column 3: expected a JSON value, found `x`",
            ),
            (
                "{a: 1}",
                "line 1, column 2: expected a key in double quotes, found `a`",
            ),
            (r#"{"a" 1}"#, "line 1, column 6: expected `:`, found `1`"),
            (
                r#"{"a": 1 "b": 2}"#,
                "line 1, column 9: expected `,` or `}`, found `\"`",
            ),
            (
                r#"{"a": 1, "a": 2}"#,
                "line 1, column 10: duplicate key `a`",
            ),
            (
                r#"{"a": }"#,
                "line 1, column 7: expected a JSON value, found `}`",
            ),
            (
                r#"{"a: 1}"#,
                "line 1, column 8: expected `\"` to close the string, found the end of the input",
            ),
            (
                "1 2",
                "line 1, column 3: expected the end of the input, found `2`",
            ),
            (
                r#""abc"#,
                "line 1, column 5: expected `\"` to close the string, found the end of the input",
            ),
            (
                "\"a\tb\"",
                "line 1, column 3: expected a control character written as an escape, found `\t`",
            ),
            (
                r#""\x""#,
                "line 1, column 3: expected an escape: `\"`, `\\`, `/`, `b`, `f`, `n`, `r`, `t`, or `u`, found `x`",
            ),
            (
                r#""\u12""#,
                "line 1, column 4: expected four hex digits, found `1`",
            ),
            (
                r#""\udc3b""#,
                "line 1, column 4: a low surrogate without a high one before it",
            ),
            (
                r#""\ud83d x""#,
                "line 1, column 8: expected `\\u` and the low half of a surrogate pair, found ` `",
            ),
            (
                r#""\ud83d\u12""#,
                "line 1, column 10: expected four hex digits, found `1`",
            ),
            (
                r#""\ud83d\u0041""#,
                "line 1, column 10: expected the low half of a surrogate pair",
            ),
        ];
        for (text, message) in cases {
            let error = parse(text).expect_err(text);
            assert_eq!(error.to_string(), message, "{text:?}");
        }
    }

    #[test]
    fn rejects_a_malformed_number_at_its_position() {
        let cases = [
            (
                "01",
                "line 1, column 2: expected the end of the input, found `1`",
            ),
            ("[-012]", "line 1, column 4: expected `,` or `]`, found `1`"),
            (
                "-",
                "line 1, column 2: expected a digit, found the end of the input",
            ),
            ("[-a]", "line 1, column 3: expected a digit, found `a`"),
            ("--4", "line 1, column 2: expected a digit, found `-`"),
            ("+4", "line 1, column 1: expected a JSON value, found `+`"),
            (".5", "line 1, column 1: expected a JSON value, found `.`"),
            (
                "6.",
                "line 1, column 3: expected a digit after the decimal point, found the end of the input",
            ),
            (
                "[6.e2]",
                "line 1, column 4: expected a digit after the decimal point, found `e`",
            ),
            (
                "6.5.1",
                "line 1, column 4: expected the end of the input, found `.`",
            ),
            (
                "9e",
                "line 1, column 3: expected a digit in the exponent, found the end of the input",
            ),
            (
                "9E+",
                "line 1, column 4: expected a digit in the exponent, found the end of the input",
            ),
            (
                "9e-x",
                "line 1, column 4: expected a digit in the exponent, found `x`",
            ),
            (
                "9e+-1",
                "line 1, column 4: expected a digit in the exponent, found `-`",
            ),
        ];
        for (text, message) in cases {
            let error = parse(text).expect_err(text);
            assert_eq!(error.to_string(), message, "{text:?}");
        }
    }

    #[test]
    fn an_error_has_its_line_column_and_message() {
        let error = parse("[\n  \"é\", x]").expect_err("`x` is not a JSON value");
        let expected = Error {
            line: 2,
            column: 8,
            message: "expected a JSON value, found `x`".to_owned(),
        };
        assert_eq!(error, expected);
        assert_eq!(
            error.to_string(),
            "line 2, column 8: expected a JSON value, found `x`"
        );
    }

    fn nested(depth: usize, innermost: &str) -> String {
        let mut text = String::new();
        for level in 0..depth {
            text.push_str(if level % 2 == 0 { "[" } else { "{\"k\":" });
        }
        text.push_str(innermost);
        for level in (0..depth).rev() {
            text.push(if level % 2 == 0 { ']' } else { '}' });
        }
        text
    }

    #[test]
    fn accepts_arrays_and_objects_nested_up_to_the_limit() {
        for innermost in ["1", "[]", "{}"] {
            let depth = MAX_DEPTH - usize::from(innermost != "1");
            let text = nested(depth, innermost);
            let value = parse(&text).expect(&text);
            assert_eq!(value.to_string(), text);
        }
    }

    #[test]
    fn rejects_arrays_and_objects_nested_past_the_limit() {
        let message = "arrays and objects nest more than 64 levels deep";
        for innermost in ["[]", "{}", "[1]"] {
            let error = parse(&nested(MAX_DEPTH, innermost)).expect_err(innermost);
            assert_eq!((error.line, error.column), (1, 1 + 6 * (MAX_DEPTH / 2)));
            assert_eq!(error.message, message);
        }
    }

    #[test]
    fn deep_input_does_not_overflow_a_small_stack() {
        let small_stack = 512 * 1024;
        let run = std::thread::Builder::new()
            .stack_size(small_stack)
            .spawn(|| {
                let deepest = parse(&nested(MAX_DEPTH, "\"leaf\"")).expect("within the limit");
                let printed = deepest.to_string();
                assert_eq!(parse(&printed), Ok(deepest));
                let error = parse(&"[{\"k\":".repeat(500_000)).expect_err("past the limit");
                assert_eq!(error.column, 1 + 6 * (MAX_DEPTH / 2));
            })
            .expect("the thread starts");
        run.join().expect("parsing deep input does not overflow");
    }

    #[test]
    fn prints_compact_json_that_parses_back() {
        let text = r#"{"k": [1, 25, 0, -2.5e-3, "a b", null, true, false], "empty": [{}, []]}"#;
        let value = parse(text).expect("the input is valid JSON");
        let printed = value.to_string();
        assert_eq!(
            printed,
            r#"{"k":[1,25,0,-2.5e-3,"a b",null,true,false],"empty":[{},[]]}"#
        );
        assert_eq!(parse(&printed), Ok(value));
    }

    #[test]
    fn prints_whitespace_other_than_a_space_as_an_escape() {
        let value = string("a b\tc\nd\re\u{a0}f\u{1}g \"q\" \\");
        let printed = value.to_string();
        assert_eq!(printed, r#""a b\tc\nd\re\u00a0f\u0001g \"q\" \\""#);
        assert_eq!(parse(&printed), Ok(value));
    }

    struct FailingWriter {
        writes: usize,
        fail_at: usize,
    }

    impl fmt::Write for FailingWriter {
        fn write_str(&mut self, _: &str) -> fmt::Result {
            let index = self.writes;
            self.writes += 1;
            if index == self.fail_at {
                Err(fmt::Error)
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn printing_returns_the_error_of_any_failed_write() {
        let fields = vec![
            ("q\u{1}".to_owned(), string("\"\\\n\r\t\u{2028}x")),
            ("n".to_owned(), Value::Array(vec![Value::Null, true.into()])),
        ];
        let value = Value::Array(vec![object(fields), number("-1.5")]);
        let mut counter = FailingWriter {
            writes: 0,
            fail_at: usize::MAX,
        };
        fmt::write(&mut counter, format_args!("{value}")).expect("no write fails");
        for fail_at in 0..counter.writes {
            let mut writer = FailingWriter { writes: 0, fail_at };
            let printed = fmt::write(&mut writer, format_args!("{value}"));
            assert_eq!(printed, Err(fmt::Error), "failing write {fail_at}");
        }
    }

    #[test]
    fn gets_a_key_of_an_object_only() {
        let object = parse(r#"{"a": 1}"#).expect("the input is valid JSON");
        assert_eq!(object.get("a"), Some(&number("1")));
        assert_eq!(object.get("b"), None);
        assert_eq!(Value::Array(vec![]).get("a"), None);
    }

    #[test]
    fn an_object_is_made_only_from_fields_with_no_key_twice() {
        let field = |key: &str, value: u32| (key.to_owned(), Value::from(value));
        let fields = vec![field("sled", 1), field("Sled", 2), field("", 3)];
        let object = Object::new(fields.clone()).expect("the keys differ");
        assert_eq!(object.fields(), fields);
        let value = Value::Object(object);
        assert_eq!(parse(&value.to_string()), Ok(value));
        let repeated = [
            vec![field("sled", 1), field("sled", 1)],
            vec![field("sled", 1), field("yoke", 2), field("sled", 3)],
        ];
        for with_repeat in repeated {
            assert_eq!(Object::new(with_repeat.clone()), None, "{with_repeat:?}");
        }
        assert_eq!(Object::new(vec![]), Some(Object::default()));
    }

    #[test]
    fn the_values_of_an_object_can_be_changed() {
        let fields = vec![
            ("sled".to_owned(), 1_u32.into()),
            ("yoke".to_owned(), Value::Null),
        ];
        let mut object = Object::new(fields).expect("the keys differ");
        for (key, value) in object.iter_mut() {
            *value = key.into();
        }
        let printed = Value::Object(object).to_string();
        assert_eq!(printed, r#"{"sled":"sled","yoke":"yoke"}"#);
    }

    #[test]
    fn a_number_is_made_only_from_exactly_one_number_token() {
        for token in ["0", "-0", "12", "-3.25", "4e9", "5E-2", "6.5e+1"] {
            let number = Number::new(token).expect(token);
            assert_eq!(number.as_str(), token);
        }
        let not_numbers = [
            "", " 1", "1 ", "+1", "-", "01", "1.", ".5", "1e", "1e+", "1.5.2", "0x1f", "NaN", "1,",
        ];
        for text in not_numbers {
            assert_eq!(Number::new(text), None, "{text:?}");
        }
    }

    #[test]
    fn reads_a_number_as_a_u64_only_when_it_is_written_as_one() {
        let cases = [
            ("0", Some(0)),
            ("42", Some(42)),
            ("18446744073709551615", Some(u64::MAX)),
            ("18446744073709551616", None),
            ("-0", None),
            ("-7", None),
            ("3.0", None),
            ("3e0", None),
        ];
        for (token, expected) in cases {
            let number = Number::new(token).expect(token);
            assert_eq!(number.as_u64(), expected, "{token}");
        }
    }

    #[test]
    fn makes_a_number_from_an_unsigned_integer() {
        assert_eq!(Number::from(0_u32).as_str(), "0");
        assert_eq!(Number::from(u32::MAX).as_u64(), Some(u64::from(u32::MAX)));
        assert_eq!(Number::from(u64::MAX).as_u64(), Some(u64::MAX));
    }

    #[test]
    fn makes_a_value_from_a_rust_value() {
        let values = Value::Array(vec![
            true.into(),
            3_u32.into(),
            u64::MAX.into(),
            9_usize.into(),
            "a\"b".into(),
            String::from("c").into(),
            None::<bool>.into(),
            Some("d").into(),
        ]);
        assert_eq!(
            values.to_string(),
            r#"[true,3,18446744073709551615,9,"a\"b","c",null,"d"]"#
        );
    }
}
