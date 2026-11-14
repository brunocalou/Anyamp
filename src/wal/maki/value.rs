//! MAKI values and the conversions between them.

use std::rc::Rc;

/// An object's handle. Handles are never reused, so a destroyed object's
/// handle stays invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjId(pub u32);

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Void,
    Int(i32),
    Float(f32),
    Double(f64),
    Bool(i32),
    Str(Rc<str>),
    Obj(Option<ObjId>),
}

/// A variable's declared type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Void,
    Int,
    Float,
    Double,
    Bool,
    Str,
    /// An object of a host class (its index in the class table).
    Obj(u16),
}

/// C's `atoi`: leading spaces, a sign, digits; 0 if none.
pub fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (neg, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let mut n: i64 = 0;
    for c in digits.bytes().take_while(u8::is_ascii_digit) {
        n = (n * 10 + (c - b'0') as i64).min(i64::from(i32::MAX) + 1);
    }
    let n = if neg { -n } else { n };
    n.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// C's `atof`: the longest numeric prefix; 0 if none.
pub fn atof(s: &str) -> f64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut end = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut seen_exp = false;
    while end < b.len() {
        match b[end] {
            b'0'..=b'9' => seen_digit = true,
            b'.' if !seen_dot && !seen_exp => seen_dot = true,
            b'e' | b'E' if seen_digit && !seen_exp => {
                seen_exp = true;
                if matches!(b.get(end + 1), Some(b'+' | b'-')) {
                    end += 1;
                }
            }
            _ => break,
        }
        end += 1;
    }
    let mut text = &s[..end];
    while !text.is_empty() && text.parse::<f64>().is_err() {
        text = &text[..text.len() - 1];
    }
    text.parse().unwrap_or(0.0)
}

impl Value {
    pub fn str(s: impl AsRef<str>) -> Self {
        Value::Str(Rc::from(s.as_ref()))
    }

    pub fn obj(id: ObjId) -> Self {
        Value::Obj(Some(id))
    }

    pub fn null() -> Self {
        Value::Obj(None)
    }

    pub fn bool(b: bool) -> Self {
        Value::Bool(b as i32)
    }

    pub fn as_int(&self) -> i32 {
        match self {
            Value::Void | Value::Obj(_) => 0,
            Value::Int(i) | Value::Bool(i) => *i,
            Value::Float(f) => *f as i32,
            Value::Double(d) => *d as i32,
            Value::Str(s) => atoi(s),
        }
    }

    pub fn as_f64(&self) -> f64 {
        match self {
            Value::Void | Value::Obj(_) => 0.0,
            Value::Int(i) => *i as f64,
            Value::Bool(i) => (*i != 0) as i32 as f64,
            Value::Float(f) => *f as f64,
            Value::Double(d) => *d,
            Value::Str(s) => atof(s),
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Value::Void => false,
            Value::Int(i) | Value::Bool(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Double(d) => *d != 0.0,
            Value::Str(s) => {
                let l = s.trim().to_ascii_lowercase();
                match l.as_str() {
                    "true" | "t" => true,
                    "false" | "f" => false,
                    _ => atoi(&l) != 0,
                }
            }
            Value::Obj(o) => o.is_some(),
        }
    }

    /// The text of a value; numbers as C's printf would.
    pub fn as_string(&self) -> String {
        match self {
            Value::Void => String::new(),
            Value::Int(i) | Value::Bool(i) => i.to_string(),
            Value::Float(f) => format!("{f:.6}"),
            Value::Double(d) => format!("{d:e}"),
            Value::Str(s) => s.to_string(),
            Value::Obj(_) => String::new(),
        }
    }

    pub fn as_obj(&self) -> Option<ObjId> {
        match self {
            Value::Obj(o) => *o,
            _ => None,
        }
    }

    /// The value converted for a variable of type `ty` (objects are
    /// checked by the caller).
    pub fn convert(&self, ty: Ty) -> Value {
        match ty {
            Ty::Void => self.clone(),
            Ty::Int => Value::Int(self.as_int()),
            Ty::Float => Value::Float(self.as_f64() as f32),
            Ty::Double => Value::Double(self.as_f64()),
            Ty::Bool => Value::Bool(self.as_bool() as i32),
            Ty::Str => match self {
                Value::Str(_) => self.clone(),
                other => Value::str(other.as_string()),
            },
            Ty::Obj(_) => match self {
                Value::Obj(o) => Value::Obj(*o),
                _ => Value::null(),
            },
        }
    }

    /// JIZ/JNZ's test: the raw low 32 bits of the payload.
    pub fn raw_nonzero(&self) -> bool {
        match self {
            Value::Void => false,
            Value::Int(i) | Value::Bool(i) => *i != 0,
            Value::Float(f) => f.to_bits() != 0,
            Value::Double(d) => (d.to_bits() as u32) != 0,
            Value::Str(_) => true,
            Value::Obj(o) => o.is_some(),
        }
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Float(_) | Value::Double(_) | Value::Bool(_))
    }

    /// The same kind of value as `self`, holding integer `n`.
    pub fn int_like(&self, n: i32) -> Value {
        match self {
            Value::Float(_) => Value::Float(n as f32),
            Value::Double(_) => Value::Double(n as f64),
            Value::Bool(_) => Value::Bool(n),
            _ => Value::Int(n),
        }
    }

    /// Comparison driven by the left operand's type; `None` when the
    /// types cannot be ordered.
    pub fn compare(&self, b: &Value) -> Option<std::cmp::Ordering> {
        match self {
            Value::Int(a) => Some(a.cmp(&b.as_int())),
            Value::Float(a) => a.partial_cmp(&(b.as_f64() as f32)),
            Value::Double(a) => a.partial_cmp(&b.as_f64()),
            Value::Bool(a) => Some((*a != 0).cmp(&b.as_bool())),
            Value::Str(a) => match b {
                Value::Str(bs) => Some(a.encode_utf16().cmp(bs.encode_utf16())),
                other => Some(a.as_ref().cmp(other.as_string().as_str())),
            },
            _ => None,
        }
    }

    /// EQ.
    pub fn equals(&self, b: &Value) -> bool {
        match self {
            Value::Obj(a) => match b {
                Value::Obj(o) => a == o,
                Value::Int(0) | Value::Void => a.is_none(),
                _ => false,
            },
            Value::Void => matches!(b, Value::Void | Value::Obj(None) | Value::Int(0)),
            _ => self.compare(b) == Some(std::cmp::Ordering::Equal),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_like_c() {
        assert_eq!(atoi("  -42abc"), -42);
        assert_eq!(atoi("x"), 0);
        assert_eq!(atof("3.5px"), 3.5);
        assert_eq!(atof("1e3"), 1000.0);
        assert!(Value::str("TRUE").as_bool());
        assert!(!Value::str("f").as_bool());
    }

    #[test]
    fn compares_by_the_left_type() {
        assert!(Value::Int(2).equals(&Value::Double(2.7)));
        assert!(!Value::Double(2.7).equals(&Value::Int(2)));
        assert!(!Value::str("A").equals(&Value::str("a")));
        assert!(Value::null().equals(&Value::Int(0)));
    }

    #[test]
    fn jumps_test_raw_bits() {
        assert!(!Value::Double(1.0).raw_nonzero());
        assert!(Value::str("").raw_nonzero());
        assert!(Value::Int(3).raw_nonzero());
    }
}
