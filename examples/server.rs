//! Minimal std-only HTTP server for trying Tietopuu.
//!
//!   cargo run --example server            (listens on 127.0.0.1:8080)
//!   cargo run --example server -- 127.0.0.1:9000
//!
//! JSON is the default. Send `Accept: application/vnd.tietopuu` to get
//! Tietopuu back, and `Content-Type: application/vnd.tietopuu; version=1`
//! to send it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use tietopuu::{MEDIA_TYPE, Value, dumps, loads, loads_bytes};

const MAX_BODY: usize = 1 << 20;
const MAX_PEOPLE: usize = 1000;
const JSON: &str = "application/json";
const TP: &str = "application/vnd.tietopuu; version=1";

const SEED: &str = "tietopuu 1

people  dict[]
  @
    name       str    'Mira'
    age        int    29
    active     bool   true
    interests  str[]  'research' 'maps'
    address    dict
      city     str    'Oslo'
      postal   str    '0150'
";

type HttpErr = (u16, &'static str);

struct Req {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Json,
    Tp,
}

fn bad(m: &'static str) -> HttpErr {
    (400, m)
}

fn herr(status: u16, m: impl Into<String>) -> (u16, String) {
    (status, m.into())
}

fn header<'a>(r: &'a Req, name: &str) -> Option<&'a str> {
    r.headers
        .iter()
        .find(|(k, _)| k.as_str() == name)
        .map(|(_, v)| v.as_str())
}

fn read_line<R: BufRead>(r: &mut R) -> Result<String, HttpErr> {
    let mut s = String::new();
    let n = r
        .by_ref()
        .take(8192)
        .read_line(&mut s)
        .map_err(|_| bad("bad request"))?;
    if n == 0 || !s.ends_with('\n') {
        return Err(bad("bad request"));
    }
    Ok(s.trim_end_matches(&['\r', '\n'][..]).to_string())
}

fn read_request(stream: &TcpStream) -> Result<Req, HttpErr> {
    let mut r = BufReader::new(stream);
    let line = read_line(&mut r)?;
    let mut parts = line.split_whitespace();
    let (method, target, version) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(t), Some(v), None) => (m, t, v),
        _ => return Err(bad("bad request line")),
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(bad("unsupported HTTP version"));
    }
    let path = target.split('?').next().unwrap_or("/").to_string();
    let mut headers = Vec::new();
    loop {
        let l = read_line(&mut r)?;
        if l.is_empty() {
            break;
        }
        if headers.len() >= 100 {
            return Err(bad("too many headers"));
        }
        let (k, v) = l.split_once(':').ok_or_else(|| bad("bad header"))?;
        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
    }
    let mut req = Req {
        method: method.to_string(),
        path,
        headers,
        body: Vec::new(),
    };
    if header(&req, "transfer-encoding").is_some() {
        return Err(bad("Transfer-Encoding is not supported"));
    }
    let len = match header(&req, "content-length") {
        Some(v) => v.parse::<usize>().map_err(|_| bad("bad Content-Length"))?,
        None => 0,
    };
    if len > MAX_BODY {
        return Err((413, "body too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)
        .map_err(|_| bad("incomplete body"))?;
    req.body = body;
    Ok(req)
}

fn negotiate(accept: Option<&str>) -> Option<Fmt> {
    let a = match accept {
        None => return Some(Fmt::Json),
        Some(a) if a.trim().is_empty() => return Some(Fmt::Json),
        Some(a) => a,
    };
    let mut best: Option<(f32, u8, Fmt)> = None;
    for part in a.split(',') {
        let mut it = part.split(';');
        let mt = it.next().unwrap_or("").trim().to_ascii_lowercase();
        let mut q = 1.0f32;
        for p in it {
            if let Some(v) = p.trim().strip_prefix("q=") {
                q = v.trim().parse().unwrap_or(0.0);
            }
        }
        if q <= 0.0 {
            continue;
        }
        let (cands, spec): (&[Fmt], u8) = match mt.as_str() {
            "application/json" => (&[Fmt::Json][..], 1),
            "application/vnd.tietopuu" => (&[Fmt::Tp][..], 1),
            "application/*" | "*/*" => (&[Fmt::Json, Fmt::Tp][..], 0),
            _ => (&[][..], 0),
        };
        for &f in cands {
            let better = match best {
                None => true,
                Some((bq, bs, _)) => q > bq || (q == bq && spec > bs),
            };
            if better {
                best = Some((q, spec, f));
            }
        }
    }
    best.map(|(_, _, f)| f)
}

fn from_json(v: serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        serde_json::Value::String(s) => Value::Str(s),
        serde_json::Value::Array(a) => Value::List(a.into_iter().map(from_json).collect()),
        serde_json::Value::Object(o) => {
            Value::Dict(o.into_iter().map(|(k, v)| (k, from_json(v))).collect())
        }
    }
}

fn to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Int(i) => serde_json::Value::from(*i),
        Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        Value::Str(s) => serde_json::Value::String(s.clone()),
        Value::List(l) => serde_json::Value::Array(l.iter().map(to_json).collect()),
        Value::Dict(d) => serde_json::Value::Object(
            d.iter()
                .map(|(k, v)| (k.clone(), to_json(v)))
                .collect::<serde_json::Map<String, serde_json::Value>>(),
        ),
    }
}

