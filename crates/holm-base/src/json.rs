//! JSON writing (section 3) and strict reading (section 5) of `formats-basics.md`.

use crate::{base64, number, time::Time};
use std::sync::OnceLock;

// ---------------------------------------------------------------- writing

/// The three ways of writing (3.1, 3.2, and the UTF-8 form of 3.2's last paragraph).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    Default,
    Relaxed,
    /// The default encoder, but every character from U+0080 up as its UTF-8 bytes.
    Utf8,
}

/// The relaxed encoder's list of escaped BMP code points (3.2), carried as text, not computed.
const RELAXED: &str = include_str!("relaxed.txt");

fn relaxed_escapes(cp: u32) -> bool {
    static T: OnceLock<Vec<(u32, u32)>> = OnceLock::new();
    let t = T.get_or_init(|| {
        RELAXED
            .split_whitespace()
            .map(|r| {
                let (a, b) = r.split_once('-').unwrap_or((r, r));
                (
                    u32::from_str_radix(a, 16).expect("hex"),
                    u32::from_str_radix(b, 16).expect("hex"),
                )
            })
            .collect()
    });
    t.iter().any(|&(a, b)| (a..=b).contains(&cp))
}

fn default_keeps(cp: u32) -> bool {
    matches!(cp, 0x20..=0x21 | 0x23..=0x25 | 0x28..=0x2A | 0x2C..=0x3B | 0x3D | 0x3F..=0x5B | 0x5D..=0x5F | 0x61..=0x7E)
}

/// Writes a JSON string of `s` under `enc`.
pub fn write_str(out: &mut String, s: &str, enc: Encoder) {
    out.push('"');
    for c in s.chars() {
        let cp = c as u32;
        let keep = match enc {
            Encoder::Default => default_keeps(cp),
            Encoder::Utf8 => cp >= 0x80 || default_keeps(cp),
            Encoder::Relaxed => cp <= 0xFFFF && !relaxed_escapes(cp),
        };
        match c {
            _ if keep => out.push(c),
            '\u{8}' => out.push_str("\\b"),
            '\u{C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            '"' if enc == Encoder::Relaxed => out.push_str("\\\""),
            _ => {
                for u in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{:04X}", u));
                }
            }
        }
    }
    out.push('"');
}

/// A value NaN or infinity reached the writer (3.3 item 4); nothing may be written.
#[derive(Debug, PartialEq, Eq)]
pub struct NotFinite;

/// Compact JSON writer; the caller states each value's kind by the method it calls.
pub struct Writer {
    out: String,
    enc: Encoder,
    /// Per open object or list: is the next item the first?
    first: Vec<bool>,
    after_name: bool,
}

impl Writer {
    pub fn new(enc: Encoder) -> Self {
        Writer {
            out: String::new(),
            enc,
            first: Vec::new(),
            after_name: false,
        }
    }

    pub fn finish(self) -> String {
        self.out
    }

    fn item(&mut self) {
        if std::mem::take(&mut self.after_name) {
            return;
        }
        if let Some(f) = self.first.last_mut()
            && !std::mem::take(f)
        {
            self.out.push(',');
        }
    }

    pub fn begin_object(&mut self) -> &mut Self {
        self.item();
        self.out.push('{');
        self.first.push(true);
        self
    }
    pub fn end_object(&mut self) -> &mut Self {
        self.first.pop();
        self.out.push('}');
        self
    }
    pub fn begin_list(&mut self) -> &mut Self {
        self.item();
        self.out.push('[');
        self.first.push(true);
        self
    }
    pub fn end_list(&mut self) -> &mut Self {
        self.first.pop();
        self.out.push(']');
        self
    }
    /// A member name or dictionary key; the value follows.
    pub fn name(&mut self, n: &str) -> &mut Self {
        self.item();
        write_str(&mut self.out, n, self.enc);
        self.out.push(':');
        self.after_name = true;
        self
    }
    pub fn text(&mut self, s: &str) -> &mut Self {
        self.item();
        write_str(&mut self.out, s, self.enc);
        self
    }
    pub fn boolean(&mut self, b: bool) -> &mut Self {
        self.raw(if b { "true" } else { "false" })
    }
    pub fn null(&mut self) -> &mut Self {
        self.raw("null")
    }
    /// Whole numbers and enums written as numbers.
    pub fn int(&mut self, v: i64) -> &mut Self {
        self.raw(&v.to_string())
    }
    pub fn double(&mut self, v: f64) -> Result<&mut Self, NotFinite> {
        Ok(self.raw(&number::write_f64(v).ok_or(NotFinite)?))
    }
    pub fn float(&mut self, v: f32) -> Result<&mut Self, NotFinite> {
        Ok(self.raw(&number::write_f32(v).ok_or(NotFinite)?))
    }
    /// Bytes as standard Base64, not escaped (3.4).
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.raw(&format!("\"{}\"", base64::encode(b)))
    }
    pub fn guid(&mut self, g: &Guid) -> &mut Self {
        self.raw(&format!("\"{g}\""))
    }
    /// A time, not escaped (3.4).
    pub fn time(&mut self, t: &Time) -> &mut Self {
        self.raw(&format!("\"{}\"", t.write()))
    }
    /// A value's raw text kept as read (end of section 5).
    pub fn raw(&mut self, raw: &str) -> &mut Self {
        self.item();
        self.out.push_str(raw);
        self
    }
}

