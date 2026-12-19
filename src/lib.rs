//! Tietopuu: a typed, human-readable tree data format (spec version 1).
//!
//! `loads` parses text into a [`Value`]; `dumps` writes a [`Value`] back out.
//! No dependencies.

use std::collections::HashSet;
use std::fmt;

pub const VERSION: u32 = 1;
pub const MEDIA_TYPE: &str = "application/vnd.tietopuu";

const MAX_DEPTH: usize = 64;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_NUM_CHARS: usize = 64;

/// Ordered key/value pairs. Order is kept as written.
pub type Dict = Vec<(String, Value)>;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Dict(Dict),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| k.as_str() == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        if let Value::Int(i) = self {
            Some(*i)
        } else {
            None
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    pub fn as_list(&self) -> Option<&[Value]> {
        if let Value::List(l) = self {
            Some(l)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// 1-based line number, when one applies.
    pub line: Option<usize>,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(n) => write!(f, "line {}: {}", n, self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for Error {}

fn err(n: usize, m: impl Into<String>) -> Error {
    Error {
        line: Some(n),
        message: m.into(),
    }
}

fn err0(m: impl Into<String>) -> Error {
    Error {
        line: None,
        message: m.into(),
    }
}

// ---------------------------------------------------------------- parsing

struct Line {
    indent: usize,
    toks: Vec<String>,
    n: usize,
}

fn is_ident(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    it.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_num(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && b[i] == b'-' {
        i += 1;
    }
    if i >= b.len() {
        return false;
    }
    if b[i] == b'0' {
        i += 1;
    } else if b[i].is_ascii_digit() {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let st = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == st {
            return false;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let st = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == st {
            return false;
        }
    }
    i == b.len()
}

fn tokens(s: &str, n: usize) -> Result<Vec<String>, Error> {
    let c: Vec<char> = s.chars().collect();
    let l = c.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < l {
        match c[i] {
            ' ' => i += 1,
            '#' => break,
            '\'' => {
                let mut j = i + 1;
                while j < l && c[j] != '\'' {
                    j += if c[j] == '\\' { 2 } else { 1 };
                }
                if j >= l {
                    return Err(err(n, "unterminated string"));
                }
                out.push(c[i..=j].iter().collect::<String>());
                i = j + 1;
                if i < l && c[i] != ' ' && c[i] != '#' {
                    return Err(err(n, "space needed after string"));
                }
            }
            _ => {
                let mut j = i;
                while j < l && c[j] != ' ' && c[j] != '#' {
                    if c[j] == '\'' {
                        return Err(err(n, "quote inside a word"));
                    }
                    j += 1;
                }
                out.push(c[i..j].iter().collect::<String>());
                i = j;
            }
        }
    }
    Ok(out)
}

fn parse_string(tok: &str, n: usize) -> Result<String, Error> {
    let chars: Vec<char> = tok.chars().collect();
    let body = &chars[1..chars.len() - 1];
    let mut out = String::new();
    let mut i = 0;
    while i < body.len() {
        let c = body[i];
        if c == '\\' {
            i += 1;
            match body.get(i) {
                Some('\\') => out.push('\\'),
                Some('\'') => out.push('\''),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    let hex = match body.get(i + 1..i + 5) {
                        Some(h) if h.iter().all(|x| x.is_ascii_hexdigit()) => h,
                        _ => return Err(err(n, "bad escape \\u")),
                    };
                    let s: String = hex.iter().collect();
                    let cp = u32::from_str_radix(&s, 16).map_err(|_| err(n, "bad escape \\u"))?;
                    if (0xD800..=0xDFFF).contains(&cp) {
                        return Err(err(n, "surrogate escape not allowed"));
                    }
                    match char::from_u32(cp) {
                        Some(ch) => out.push(ch),
                        None => return Err(err(n, "bad escape \\u")),
                    }
                    i += 4;
                }
                _ => return Err(err(n, "bad escape")),
            }
        } else if (c as u32) < 0x20 {
            return Err(err(n, "control character in string"));
        } else {
            out.push(c);
        }
        i += 1;
    }
    Ok(out)
}

fn parse_type(t: &str) -> Option<(&str, bool)> {
    let (base, list) = match t.strip_suffix("[]") {
        Some(b) => (b, true),
        None => (t, false),
    };
    match base {
        "str" | "int" | "float" | "bool" | "any" | "dict" => Some((base, list)),
        _ => None,
    }
}

fn parse_value(tok: &str, typ: &str, n: usize, allow_null: bool) -> Result<Value, Error> {
    if tok == "null" {
        if allow_null || typ == "any" {
            return Ok(Value::Null);
        }
        return Err(err(n, format!("null is not allowed here for {}", typ)));
    }
    let quoted = tok.starts_with('\'');
    let numeric = tok.len() <= MAX_NUM_CHARS && is_num(tok);
    let is_float = tok.chars().any(|c| matches!(c, '.' | 'e' | 'E'));
    match typ {
        "str" => {
            if quoted {
                return Ok(Value::Str(parse_string(tok, n)?));
            }
        }
        "bool" => {
            if tok == "true" || tok == "false" {
                return Ok(Value::Bool(tok == "true"));
            }
        }
        "int" => {
            if numeric && !is_float {
                return tok
                    .parse::<i64>()
                    .map(Value::Int)
                    .map_err(|_| err(n, "integer out of range"));
            }
        }
        "float" => {
            if numeric {
                return tok
                    .parse::<f64>()
                    .map(Value::Float)
                    .map_err(|_| err(n, "bad float"));
            }
        }
        "any" => {
            if quoted {
                return Ok(Value::Str(parse_string(tok, n)?));
            }
            if tok == "true" || tok == "false" {
                return Ok(Value::Bool(tok == "true"));
            }
            if numeric {
                if is_float {
                    return tok
                        .parse::<f64>()
                        .map(Value::Float)
                        .map_err(|_| err(n, "bad float"));
                }
                return tok
                    .parse::<i64>()
                    .map(Value::Int)
                    .map_err(|_| err(n, "integer out of range"));
            }
        }
        _ => {}
    }
    Err(err(n, format!("{:?} is not a valid {}", tok, typ)))
}

/// Parse a Tietopuu document. The result is always `Value::Dict`.
pub fn loads(text: &str) -> Result<Value, Error> {
    if text.len() > MAX_BYTES {
        return Err(err0("document too large"));
    }
    let mut lines: Vec<Line> = Vec::new();
    for (idx, raw) in text.split('\n').enumerate() {
        let n = idx + 1;
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if raw.contains('\t') {
            return Err(err(n, "tabs not allowed"));
        }
        let toks = tokens(raw, n)?;
        if toks.is_empty() {
            continue;
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        if indent % 2 != 0 {
            return Err(err(n, "indent must be a multiple of 2"));
        }
        lines.push(Line { indent, toks, n });
    }
    let header_ok = lines.first().map_or(false, |l| {
        l.indent == 0
            && l.toks.len() == 2
            && l.toks[0] == "tietopuu"
            && l.toks[1] == VERSION.to_string()
    });
    if !header_ok {
        return Err(err0(format!("first line must be 'tietopuu {}'", VERSION)));
    }
    let lines = &lines[1..];
    if lines.is_empty() {
        return Ok(Value::Dict(Vec::new()));
    }
    if lines[0].indent != 0 {
        return Err(err(lines[0].n, "unexpected indent"));
    }
    let (d, i) = group(lines, 0, 0, 1)?;
    if i != lines.len() {
        return Err(err(lines[i].n, "unexpected indent"));
    }
    Ok(Value::Dict(d))
}

/// Parse UTF-8 bytes.
pub fn loads_bytes(bytes: &[u8]) -> Result<Value, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| err0("document is not valid UTF-8"))?;
    loads(text)
}

fn has_block(lines: &[Line], i: usize, ind: usize) -> Result<bool, Error> {
    if i < lines.len() && lines[i].indent > ind {
        if lines[i].indent != ind + 2 {
            return Err(err(lines[i].n, "indent must grow by 2"));
        }
        return Ok(true);
    }
    Ok(false)
}

fn group(lines: &[Line], mut i: usize, ind: usize, depth: usize) -> Result<(Dict, usize), Error> {
    if depth > MAX_DEPTH {
        return Err(err0("nesting too deep"));
    }
    let mut d: Dict = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    while i < lines.len() && lines[i].indent == ind {
        let line = &lines[i];
        let n = line.n;
        let toks = &line.toks;
        let key = &toks[0];
        if !is_ident(key) {
            return Err(err(n, format!("expected a key, got {:?}", key)));
        }
        if !seen.insert(key.clone()) {
            return Err(err(n, format!("duplicate key {}", key)));
        }
        let (base, is_list) = match toks.get(1).and_then(|t| parse_type(t)) {
            Some(x) => x,
            None => {
                return Err(err(
                    n,
                    format!(
                        "key {} needs a type (str, int, float, bool, any, dict, or a list like str[])",
                        key
                    ),
                ));
            }
        };
        let vals = &toks[2..];
        i += 1;
        let val = if base == "dict" && !is_list {
            if vals.len() == 1 && vals[0] == "{}" {
                Value::Dict(Vec::new())
            } else if vals.len() == 1 && vals[0] == "null" {
                Value::Null
            } else if !vals.is_empty() {
                return Err(err(n, "dict takes an indented block, {} or null"));
            } else {
                if !has_block(lines, i, ind)? {
                    return Err(err(
                        n,
                        format!("dict {} needs an indented block (or {{}})", key),
                    ));
                }
                let (g, ni) = group(lines, i, ind + 2, depth + 1)?;
                i = ni;
                Value::Dict(g)
            }
        } else if base == "dict" {
            if !vals.is_empty() {
                return Err(err(
                    n,
                    "dict[] items must start with '@' on their own lines",
                ));
            }
            let items = if has_block(lines, i, ind)? {
                let (it, ni) = items_block(lines, i, ind + 2, depth + 1)?;
                i = ni;
                it
            } else {
                Vec::new()
            };
            Value::List(items)
        } else if is_list {
            let mut out = Vec::with_capacity(vals.len());
            for t in vals {
                out.push(parse_value(t, base, n, false)?);
            }
            Value::List(out)
        } else {
            if vals.len() != 1 {
                return Err(err(
                    n,
                    format!(
                        "{} takes exactly one value (use {}[] for lists)",
                        base, base
                    ),
                ));
            }
            parse_value(&vals[0], base, n, true)?
        };
        d.push((key.clone(), val));
    }
    if i < lines.len() && lines[i].indent > ind {
        return Err(err(lines[i].n, "unexpected indent"));
    }
    Ok((d, i))
}

fn items_block(
    lines: &[Line],
    mut i: usize,
    ind: usize,
    depth: usize,
) -> Result<(Vec<Value>, usize), Error> {
    let mut out = Vec::new();
    while i < lines.len() && lines[i].indent == ind {
        let line = &lines[i];
        let n = line.n;
        let toks = &line.toks;
        if toks[0] != "@" {
            return Err(err(n, "expected '@'"));
        }
        i += 1;
        if toks.len() == 2 && toks[1] == "{}" {
            out.push(Value::Dict(Vec::new()));
        } else if toks.len() == 1 {
            if !has_block(lines, i, ind)? {
                return Err(err(n, "'@' needs an indented block (or '@ {}')"));
            }
            let (g, ni) = group(lines, i, ind + 2, depth + 1)?;
            i = ni;
            out.push(Value::Dict(g));
        } else {
            return Err(err(n, "bad item"));
        }
    }
    Ok((out, i))
}

// ---------------------------------------------------------------- writing

fn fmt_float(f: f64) -> Result<String, Error> {
    if !f.is_finite() {
        return Err(err0("NaN and Infinity are not allowed"));
    }
    let s = format!("{:?}", f);
    if let Some(p) = s.find('e') {
        if !s[p + 1..].starts_with('-') {
            return Ok(format!("{}e+{}", &s[..p], &s[p + 1..]));
        }
    }
    Ok(s)
}

fn quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            '\\' | '\'' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn scalar(v: &Value) -> Result<String, Error> {
    match v {
        Value::Null => Ok("null".to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Int(i) => Ok(i.to_string()),
        Value::Float(f) => fmt_float(*f),
        Value::Str(s) => Ok(quote(s)),
        _ => Err(err0("lists and dicts are not plain values")),
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Bool(_) => "bool",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Str(_) => "str",
        _ => "any",
    }
}

enum Row<'a> {
    Dict(&'a str, &'a [(String, Value)]),
    DictList(&'a str, &'a [Value]),
    Plain(&'a str, String, String),
}

/// Write a document. The top level must be `Value::Dict`.
pub fn dumps(value: &Value) -> Result<String, Error> {
    let d = match value {
        Value::Dict(d) => d,
        _ => return Err(err0("top level must be a map")),
    };
    let mut out = format!("tietopuu {}\n\n", VERSION);
    for l in dump(d, 0, 1)? {
        out.push_str(&l);
        out.push('\n');
    }
    Ok(out)
}

fn dump(d: &[(String, Value)], ind: usize, depth: usize) -> Result<Vec<String>, Error> {
    if depth > MAX_DEPTH {
        return Err(err0("nesting too deep"));
    }
    let mut rows: Vec<Row> = Vec::new();
    for (k, v) in d {
        if !is_ident(k) {
            return Err(err0(format!("invalid key {:?}", k)));
        }
        let row = match v {
            Value::Dict(sub) => Row::Dict(k, sub),
            Value::List(items) => {
                if !items.is_empty() && items.iter().all(|x| matches!(x, Value::Dict(_))) {
                    Row::DictList(k, items)
                } else if items
                    .iter()
                    .all(|x| !matches!(x, Value::Dict(_) | Value::List(_)))
                {
                    let mut names: Vec<&str> = items.iter().map(type_name).collect();
                    names.sort_unstable();
                    names.dedup();
                    let base = if names.len() == 1 { names[0] } else { "any" };
                    let mut parts = Vec::with_capacity(items.len());
                    for x in items {
                        parts.push(scalar(x)?);
                    }
                    Row::Plain(k, format!("{}[]", base), parts.join(" "))
                } else {
                    return Err(err0("lists must hold only dicts or only plain values"));
                }
            }
            other => Row::Plain(k, type_name(other).to_string(), scalar(other)?),
        };
        rows.push(row);
    }
    let key_of = |r: &Row| -> usize {
        match r {
            Row::Dict(k, _) | Row::DictList(k, _) | Row::Plain(k, _, _) => k.chars().count(),
        }
    };
    let ty_len = |r: &Row| -> usize {
        match r {
            Row::Dict(_, _) => 4,
            Row::DictList(_, _) => 6,
            Row::Plain(_, t, _) => t.chars().count(),
        }
    };
    let kw = rows.iter().map(|r| key_of(r)).max().unwrap_or(0);
    let tw = rows.iter().map(|r| ty_len(r)).max().unwrap_or(0);
    let pad = " ".repeat(ind);
    let mut out: Vec<String> = Vec::new();
    for r in &rows {
        match r {
            Row::Dict(k, sub) => {
                if sub.is_empty() {
                    out.push(format!("{}{:<kw$}  dict  {{}}", pad, k, kw = kw));
                } else {
                    out.push(format!("{}{:<kw$}  dict", pad, k, kw = kw));
                    out.extend(dump(sub, ind + 2, depth + 1)?);
                }
            }
            Row::DictList(k, items) => {
                out.push(format!("{}{:<kw$}  dict[]", pad, k, kw = kw));
                for x in items.iter() {
                    if let Value::Dict(sub) = x {
                        if sub.is_empty() {
                            out.push(format!("{}  @ {{}}", pad));
                        } else {
                            out.push(format!("{}  @", pad));
                            out.extend(dump(sub, ind + 4, depth + 2)?);
                        }
                    }
                }
            }
            Row::Plain(k, t, inline) => {
                let line = format!(
                    "{}{:<kw$}  {:<tw$}  {}",
                    pad,
                    k,
                    t,
                    inline,
                    kw = kw,
                    tw = tw
                );
                out.push(line.trim_end().to_string());
            }
        }
    }
    Ok(out)
}