fn parse_body(req: &Req) -> Result<Value, (u16, String)> {
    let ct =
        header(req, "content-type").ok_or_else(|| herr(415, "Content-Type header required"))?;
    let mut parts = ct.split(';');
    let mt = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let tp_type = MEDIA_TYPE;
    for p in parts {
        if let Some((k, v)) = p.split_once('=') {
            if mt == tp_type
                && k.trim().eq_ignore_ascii_case("version")
                && v.trim().trim_matches('"') != "1"
            {
                return Err(herr(415, "unsupported Tietopuu version"));
            }
        }
    }
    let value = if mt == JSON {
        serde_json::from_slice::<serde_json::Value>(&req.body)
            .map(from_json)
            .map_err(|x| herr(400, format!("invalid JSON: {x}")))?
    } else if mt == tp_type {
        loads_bytes(&req.body).map_err(|x| herr(400, format!("invalid Tietopuu: {x}")))?
    } else {
        return Err(herr(
            415,
            "use application/json or application/vnd.tietopuu; version=1",
        ));
    };
    if !matches!(value, Value::Dict(_)) {
        return Err(herr(400, "top level must be an object"));
    }
    Ok(value)
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

fn write_response(
    mut s: &TcpStream,
    status: u16,
    ctype: &str,
    body: &[u8],
    extra: &[(&str, &str)],
) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nVary: Accept\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        status,
        reason(status),
        ctype,
        body.len()
    );
    for (k, v) in extra {
        head.push_str(&format!("{}: {}\r\n", k, v));
    }
    head.push_str("\r\n");
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn send(stream: &TcpStream, fmt: Fmt, status: u16, v: &Value, extra: &[(&str, &str)]) {
    match fmt {
        Fmt::Json => match serde_json::to_vec(&to_json(v)) {
            Ok(b) => write_response(stream, status, JSON, &b, extra),
            Err(_) => write_response(stream, 500, JSON, b"{\"error\":{\"status\":500}}", &[]),
        },
        Fmt::Tp => match dumps(v) {
            Ok(t) => write_response(stream, status, TP, t.as_bytes(), extra),
            Err(_) => write_response(stream, 500, JSON, b"{\"error\":{\"status\":500}}", &[]),
        },
    }
}

fn doc(k: &str, v: Value) -> Value {
    Value::Dict(vec![(k.to_string(), v)])
}

fn send_error(stream: &TcpStream, fmt: Fmt, status: u16, msg: &str, extra: &[(&str, &str)]) {
    let body = doc(
        "error",
        Value::Dict(vec![
            ("status".to_string(), Value::Int(status as i64)),
            ("message".to_string(), Value::Str(msg.to_string())),
        ]),
    );
    send(stream, fmt, status, &body, extra);
}

fn lock(m: &Mutex<Vec<Value>>) -> MutexGuard<'_, Vec<Value>> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn create(req: &Req, store: &Mutex<Vec<Value>>) -> Result<Value, (u16, String)> {
    let body = parse_body(req)?;
    let name_ok = matches!(body.get("name"), Some(Value::Str(s)) if !s.trim().is_empty());
    if !name_ok {
        return Err(herr(422, "name must be a non-empty string"));
    }
    let age_ok = matches!(body.get("age"), Some(Value::Int(a)) if (0..=150).contains(a));
    if !age_ok {
        return Err(herr(422, "age must be an integer from 0 to 150"));
    }
    dumps(&body).map_err(|x| herr(422, format!("not representable as Tietopuu: {x}")))?;
    let mut people = lock(store);
    if people.len() >= MAX_PEOPLE {
        return Err(herr(503, "store is full"));
    }
    people.push(body.clone());
    Ok(body)
}

fn route(stream: &TcpStream, req: &Req, fmt: Fmt, store: &Mutex<Vec<Value>>) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/health") => send(
            stream,
            fmt,
            200,
            &doc("status", Value::Str("ok".into())),
            &[],
        ),
        ("GET", "/people") => {
            let list = lock(store).clone();
            send(stream, fmt, 200, &doc("people", Value::List(list)), &[]);
        }
        ("POST", "/people") => match create(req, store) {
            Ok(p) => send(stream, fmt, 201, &p, &[("Location", "/people")]),
            Err((s, m)) => send_error(stream, fmt, s, &m, &[]),
        },
        (_, "/health") => send_error(stream, fmt, 405, "method not allowed", &[("Allow", "GET")]),
        (_, "/people") => send_error(
            stream,
            fmt,
            405,
            "method not allowed",
            &[("Allow", "GET, POST")],
        ),
        _ => send_error(stream, fmt, 404, "not found", &[]),
    }
}

fn handle(stream: TcpStream, store: &Mutex<Vec<Value>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let req = match read_request(&stream) {
        Ok(r) => r,
        Err((s, m)) => {
            send_error(&stream, Fmt::Json, s, m, &[]);
            return;
        }
    };
    let fmt = match negotiate(header(&req, "accept")) {
        Some(f) => f,
        None => {
            send_error(
                &stream,
                Fmt::Json,
                406,
                "supported: application/json, application/vnd.tietopuu; version=1",
                &[],
            );
            return;
        }
    };
    route(&stream, &req, fmt, store);
}

fn main() {
    let addr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:8080".to_string());
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("cannot bind {addr}: {e}");
        std::process::exit(1);
    });
    let seed = loads(SEED).expect("seed document is valid");
    let people = match seed.get("people") {
        Some(Value::List(l)) => l.clone(),
        _ => Vec::new(),
    };
    let store = Arc::new(Mutex::new(people));
    println!("listening on http://{addr}");
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let store = Arc::clone(&store);
        thread::spawn(move || handle(stream, &store));
    }
}
