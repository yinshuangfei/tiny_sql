//! Minimal JSON subset (object/array/string/number/bool/null).

use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Int(i64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    pub fn as_object(&self) -> Option<&BTreeMap<String, Json>> {
        match self {
            Json::Object(m) => Some(m),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&Vec<Json>> {
        match self {
            Json::Array(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Int(i) => Some(*i),
            Json::Number(n) => Some(*n as i64),
            Json::Bool(b) => Some(if *b { 1 } else { 0 }),
            _ => None,
        }
    }
    pub fn as_u64(&self) -> Option<u64> {
        self.as_i64().and_then(|i| if i >= 0 { Some(i as u64) } else { None })
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn get(&self, k: &str) -> Option<&Json> {
        self.as_object().and_then(|m| m.get(k))
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_json(self, f)
    }
}

fn write_json(v: &Json, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match v {
        Json::Null => write!(f, "null"),
        Json::Bool(b) => write!(f, "{b}"),
        Json::Int(i) => write!(f, "{i}"),
        Json::Number(n) => write!(f, "{n}"),
        Json::String(s) => {
            write!(f, "\"")?;
            for c in s.chars() {
                match c {
                    '"' => write!(f, "\\\"")?,
                    '\\' => write!(f, "\\\\")?,
                    '\n' => write!(f, "\\n")?,
                    '\r' => write!(f, "\\r")?,
                    '\t' => write!(f, "\\t")?,
                    c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
                    c => write!(f, "{c}")?,
                }
            }
            write!(f, "\"")
        }
        Json::Array(a) => {
            write!(f, "[")?;
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    write!(f, ",")?;
                }
                write_json(x, f)?;
            }
            write!(f, "]")
        }
        Json::Object(m) => {
            write!(f, "{{")?;
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    write!(f, ",")?;
                }
                write_json(&Json::String(k.clone()), f)?;
                write!(f, ":")?;
                write_json(val, f)?;
            }
            write!(f, "}}")
        }
    }
}

pub fn parse(s: &str) -> Result<Json, String> {
    let mut p = Parser {
        chars: s.chars().collect(),
        i: 0,
    };
    let v = p.parse_value()?;
    p.skip();
    if p.i < p.chars.len() {
        return Err("trailing json".into());
    }
    Ok(v)
}

struct Parser {
    chars: Vec<char>,
    i: usize,
}

impl Parser {
    fn skip(&mut self) {
        while self.i < self.chars.len() && self.chars[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }
    fn parse_value(&mut self) -> Result<Json, String> {
        self.skip();
        match self.peek() {
            Some('n') => self.kw("null", Json::Null),
            Some('t') => self.kw("true", Json::Bool(true)),
            Some('f') => self.kw("false", Json::Bool(false)),
            Some('"') => Ok(Json::String(self.parse_string()?)),
            Some('[') => self.parse_array(),
            Some('{') => self.parse_object(),
            Some(c) if c == '-' || c.is_ascii_digit() => self.parse_number(),
            other => Err(format!("unexpected {other:?}")),
        }
    }
    fn kw(&mut self, word: &str, v: Json) -> Result<Json, String> {
        for c in word.chars() {
            if self.bump() != Some(c) {
                return Err(format!("expected {word}"));
            }
        }
        Ok(v)
    }
    fn parse_string(&mut self) -> Result<String, String> {
        if self.bump() != Some('"') {
            return Err("expected string".into());
        }
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return Err("unterminated string".into()),
                Some('"') => return Ok(out),
                Some('\\') => match self.bump() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let mut h = String::new();
                        for _ in 0..4 {
                            h.push(self.bump().ok_or("bad unicode")?);
                        }
                        let cp = u32::from_str_radix(&h, 16).map_err(|_| "bad unicode")?;
                        out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    }
                    Some(c) => out.push(c),
                    None => return Err("bad escape".into()),
                },
                Some(c) => out.push(c),
            }
        }
    }
    fn parse_number(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.peek() == Some('-') {
            self.i += 1;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.i += 1;
        }
        let mut is_float = false;
        if self.peek() == Some('.') {
            is_float = true;
            self.i += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            self.i += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.i += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let raw: String = self.chars[start..self.i].iter().collect();
        if is_float {
            Ok(Json::Number(raw.parse().map_err(|_| "bad float")?))
        } else {
            Ok(Json::Int(raw.parse().map_err(|_| "bad int")?))
        }
    }
    fn parse_array(&mut self) -> Result<Json, String> {
        self.bump();
        let mut a = Vec::new();
        self.skip();
        if self.peek() == Some(']') {
            self.bump();
            return Ok(Json::Array(a));
        }
        loop {
            a.push(self.parse_value()?);
            self.skip();
            match self.bump() {
                Some(',') => continue,
                Some(']') => return Ok(Json::Array(a)),
                _ => return Err("expected , or ]".into()),
            }
        }
    }
    fn parse_object(&mut self) -> Result<Json, String> {
        self.bump();
        let mut m = BTreeMap::new();
        self.skip();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(Json::Object(m));
        }
        loop {
            self.skip();
            let k = self.parse_string()?;
            self.skip();
            if self.bump() != Some(':') {
                return Err("expected :".into());
            }
            let v = self.parse_value()?;
            m.insert(k, v);
            self.skip();
            match self.bump() {
                Some(',') => continue,
                Some('}') => return Ok(Json::Object(m)),
                _ => return Err("expected , or }".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let j = parse(r#"{"a":1,"b":[true,null,"x"]}"#).unwrap();
        let s = j.to_string();
        let j2 = parse(&s).unwrap();
        assert_eq!(j2.get("a").and_then(|x| x.as_i64()), Some(1));
    }
}