/// A Guid, written lower case 8-4-4-4-12.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Guid(pub [u8; 16]);

impl std::fmt::Display for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl Guid {
    /// Only the hyphen form, hex digits of either case, nothing around it (5 item 14).
    pub fn parse(s: &str) -> Option<Guid> {
        let b = s.as_bytes();
        if b.len() != 36 || [8, 13, 18, 23].iter().any(|&i| b[i] != b'-') {
            return None;
        }
        let hex: Vec<u8> = b.iter().copied().filter(|&c| c != b'-').collect();
        if hex.len() != 32 {
            return None;
        }
        let mut g = [0u8; 16];
        for (i, pair) in hex.chunks(2).enumerate() {
            g[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
        }
        hex.iter().all(u8::is_ascii_hexdigit).then_some(Guid(g))
    }
}

// ---------------------------------------------------------------- reading

/// Where a document comes from (section 2 item 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A file: decoded by its byte order mark, bad bytes become U+FFFD.
    File,
    /// A network body: UTF-8 only, no mark.
    Network,
}

/// Why a text or name cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFault {
    /// An escape left a lone surrogate.
    LoneSurrogate,
    /// A byte that is not valid UTF-8 (network body only).
    BadUtf8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// A number, by its raw text.
    Number,
    Text(Result<String, TextFault>),
    List(Vec<Node>),
    /// Members in order, repeated names included.
    Object(Vec<(Result<String, TextFault>, Node)>),
}

/// One value and its raw text (bad UTF-8 shown as U+FFFD).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub value: Value,
    pub raw: String,
}

/// A fault of the document itself (5 items 1, 2 and 13); the whole value is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocFault {
    Syntax(usize),
    TooDeep,
    /// The root is not an object where a record is read.
    NotRecord,
    /// A member name with a lone surrogate in an object that is read.
    BadName,
}

const MAX_DEPTH: usize = 64;

/// Parses one JSON document strictly (section 5 items 1 and 2).
pub fn parse(bytes: &[u8], source: Source) -> Result<Node, DocFault> {
    let decoded;
    let b = match source {
        Source::File => {
            decoded = crate::text::decode_file(bytes);
            decoded.as_bytes()
        }
        Source::Network => bytes,
    };
    let mut p = Parser {
        b,
        i: 0,
        depth: 0,
        max: MAX_DEPTH,
        design: false,
    };
    p.finish()
}

/// The design reader of `formats-neighbours.md` 2.2 item 1: an already decoded text, comments (`//`, `/* */`)
/// and a comma at the end allowed, at most 8 levels.
pub fn parse_design(text: &str) -> Result<Node, DocFault> {
    let mut p = Parser {
        b: text.as_bytes(),
        i: 0,
        depth: 0,
        max: 8,
        design: true,
    };
    p.finish()
}

impl Parser<'_> {
    fn finish(&mut self) -> Result<Node, DocFault> {
        let p = self;
        let b = p.b;
        p.ws();
        let n = p.value()?;
        p.ws();
        if p.i != b.len() {
            return Err(DocFault::Syntax(p.i));
        }
        Ok(n)
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
    max: usize,
    /// The design reader: comments and a comma at the end.
    design: bool,
}

