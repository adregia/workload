//! A JSON value, a parser for it and a compact printer, so the conformance
//! suite needs no dependency.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(u64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

pub(crate) fn parse(text: &str) -> Result<Json, String> {
    let mut parser = Parser { text, pos: 0 };
    parser.skip_whitespace();
    let value = parser.value()?;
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
    fn error(&self, message: &str) -> String {
        let before = &self.text[..self.pos];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        let column = before[line_start..].chars().count() + 1;
        format!("line {line}, column {column}: {message}")
    }

    fn expected(&self, what: &str) -> String {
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

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ if self.eat("true") => Ok(Json::Bool(true)),
            _ if self.eat("false") => Ok(Json::Bool(false)),
            _ if self.eat("null") => Ok(Json::Null),
            _ => Err(self.expected("a JSON value")),
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut fields: Vec<(String, Json)> = Vec::new();
        self.skip_whitespace();
        if self.eat("}") {
            return Ok(Json::Object(fields));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.expected("a key in double quotes"));
            }
            let key_start = self.pos;
            let key = self.string()?;
            if fields.iter().any(|(k, _)| *k == key) {
                self.pos = key_start;
                return Err(self.error(&format!("duplicate key `{key}`")));
            }
            self.skip_whitespace();
            if !self.eat(":") {
                return Err(self.expected("`:`"));
            }
            self.skip_whitespace();
            let value = self.value()?;
            fields.push((key, value));
            self.skip_whitespace();
            if self.eat("}") {
                return Ok(Json::Object(fields));
            }
            if !self.eat(",") {
                return Err(self.expected("`,` or `}`"));
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.eat("]") {
            return Ok(Json::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.value()?);
            self.skip_whitespace();
            if self.eat("]") {
                return Ok(Json::Array(items));
            }
            if !self.eat(",") {
                return Err(self.expected("`,` or `]`"));
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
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

    fn escape(&mut self) -> Result<char, String> {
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
                    self.expected("an escape: `\"`, `\\`, `/`, `b`, `f`, `n`, `r`, `t` or `u`")
                );
            }
        };
        self.pos += 1;
        Ok(c)
    }

    fn unicode_escape(&mut self) -> Result<char, String> {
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

    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.pos..self.pos + 4);
        let Some(digits) = digits.filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit())) else {
            return Err(self.expected("four hex digits"));
        };
        self.pos += 4;
        Ok(u32::from_str_radix(digits, 16).expect("four hex digits fit in a u32"))
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        let whole =
            (self.eat("0") || self.digits()) && !matches!(self.peek(), Some(b'.' | b'e' | b'E'));
        let number = whole.then(|| self.text[start..self.pos].parse().ok());
        number.flatten().map(Json::Number).ok_or_else(|| {
            self.pos = start;
            self.error(
                "expected a whole number from 0 to 18446744073709551615, written in digits only",
            )
        })
    }

    fn digits(&mut self) -> bool {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos > start
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Number(value) => write!(f, "{value}"),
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
            Self::Object(fields) => {
                f.write_str("{")?;
                for (index, (key, value)) in fields.iter().enumerate() {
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

    fn string(text: &str) -> Json {
        Json::String(text.to_owned())
    }

    #[test]
    fn parses_every_kind_of_value() {
        let text = r#" { "a": [null, true, false, 0, 7, 18446744073709551615], "b": {"c": "d"}, "e": [ ], "f": { } } "#;
        let numbers = [0, 7, u64::MAX].map(Json::Number);
        let mut items = vec![Json::Null, Json::Bool(true), Json::Bool(false)];
        items.extend(numbers);
        let expected = Json::Object(vec![
            ("a".to_owned(), Json::Array(items)),
            (
                "b".to_owned(),
                Json::Object(vec![("c".to_owned(), string("d"))]),
            ),
            ("e".to_owned(), Json::Array(vec![])),
            ("f".to_owned(), Json::Object(vec![])),
        ]);
        assert_eq!(parse(text), Ok(expected));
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
                "1 2",
                "line 1, column 3: expected the end of the input, found `2`",
            ),
            (
                "01",
                "line 1, column 2: expected the end of the input, found `1`",
            ),
            ("-3", "line 1, column 1: expected a whole number"),
            ("2.5", "line 1, column 1: expected a whole number"),
            ("[1, 1.0]", "line 1, column 5: expected a whole number"),
            (
                "3.0000000000000001",
                "line 1, column 1: expected a whole number",
            ),
            ("1e-400", "line 1, column 1: expected a whole number"),
            ("3E2", "line 1, column 1: expected a whole number"),
            (
                "18446744073709551616",
                "line 1, column 1: expected a whole number",
            ),
            (
                r#""abc"#,
                "line 1, column 5: expected `\"` to close the string",
            ),
            (
                "\"a\tb\"",
                "line 1, column 3: expected a control character written as an escape",
            ),
            (r#""\x""#, "line 1, column 3: expected an escape"),
            (r#""\u12""#, "line 1, column 4: expected four hex digits"),
            (
                r#""\udc3b""#,
                "line 1, column 4: a low surrogate without a high one before it",
            ),
            (
                r#""\ud83d x""#,
                "line 1, column 8: expected `\\u` and the low half of a surrogate pair",
            ),
            (
                r#""\ud83d\u0041""#,
                "line 1, column 10: expected the low half of a surrogate pair",
            ),
        ];
        for (text, message) in cases {
            let error = parse(text).expect_err(text);
            assert!(error.starts_with(message), "{text:?} gave {error:?}");
        }
    }

    #[test]
    fn prints_compact_json_that_parses_back() {
        let text = r#"{"k": [1, 25, 0, "a b", null, true, false], "empty": [{}, []]}"#;
        let value = parse(text).expect("the input is valid JSON");
        let printed = value.to_string();
        assert_eq!(
            printed,
            r#"{"k":[1,25,0,"a b",null,true,false],"empty":[{},[]]}"#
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

    #[test]
    fn gets_a_key_of_an_object_only() {
        let object = parse(r#"{"a": 1}"#).expect("the input is valid JSON");
        assert_eq!(object.get("a"), Some(&Json::Number(1)));
        assert_eq!(object.get("b"), None);
        assert_eq!(Json::Array(vec![]).get("a"), None);
    }
}
