//! A JSON reader and string encoder, for what the debugging protocol sends and expects.
//!
//! This is the one parser in the plugin that sees bytes off a socket, so it caps nesting and
//! length instead of trusting the input, and it is fuzzed in the tests below.

use std::fmt::{self, Write};

const MAX_DEPTH: usize = 64;
const MAX_LENGTH: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// Always finite.
    Number(f64),
    String(String),
    Array(Vec<Value>),
    /// In document order. These are small, so a lookup is a scan.
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_array(&self) -> &[Value] {
        match self {
            Value::Array(items) => items,
            _ => &[],
        }
    }

    /// The number, if it is a whole one that fits. Every protocol number used as an id goes
    /// through this.
    pub fn as_id(&self) -> Option<i32> {
        match self {
            Value::Number(n) if n.fract() == 0.0 && (*n as i32) as f64 == *n => Some(*n as i32),
            _ => None,
        }
    }

    pub fn str(&self, key: &str) -> &str {
        self.get(key).and_then(Value::as_str).unwrap_or("")
    }
}

#[derive(Debug, PartialEq)]
pub struct Error {
    what: &'static str,
    offset: usize,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at offset {}", self.what, self.offset)
    }
}

pub fn parse(text: &str) -> Result<Value, Error> {
    let mut parser = Parser { text, at: 0 };
    if text.len() > MAX_LENGTH {
        return Err(parser.error("document too large"));
    }
    let value = parser.value(0)?;
    parser.skip_whitespace();
    if parser.at != text.len() {
        return Err(parser.error("trailing data"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn error(&self, what: &'static str) -> Error {
        Error {
            what,
            offset: self.at,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, Error> {
        if self.text.as_bytes()[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("unknown literal"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, Error> {
        if depth >= MAX_DEPTH {
            return Err(self.error("nested too deep"));
        }
        self.skip_whitespace();
        match self.peek() {
            None => Err(self.error("unexpected end")),
            Some(b'"') => self.string().map(Value::String),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(_) => self.number(),
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, Error> {
        self.at += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.eat(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.skip_whitespace();
            if self.eat(b']') {
                return Ok(Value::Array(items));
            }
            if !self.eat(b',') {
                return Err(self.error("expected , or ]"));
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, Error> {
        self.at += 1;
        let mut members = Vec::new();
        self.skip_whitespace();
        if self.eat(b'}') {
            return Ok(Value::Object(members));
        }
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            self.skip_whitespace();
            if !self.eat(b':') {
                return Err(self.error("expected :"));
            }
            members.push((key, self.value(depth + 1)?));
            self.skip_whitespace();
            if self.eat(b'}') {
                return Ok(Value::Object(members));
            }
            if !self.eat(b',') {
                return Err(self.error("expected , or }"));
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<Value, Error> {
        let start = self.at;
        self.eat(b'-');
        let whole = self.at;
        let digits = self.digits();
        if digits == 0 || (digits > 1 && self.text.as_bytes()[whole] == b'0') {
            return Err(self.error("malformed number"));
        }
        if self.eat(b'.') && self.digits() == 0 {
            return Err(self.error("malformed number"));
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            if self.digits() == 0 {
                return Err(self.error("malformed number"));
            }
        }
        // 1e999 is well formed and parses to infinity. Refusing it here is what lets the rest of
        // the plugin rely on every number being finite.
        match self.text[start..self.at].parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(Value::Number(n)),
            _ => Err(self.error("number out of range")),
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        if !self.eat(b'"') {
            return Err(self.error("expected a string"));
        }
        let mut out = String::new();
        loop {
            // Copy the run up to the next byte that means something. Those are all ASCII, so
            // both ends of the run are character boundaries.
            let start = self.at;
            while matches!(self.peek(), Some(b) if b != b'"' && b != b'\\' && b >= 0x20) {
                self.at += 1;
            }
            out.push_str(&self.text[start..self.at]);

            match self.peek() {
                None => return Err(self.error("unterminated string")),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    out.push(self.escape()?);
                }
                Some(_) => return Err(self.error("raw control character")),
            }
        }
    }

    fn escape(&mut self) -> Result<char, Error> {
        let kind = self
            .peek()
            .ok_or_else(|| self.error("unterminated escape"))?;
        self.at += 1;
        Ok(match kind {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex4()?;
                if !(0xd800..0xdc00).contains(&high) {
                    // A lone low surrogate has no character, and neither does a high one below.
                    return Ok(char::from_u32(high).unwrap_or(char::REPLACEMENT_CHARACTER));
                }
                let after_high = self.at;
                if self.eat(b'\\') && self.eat(b'u') {
                    let low = self.hex4()?;
                    if (0xdc00..0xe000).contains(&low) {
                        let code = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                        return Ok(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
                    }
                }
                self.at = after_high;
                char::REPLACEMENT_CHARACTER
            }
            _ => return Err(self.error("unknown escape")),
        })
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let mut code = 0;
        for _ in 0..4 {
            let digit = self.peek().and_then(|b| char::from(b).to_digit(16));
            code = code << 4 | digit.ok_or_else(|| self.error("bad \\u escape"))?;
            self.at += 1;
        }
        Ok(code)
    }
}

/// Quotes a string for a JSON document. U+2028 and U+2029 are escaped too: the result is pasted
/// into a JavaScript expression, where not every parser takes them for string characters.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_protocol_sends() {
        let v = parse(
            r#" {"id":3,"result":{"frameTree":{"frame":{"id":"A\u00e9","url":"x"},"n":[1,-2.5e1,true,null]}}} "#,
        )
        .unwrap();
        assert_eq!(v.get("id").unwrap().as_id(), Some(3));
        let tree = v.get("result").unwrap().get("frameTree").unwrap();
        assert_eq!(tree.get("frame").unwrap().str("id"), "A\u{e9}");
        assert_eq!(tree.get("frame").unwrap().str("missing"), "");
        assert_eq!(
            tree.get("n").unwrap().as_array(),
            [
                Value::Number(1.0),
                Value::Number(-25.0),
                Value::Bool(true),
                Value::Null
            ]
        );
    }

    #[test]
    fn surrogates() {
        let read = |t: &str| parse(t).unwrap().as_str().unwrap().to_owned();
        assert_eq!(read(r#""\ud83d\ude00""#), "\u{1f600}");
        assert_eq!(read(r#""\ud83d""#), "\u{fffd}");
        assert_eq!(read(r#""\ude00x""#), "\u{fffd}x");
        assert_eq!(read(r#""\ud83d\u0041""#), "\u{fffd}A");
    }

    #[test]
    fn refuses_what_is_not_json() {
        for bad in [
            "",
            " ",
            "{",
            "[",
            "[1,]",
            "[1 2]",
            "{\"a\"}",
            "{\"a\":}",
            "{a:1}",
            "{\"a\":1,}",
            "tru",
            "nul",
            "01",
            "-",
            "1.",
            ".5",
            "+1",
            "1e",
            "1e999",
            "-1e999",
            "NaN",
            "\"",
            "\"\\x\"",
            "\"\\u12\"",
            "\"\\u12g4\"",
            "\"\n\"",
            "1 2",
            "[]]",
            "\u{feff}1",
        ] {
            assert!(parse(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn nesting_is_capped_and_not_by_the_stack() {
        assert!(parse(&format!("{}{}", "[".repeat(64), "]".repeat(64))).is_ok());
        assert!(parse(&format!("{}{}", "[".repeat(65), "]".repeat(65))).is_err());
        assert!(parse(&"[".repeat(1_000_000)).is_err());
        assert!(parse(&"{\"a\":".repeat(1_000_000)).is_err());
    }

    #[test]
    fn ids_are_whole_and_in_range() {
        let id = |t: &str| parse(t).unwrap().as_id();
        assert_eq!(id("7"), Some(7));
        assert_eq!(id("-2147483648"), Some(i32::MIN));
        assert_eq!(id("2147483648"), None);
        assert_eq!(id("1e300"), None);
        assert_eq!(id("1.5"), None);
        assert_eq!(id("\"7\""), None);
    }

    #[test]
    fn quoting_round_trips() {
        let nasty = "a\"b\\c\n\r\t\u{0}\u{1f}\u{2028}\u{2029}\u{e9}\u{1f600}</script>";
        let quoted = quote(nasty);
        assert!(!quoted.contains(['\u{2028}', '\u{2029}', '\n']));
        assert_eq!(parse(&quoted).unwrap().as_str(), Some(nasty));
    }

    /// Mutated and spliced documents. Nothing here may panic, and whatever is accepted has to
    /// survive being quoted again. `FUZZ_ITERATIONS` runs it for longer.
    #[test]
    fn fuzz() {
        let seeds: [&[u8]; 5] = [
            br#"{"id":1,"result":{"frameTree":{"frame":{"id":"F","url":"https://a/"},"childFrames":[{"frame":{}}]}}}"#,
            br#"[{"webSocketDebuggerUrl":"ws://127.0.0.1:13172/devtools/page/AB"},null,true,-0.5e-3]"#,
            br#""\ud83d\ude00 \u2028 \"\\\/\b\f\n\r\t""#,
            br#"{"exceptionDetails":{"text":"Uncaught","exception":{"description":"Error: x\n at y"}}}"#,
            b"[[[[[[[[[[[[[[[[1e308]]]]]]]]]]]]]]]]",
        ];
        let rounds = std::env::var("FUZZ_ITERATIONS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(200_000u32);
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        for _ in 0..rounds {
            let mut doc = seeds[next(seeds.len())].to_vec();
            for _ in 0..=next(6) {
                let at = next(doc.len().max(1)).min(doc.len());
                match next(4) {
                    0 if at < doc.len() => doc[at] = next(256) as u8,
                    1 => doc.insert(at, br#"{}[]":,\u0eE-+."#[next(15)]),
                    2 => doc.truncate(at),
                    _ => {
                        let other = seeds[next(seeds.len())];
                        doc.extend_from_slice(&other[next(other.len())..]);
                    }
                }
            }
            let text = String::from_utf8_lossy(&doc);
            if let Ok(Value::String(s)) = parse(&text) {
                assert_eq!(parse(&quote(&s)), Ok(Value::String(s)));
            }
        }
    }
}