impl Parser<'_> {
    fn ws(&mut self) {
        loop {
            while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.i += 1;
            }
            let rest = &self.b[self.i..];
            if self.design && rest.starts_with(b"//") {
                self.i += rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
            } else if self.design && rest.starts_with(b"/*") {
                // An unclosed comment runs to the end; the value after it is then missing.
                self.i += rest[2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(rest.len(), |p| p + 4);
            } else {
                return;
            }
        }
    }
    fn err<T>(&self) -> Result<T, DocFault> {
        Err(DocFault::Syntax(self.i))
    }
    fn eat(&mut self, c: u8) -> bool {
        let hit = self.b.get(self.i) == Some(&c);
        self.i += hit as usize;
        hit
    }

    fn value(&mut self) -> Result<Node, DocFault> {
        let start = self.i;
        let value = match self.b.get(self.i) {
            Some(b'{') => self.nested(b'}', true)?,
            Some(b'[') => self.nested(b']', false)?,
            Some(b'"') => Value::Text(self.string()?),
            Some(b't') => self.word("true", Value::Bool(true))?,
            Some(b'f') => self.word("false", Value::Bool(false))?,
            Some(b'n') => self.word("null", Value::Null)?,
            Some(b'-' | b'0'..=b'9') => self.number()?,
            _ => return self.err(),
        };
        Ok(Node {
            value,
            raw: String::from_utf8_lossy(&self.b[start..self.i]).into_owned(),
        })
    }

    fn word(&mut self, w: &str, v: Value) -> Result<Value, DocFault> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            self.err()
        }
    }

    fn digits(&mut self) -> usize {
        let s = self.i;
        while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        self.i - s
    }

    fn number(&mut self) -> Result<Value, DocFault> {
        self.eat(b'-');
        if self.eat(b'0') {
            if self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
                return self.err(); // leading zero
            }
        } else if self.digits() == 0 {
            return self.err();
        }
        if self.eat(b'.') && self.digits() == 0 {
            return self.err();
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            if self.digits() == 0 {
                return self.err();
            }
        }
        Ok(Value::Number)
    }

    fn nested(&mut self, close: u8, object: bool) -> Result<Value, DocFault> {
        self.depth += 1;
        if self.depth > self.max {
            return Err(DocFault::TooDeep);
        }
        self.i += 1;
        let (mut list, mut members) = (Vec::new(), Vec::new());
        self.ws();
        if !self.eat(close) {
            loop {
                self.ws();
                if object {
                    if self.b.get(self.i) != Some(&b'"') {
                        return self.err();
                    }
                    let name = self.string()?;
                    self.ws();
                    if !self.eat(b':') {
                        return self.err();
                    }
                    self.ws();
                    members.push((name, self.value()?));
                } else {
                    list.push(self.value()?);
                }
                self.ws();
                if self.eat(close) {
                    break;
                }
                if !self.eat(b',') {
                    return self.err();
                }
                if self.design {
                    self.ws();
                    if self.eat(close) {
                        break;
                    }
                }
            }
        }
        self.depth -= 1;
        Ok(if object {
            Value::Object(members)
        } else {
            Value::List(list)
        })
    }

    fn hex4(&mut self) -> Result<u16, DocFault> {
        let s = self
            .b
            .get(self.i..self.i + 4)
            .filter(|s| s.iter().all(u8::is_ascii_hexdigit));
        let Some(s) = s else { return self.err() };
        self.i += 4;
        Ok(u16::from_str_radix(std::str::from_utf8(s).expect("hex is ASCII"), 16).expect("hex"))
    }

    /// A string; syntax faults refuse the document, a lone surrogate or bad byte only the text.
    fn string(&mut self) -> Result<Result<String, TextFault>, DocFault> {
        self.i += 1;
        let mut buf = Vec::new();
        let mut lone = false;
        loop {
            let Some(&c) = self.b.get(self.i) else {
                return self.err();
            };
            self.i += 1;
            match c {
                b'"' => break,
                0..=0x1F => {
                    self.i -= 1;
                    return self.err();
                }
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else {
                        return self.err();
                    };
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{C}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let u = self.hex4()?;
                            let mut ch = char::from_u32(u as u32);
                            if (0xD800..0xDC00).contains(&u) && self.b[self.i..].starts_with(b"\\u")
                            {
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    ch = char::from_u32(
                                        0x10000
                                            + ((u as u32 - 0xD800) << 10)
                                            + (lo as u32 - 0xDC00),
                                    );
                                } else {
                                    self.i = save;
                                }
                            }
                            ch.unwrap_or_else(|| {
                                lone = true;
                                '\u{FFFD}'
                            })
                        }
                        _ => return self.err(),
                    };
                    buf.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                _ => buf.push(c),
            }
        }
        Ok(match String::from_utf8(buf) {
            Err(_) => Err(TextFault::BadUtf8),
            Ok(_) if lone => Err(TextFault::LoneSurrogate),
            Ok(s) => Ok(s),
        })
    }
}

