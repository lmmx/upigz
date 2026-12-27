//! Minimal safe-Rust JSON parser for `corpus_manifest.json` (zero external crates).

use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub enum Val {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<Val>),
    Obj(BTreeMap<String, Val>),
}

impl Val {
    pub fn as_obj(&self) -> Option<&BTreeMap<String, Val>> {
        match self {
            Val::Obj(m) => Some(m),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[Val]> {
        match self {
            Val::Arr(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Val::Num(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.bytes.len() {
            match self.bytes[self.i] {
                b' ' | b'\n' | b'\r' | b'\t' => self.i += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.i).copied()
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.i) == Some(&b) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", b as char, self.i))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.i < self.bytes.len() {
            let b = self.bytes[self.i];
            self.i += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.i)
                        .ok_or_else(|| "unterminated escape".to_string())?;
                    self.i += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => return Err(format!("unsupported escape \\{} at {}", esc as char, self.i)),
                    }
                }
                c => out.push(c as char),
            }
        }
        Err("unterminated JSON string".to_string())
    }

    fn parse_num(&mut self) -> Result<f64, String> {
        let start = self.i;
        while self.i < self.bytes.len() {
            let b = self.bytes[self.i];
            if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.i += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.i])
            .map_err(|_| "invalid utf8 in number".to_string())?;
        s.parse::<f64>()
            .map_err(|_| format!("invalid JSON number '{s}'"))
    }

    fn parse_val(&mut self) -> Result<Val, String> {
        match self.peek().ok_or_else(|| "unexpected EOF in JSON".to_string())? {
            b'{' => {
                self.i += 1;
                let mut map = BTreeMap::new();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(Val::Obj(map));
                }
                loop {
                    let k = self.parse_str()?;
                    self.expect(b':')?;
                    let v = self.parse_val()?;
                    map.insert(k, v);
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Val::Obj(map));
                        }
                        _ => return Err(format!("expected ',' or '}}' at {}", self.i)),
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut arr = Vec::new();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(Val::Arr(arr));
                }
                loop {
                    arr.push(self.parse_val()?);
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Val::Arr(arr));
                        }
                        _ => return Err(format!("expected ',' or ']' at {}", self.i)),
                    }
                }
            }
            b'"' => Ok(Val::Str(self.parse_str()?)),
            b't' => {
                if self.bytes[self.i..].starts_with(b"true") {
                    self.i += 4;
                    Ok(Val::Bool)
                } else {
                    Err("invalid JSON literal".to_string())
                }
            }
            b'f' => {
                if self.bytes[self.i..].starts_with(b"false") {
                    self.i += 5;
                    Ok(Val::Bool)
                } else {
                    Err("invalid JSON literal".to_string())
                }
            }
            b'n' => {
                if self.bytes[self.i..].starts_with(b"null") {
                    self.i += 4;
                    Ok(Val::Null)
                } else {
                    Err("invalid JSON literal".to_string())
                }
            }
            b'-' | b'0'..=b'9' => Ok(Val::Num(self.parse_num()?)),
            c => Err(format!("unexpected JSON char '{}' at {}", c as char, self.i)),
        }
    }
}

pub fn parse(text: &str) -> Result<Val, String> {
    let mut p = Parser {
        bytes: text.as_bytes(),
        i: 0,
    };
    let v = p.parse_val()?;
    p.skip_ws();
    if p.i != p.bytes.len() {
        return Err(format!("trailing bytes in JSON at {}", p.i));
    }
    Ok(v)
}
