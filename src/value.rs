//! Runtime SQL values and comparison helpers.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Str(String),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (Value::Str(a), Value::Str(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Value::Null => {}
            Value::Int(i) => i.hash(state),
            Value::Float(f) => f.to_bits().hash(state),
            Value::Str(s) => s.hash(state),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => write!(f, "NULL"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(v) => {
                let s = format!("{v}");
                write!(f, "{s}")
            }
            Value::Str(s) => write!(f, "{s}"),
        }
    }
}

impl Value {
    pub fn as_display_bytes(&self) -> Option<Vec<u8>> {
        match self {
            Value::Null => None,
            Value::Int(i) => Some(i.to_string().into_bytes()),
            Value::Float(v) => Some(format!("{v}").into_bytes()),
            Value::Str(s) => Some(s.as_bytes().to_vec()),
        }
    }

pub fn to_json(&self) -> crate::json::Json {
        match self {
            Value::Null => crate::json::Json::Null,
            Value::Int(i) => crate::json::Json::Int(*i),
            Value::Float(v) => crate::json::Json::Number(*v),
            Value::Str(s) => crate::json::Json::String(s.clone()),
        }
    }

    pub fn from_json(v: &crate::json::Json) -> Value {
        match v {
            crate::json::Json::Null => Value::Null,
            crate::json::Json::Bool(b) => Value::Int(if *b { 1 } else { 0 }),
            crate::json::Json::Int(i) => Value::Int(*i),
            crate::json::Json::Number(n) => {
                if *n == (*n as i64) as f64 {
                    Value::Int(*n as i64)
                } else {
                    Value::Float(*n)
                }
            }
            crate::json::Json::String(s) => Value::Str(s.clone()),
            other => Value::Str(other.to_string()),
        }
    }
}

pub fn to_number(v: &Value) -> Option<f64> {
    match v {
        Value::Null => None,
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Str(s) => s.trim().parse::<f64>().ok().or(Some(0.0)),
    }
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Str(s) => !s.is_empty() && s != "0",
    }
}

/// MySQL-ish three-way compare. `None` means NULL / unknown.
pub fn cmp_values(a: &Value, b: &Value) -> Option<i32> {
    if matches!(a, Value::Null) || matches!(b, Value::Null) {
        return None;
    }
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y) as i32),
        (Value::Float(x), Value::Float(y)) => Some(partial_cmp_f64(*x, *y)),
        (Value::Int(x), Value::Float(y)) => Some(partial_cmp_f64(*x as f64, *y)),
        (Value::Float(x), Value::Int(y)) => Some(partial_cmp_f64(*x, *y as f64)),
        (Value::Str(x), Value::Str(y)) => {
            if let (Ok(fx), Ok(fy)) = (x.parse::<f64>(), y.parse::<f64>()) {
                Some(partial_cmp_f64(fx, fy))
            } else {
                Some(x.cmp(y) as i32)
            }
        }
        (Value::Str(x), other) => {
            if let Ok(fx) = x.parse::<f64>() {
                to_number(other).map(|fy| partial_cmp_f64(fx, fy))
            } else {
                Some(x.cmp(&other.to_string()) as i32)
            }
        }
        (other, Value::Str(y)) => {
            if let Ok(fy) = y.parse::<f64>() {
                to_number(other).map(|fx| partial_cmp_f64(fx, fy))
            } else {
                Some(other.to_string().cmp(y) as i32)
            }
        }
        _ => {
            let na = to_number(a)?;
            let nb = to_number(b)?;
            Some(partial_cmp_f64(na, nb))
        }
    }
}

fn partial_cmp_f64(a: f64, b: f64) -> i32 {
    match a.partial_cmp(&b) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Greater) => 1,
        _ => 0,
    }
}

pub fn like_match(text: &str, pattern: &str) -> bool {
    like_rec(
        text.to_lowercase().as_bytes(),
        pattern.to_lowercase().as_bytes(),
    )
}

fn like_rec(text: &[u8], pat: &[u8]) -> bool {
    let mut ti = 0;
    let mut pi = 0;
    let mut star_p: Option<usize> = None;
    let mut star_t = 0;
    while ti < text.len() {
        if pi < pat.len() {
            if pat[pi] == b'\\' && pi + 1 < pat.len() {
                if text[ti] == pat[pi + 1] {
                    ti += 1;
                    pi += 2;
                    continue;
                }
            } else if pat[pi] == b'_' || pat[pi] == text[ti] {
                ti += 1;
                pi += 1;
                continue;
            } else if pat[pi] == b'%' {
                star_p = Some(pi);
                star_t = ti;
                pi += 1;
                continue;
            }
        }
        if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
            continue;
        }
        return false;
    }
    while pi < pat.len() && pat[pi] == b'%' {
        pi += 1;
    }
    pi == pat.len()
}

pub fn as_intish(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(*f as i64),
        Value::Str(s) => s.trim().parse::<f64>().ok().map(|f| f as i64),
        Value::Null => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_percent() {
        assert!(like_match("hello", "h%"));
        assert!(like_match("hello", "%lo"));
        assert!(like_match("hello", "%ell%"));
        assert!(!like_match("hello", "x%"));
        assert!(like_match("ab", "_b"));
    }

    #[test]
    fn cmp_ints() {
        assert_eq!(cmp_values(&Value::Int(1), &Value::Int(2)), Some(-1));
        assert_eq!(cmp_values(&Value::Null, &Value::Int(1)), None);
    }
}