/// A member value could not be taken (5 item 13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// Reads the members of one object that is read (not skipped).
pub struct Record<'a> {
    members: &'a [(Result<String, TextFault>, Node)],
    refused: Vec<String>,
}

impl<'a> Record<'a> {
    /// The root of a document where a record is read: `None` for a root `null` (5 item 1).
    pub fn root(node: &'a Node) -> Result<Option<Record<'a>>, DocFault> {
        if node.value == Value::Null {
            return Ok(None);
        }
        match Record::of(node) {
            None => Err(DocFault::NotRecord),
            Some(Err(Refused)) => Err(DocFault::BadName),
            Some(Ok(r)) => Ok(Some(r)),
        }
    }

    /// `None` if `node` is no object; `Err` if a member name holds a lone surrogate (5 item 4).
    fn of(node: &'a Node) -> Option<Result<Record<'a>, Refused>> {
        let Value::Object(members) = &node.value else {
            return None;
        };
        if members
            .iter()
            .any(|(n, _)| *n == Err(TextFault::LoneSurrogate))
        {
            return Some(Err(Refused));
        }
        Some(Ok(Record {
            members,
            refused: Vec::new(),
        }))
    }

    /// Takes member `name` by `kind`: `None` when missing or refused. Every appearance is checked, the last wins.
    pub fn get<T>(&mut self, name: &str, kind: impl Fn(&Node) -> Result<T, Refused>) -> Option<T> {
        let mut last = None;
        let mut bad = false;
        for (n, v) in self.members {
            if n.as_deref() == Ok(name) {
                match kind(v) {
                    Ok(t) => last = Some(t),
                    Err(Refused) => bad = true,
                }
            }
        }
        if bad {
            self.refused.push(name.to_owned());
            return None;
        }
        last
    }

    /// Names of every refused member so far.
    pub fn refused(&self) -> &[String] {
        &self.refused
    }

    /// Raw text of the last appearance of `name`, to keep an unchanged member as read.
    pub fn raw(&self, name: &str) -> Option<&'a str> {
        self.members
            .iter()
            .rev()
            .find(|(n, _)| n.as_deref() == Ok(name))
            .map(|(_, v)| v.raw.as_str())
    }
}

/// Value kinds of section 5. Each returns a function that checks one node.
pub mod kind {
    use super::*;

    /// Dictionary entries in read order.
    pub type Entries<T> = Vec<(String, T)>;

    fn text_of(n: &Node) -> Result<Option<&str>, Refused> {
        match &n.value {
            Value::Null => Ok(None),
            Value::Text(Ok(s)) => Ok(Some(s)),
            _ => Err(Refused),
        }
    }

    fn whole(n: &Node) -> Result<&str, Refused> {
        match n.value {
            Value::Number if !n.raw.contains(['.', 'e', 'E']) => Ok(&n.raw),
            _ => Err(Refused),
        }
    }

    /// `null` gives `None` instead of refusing (a member declared *or null*).
    pub fn or_null<T>(
        k: impl Fn(&Node) -> Result<T, Refused>,
    ) -> impl Fn(&Node) -> Result<Option<T>, Refused> {
        move |n| {
            if n.value == Value::Null {
                Ok(None)
            } else {
                k(n).map(Some)
            }
        }
    }

    pub fn int32(n: &Node) -> Result<i32, Refused> {
        whole(n)?.parse().map_err(|_| Refused)
    }
    pub fn int64(n: &Node) -> Result<i64, Refused> {
        whole(n)?.parse().map_err(|_| Refused)
    }
    /// A number too large becomes infinity (5 item 9).
    pub fn double(n: &Node) -> Result<f64, Refused> {
        match n.value {
            Value::Number => n.raw.parse().map_err(|_| Refused),
            _ => Err(Refused),
        }
    }
    pub fn float(n: &Node) -> Result<f32, Refused> {
        match n.value {
            Value::Number => n.raw.parse().map_err(|_| Refused),
            _ => Err(Refused),
        }
    }
    pub fn boolean(n: &Node) -> Result<bool, Refused> {
        match n.value {
            Value::Bool(b) => Ok(b),
            _ => Err(Refused),
        }
    }
    /// A text; `null` gives `None`.
    pub fn text(n: &Node) -> Result<Option<String>, Refused> {
        text_of(n).map(|s| s.map(str::to_owned))
    }
    pub fn guid(n: &Node) -> Result<Guid, Refused> {
        match &n.value {
            Value::Text(Ok(s)) => Guid::parse(s).ok_or(Refused),
            _ => Err(Refused),
        }
    }
    /// Bytes as standard Base64 (6.3); `null` gives `None`.
    pub fn bytes(n: &Node) -> Result<Option<Vec<u8>>, Refused> {
        text_of(n)?
            .map(|s| base64::decode_json(s).ok_or(Refused))
            .transpose()
    }
    /// An enum written as a number (5 item 11).
    pub fn enum_number(n: &Node) -> Result<i32, Refused> {
        int32(n)
    }
    /// An enum where the contract says "enums as text" (5 item 11).
    pub fn enum_text(
        names: &'static [(&'static str, i32)],
    ) -> impl Fn(&Node) -> Result<i32, Refused> {
        move |n| {
            let s = match &n.value {
                Value::Number => return int32(n),
                Value::Text(Ok(s)) => s.trim(),
                _ => return Err(Refused),
            };
            if let Some(&(_, v)) = names.iter().find(|(name, _)| name.eq_ignore_ascii_case(s)) {
                return Ok(v);
            }
            let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Refused);
            }
            s.strip_prefix('+')
                .unwrap_or(s)
                .parse()
                .map_err(|_| Refused)
        }
    }
    /// A time into a `DateTimeOffset`.
    pub fn time_offset(
        offset_at: &dyn Fn(i64) -> i32,
    ) -> impl Fn(&Node) -> Result<Time, Refused> + '_ {
        move |n| match &n.value {
            Value::Text(Ok(s)) => Time::read_offset(s, offset_at).ok_or(Refused),
            _ => Err(Refused),
        }
    }
    /// A time into a `DateTime`.
    pub fn time_date_time(
        offset_at: &dyn Fn(i64) -> i32,
    ) -> impl Fn(&Node) -> Result<Time, Refused> + '_ {
        move |n| match &n.value {
            Value::Text(Ok(s)) => Time::read_date_time(s, offset_at).ok_or(Refused),
            _ => Err(Refused),
        }
    }
    /// A list; `null` gives `None`, each element by `k`.
    pub fn list<T>(
        k: impl Fn(&Node) -> Result<T, Refused>,
    ) -> impl Fn(&Node) -> Result<Option<Vec<T>>, Refused> {
        move |n| match &n.value {
            Value::Null => Ok(None),
            Value::List(items) => items.iter().map(&k).collect::<Result<_, _>>().map(Some),
            _ => Err(Refused),
        }
    }
    /// A dictionary in read order, the last of a repeated key wins at the place of the first; `null` gives `None`.
    pub fn dict<T>(
        k: impl Fn(&Node) -> Result<T, Refused>,
    ) -> impl Fn(&Node) -> Result<Option<Entries<T>>, Refused> {
        move |n| {
            let members = match &n.value {
                Value::Null => return Ok(None),
                Value::Object(m) => m,
                _ => return Err(Refused),
            };
            let mut out: Vec<(String, T)> = Vec::new();
            for (key, v) in members {
                let key = key.as_ref().map_err(|_| Refused)?;
                let v = k(v)?;
                match out.iter_mut().find(|(k2, _)| k2 == key) {
                    Some(slot) => slot.1 = v,
                    None => out.push((key.clone(), v)),
                }
            }
            Ok(Some(out))
        }
    }
    /// A nested record read by `f`; refused when any of its members is; `null` gives `None`.
    pub fn record<T>(f: impl Fn(&mut Record) -> T) -> impl Fn(&Node) -> Result<Option<T>, Refused> {
        move |n| {
            if n.value == Value::Null {
                return Ok(None);
            }
            let mut r = Record::of(n).ok_or(Refused)??;
            let t = f(&mut r);
            if r.refused.is_empty() {
                Ok(Some(t))
            } else {
                Err(Refused)
            }
        }
    }
}
