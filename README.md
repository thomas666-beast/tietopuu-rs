# Tietopuu (Rust)

**Tietopuu** ("data tree" in Finnish) is a typed, human-readable tree data format. Every value carries an explicit type, nesting is shown by indentation, and the whole thing maps one-to-one onto JSON-like data.

This crate is the Rust parser and writer. It has **no dependencies** and behaves the same as the [Python implementation](../README.md): both pass the same shared test suite in [`spec/`](../spec).

```
tietopuu 1

people  dict[]
  @
    name       str    'Mira'
    age        int    29
    active     bool   true
    interests  str[]  'research' 'maps'
    address    dict
      city     str    'Oslo'
      postal   str    '0150'
```

- [Why another format?](#why-another-format)
- [The format in 5 minutes](#the-format-in-5-minutes)
- [Format reference](#format-reference)
- [Rust API](#rust-api) (install, read, write, errors)
- [HTTP: media type and example server](#http-media-type-and-example-server)
- [Limits and safety](#limits-and-safety)
- [Differences from the Python version](#differences-from-the-python-version)
- [Testing](#testing)
- [Project layout](#project-layout)
- [License](#license)

## Why another format?

| | JSON | YAML | TOML | Tietopuu |
|---|---|---|---|---|
| Types written in the file | no | no | partly | **yes, always** |
| Ambiguous scalars (`no`, `1.0`, `0o17`) | no | yes | few | **no** |
| Nesting by indentation | no | yes | no | yes, **2 spaces only** |
| Comments | no | yes | yes | yes |
| Tabs, anchors, tags, merge keys | n/a | yes | n/a | **none** |
| Same parse everywhere | yes | rarely | mostly | **yes, shared test suite** |

The goals are: easy to read and diff, impossible to misread a value's type, and small enough to implement in an afternoon. There is one way to write each thing.

## The format in 5 minutes

A document is a header, then one entry per line: `key  type  value`.

```
tietopuu 1

name    str    'Ada'
age     int    36
ratio   float  0.5
admin   bool   false
note    any    null
tags    str[]  'a' 'b' 'c'
```

- The first line must be exactly `tietopuu 1`.
- Strings use **single quotes**. Numbers, `true`, `false` and `null` are bare.
- Lists are written inline: the type ends with `[]` and the values follow, separated by spaces.
- Nested maps are **indented blocks** (`dict`). Lists of maps use `@` per item (`dict[]`).
- `#` starts a comment, outside of strings.

```
server  dict
  host  str  'localhost'
  port  int  8080

users  dict[]
  @
    name  str  'Ada'
  @
    name  str  'Bo'
  @ {}
```

That is the same as this JSON:

```json
{
  "server": {"host": "localhost", "port": 8080},
  "users": [{"name": "Ada"}, {"name": "Bo"}, {}]
}
```

## Format reference

### Header

The first meaningful line (blank lines and comments are skipped) must be `tietopuu 1`, with no indentation. Anything else is an error. An empty document after the header is an empty map.

### Lines, whitespace and comments

- Lines end with `\n` or `\r\n`.
- Indentation is **spaces only**, in multiples of 2. A tab anywhere in the document is an error.
- A child block must be indented exactly 2 more than its parent.
- Tokens are separated by one or more spaces, so you can align columns.
- `#` begins a comment that runs to the end of the line. A `#` inside a quoted string is just a character.
- Blank lines and comment-only lines are ignored.

### Keys

A key matches `[A-Za-z_][A-Za-z0-9_-]*`. Keys are unique within one map, and a duplicate is an error. Order is preserved.

### Types

| Type | Meaning | Example |
|---|---|---|
| `str` | text | `'hello'` |
| `int` | integer | `-42` |
| `float` | number with a fraction or exponent (an integer literal is also accepted) | `1.5`, `2`, `1e3` |
| `bool` | boolean | `true` / `false` |
| `any` | a single string, bool, int, float or `null`, whichever the literal says | `'x'`, `7`, `null` |
| `dict` | map | block, `{}` or `null` |
| `str[]` `int[]` `float[]` `bool[]` `any[]` | list of that type | `1 2 3` |
| `dict[]` | list of maps | `@` items |

Rules that keep it simple:

- A scalar type takes **exactly one** value. Use `type[]` for several.
- `null` is allowed for scalar types and for `dict`. Inside a list, `null` is only allowed in `any[]`.
- Lists **cannot nest**. `any[]` cannot contain maps, and lists that mix maps and scalars do not exist.
- An empty list is written with no values: `tags  str[]`. The writer emits `any[]` for it.

### Strings

Single-quoted, on one line. Escapes:

| Escape | Meaning |
|---|---|
| `\\` | backslash |
| `\'` | single quote |
| `\n` `\r` `\t` | newline, carriage return, tab |
| `\uXXXX` | a code point, 4 hex digits |

Raw control characters (below U+0020) are not allowed inside a string. Surrogate escapes (`\uD800`–`\uDFFF`) are rejected, so a document always decodes to valid Unicode. A closing quote must be followed by a space, `#` or the end of the line.

### Numbers

Strict, to avoid surprises:

```
int    -?(0|[1-9][0-9]*)
float  -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?
```

No `+1`, `01`, `.5`, `1.`, `NaN`, `Infinity` or hex. A number token is at most 64 characters. In Rust, `int` is an `i64`, and a value outside that range is an error.

### Maps and lists of maps

```
address  dict            # indented block
  city   str  'Oslo'

nothing  dict  {}        # empty map
unknown  dict  null      # null map

items    dict[]          # list of maps
  @                      # one item, its fields indented below
    id   int  1
  @ {}                   # an empty item
```

A `dict` with no value and no block is an error. A `dict[]` with no items is an empty list.

## Rust API

### Install

**From crates.io** (recommended):

```bash
cargo add tietopuu@0.1.1
```

or in `Cargo.toml`:

```toml
[dependencies]
tietopuu = "0.1.1"
```

**From a local checkout**, for example while you work on the crate or use it from another project such as fornthulani:

```bash
git clone https://github.com/thomas666-beast/tietopuu-py
```

```toml
[dependencies]
tietopuu = { path = "../tietopuu-py/rust" }
```

The path is relative to the `Cargo.toml` that uses the crate. Here `tietopuu-py` sits next to your project, so adjust the number of `../` to match your layout. Cargo picks up changes in the checkout on the next build.

You can set both a version and a path:

```toml
tietopuu = { version = "0.1.1", path = "../tietopuu-py/rust" }
```

Cargo uses the local path while you build in the workspace. When you publish your own crate, it uses `0.1.1` from crates.io, because `cargo publish` does not allow path-only dependencies.

**From git**, without cloning:

```toml
tietopuu = { git = "https://github.com/thomas666-beast/tietopuu-py", branch = "main" }
```

Cargo searches the repository for a package named `tietopuu`, so it finds the crate in `rust/`.

### Types

| Type | Meaning | Example |
|---|---|---|
| `str` | text | `'hello'` |
| `int` | integer | `-42` |
| `float` | number with a fraction or exponent (an integer literal is also accepted) | `1.5`, `2`, `1e3` |
| `bool` | boolean | `true` / `false` |
| `any` | a single string, bool, int, float or `null`, whichever the literal says | `'x'`, `7`, `null` |
| `dict` | map | block, `{}` or `null` |
| `str[]` `int[]` `float[]` `bool[]` `any[]` | list of that type | `1 2 3` |
| `dict[]` | list of maps | `@` items |

Rules that keep it simple:

- A scalar type takes **exactly one** value. Use `type[]` for several.
- `null` is allowed for scalar types and for `dict`. Inside a list, `null` is only allowed in `any[]`.
- Lists **cannot nest**. `any[]` cannot contain maps, and lists that mix maps and scalars do not exist.
- An empty list is written with no values: `tags  str[]`. The writer emits `any[]` for it.

### Strings

Single-quoted, on one line. Escapes:

| Escape | Meaning |
|---|---|
| `\\` | backslash |
| `\'` | single quote |
| `\n` `\r` `\t` | newline, carriage return, tab |
| `\uXXXX` | a code point, 4 hex digits |

Raw control characters (below U+0020) are not allowed inside a string. Surrogate escapes (`\uD800`–`\uDFFF`) are rejected, so a document always decodes to valid Unicode. A closing quote must be followed by a space, `#` or the end of the line.

### Numbers

Strict, to avoid surprises:

```
int    -?(0|[1-9][0-9]*)
float  -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?
```

No `+1`, `01`, `.5`, `1.`, `NaN`, `Infinity` or hex. A number token is at most 64 characters. In Rust, `int` is an `i64`, and a value outside that range is an error.

### Maps and lists of maps

```
address  dict            # indented block
  city   str  'Oslo'

nothing  dict  {}        # empty map
unknown  dict  null      # null map

items    dict[]          # list of maps
  @                      # one item, its fields indented below
    id   int  1
  @ {}                   # an empty item
```

A `dict` with no value and no block is an error. A `dict[]` with no items is an empty list.

## Rust API

Add it to `Cargo.toml` (path dependency for now):

```toml
[dependencies]
tietopuu = { path = "../tietopuu-py/rust" }
```

### Types

```rust
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Dict(Vec<(String, Value)>),   // keeps file order
}

pub struct Error { pub line: Option<usize>, pub message: String }
```

`Error` implements `Display` (`line 4: ...`) and `std::error::Error`. `line` is `None` for document-level problems such as a missing header or a document that is too large.

### Reading

```rust
use tietopuu::{loads, Value};

let text = "tietopuu 1\n\nname  str  'Ada'\nage  int  36\n";
let doc = loads(text)?;

assert_eq!(doc.get("name").and_then(Value::as_str), Some("Ada"));
assert_eq!(doc.get("age").and_then(Value::as_i64), Some(36));
```

- `loads(&str) -> Result<Value, Error>`: the result is always `Value::Dict`.
- `loads_bytes(&[u8])`: the same, for UTF-8 bytes (for example an HTTP body).
- Helpers on `Value`: `get`, `as_str`, `as_i64`, `as_f64`, `as_bool`, `as_list`.

### Writing

```rust
use tietopuu::{dumps, Value};

let doc = Value::Dict(vec![
    ("name".into(), Value::Str("Ada".into())),
    ("tags".into(), Value::List(vec![Value::Str("a".into()), Value::Str("b".into())])),
]);
print!("{}", dumps(&doc)?);
```

```
tietopuu 1

name  str    'Ada'
tags  str[]  'a' 'b'
```

The writer infers types and aligns columns. It returns an error for NaN or infinity, for invalid keys, for lists that nest or mix maps and scalars, for a top level that is not a map, and for nesting deeper than 64 levels. Mixed scalar lists become `any[]`.

### Errors

```rust
match loads("tietopuu 1\n\nage  int  x\n") {
    Err(e) => println!("{e}"),          // line 3: "x" is not a valid int
    Ok(_) => {}
}
```

## HTTP: media type and example server

| | |
|---|---|
| Media type | `application/vnd.tietopuu; version=1` |
| File extension | `.tietopuu` |
| Encoding | UTF-8 |

[`examples/server.rs`](examples/server.rs) is a small server built only on `std::net`. It shows content negotiation and parsing request bodies.

```bash
cargo run --example server
```

| Route | What it does |
|---|---|
| `GET /health` | health check |
| `GET /people` | list people |
| `POST /people` | add a person (`name` string, `age` int 0–150) |

JSON is the default in both directions. Tietopuu is used when you ask for it:

```bash
# read as Tietopuu
curl -H 'Accept: application/vnd.tietopuu' localhost:8080/people

# write as Tietopuu (use --data-binary, plain -d strips the newlines)
curl -i -X POST localhost:8080/people \
  -H 'Content-Type: application/vnd.tietopuu; version=1' \
  -H 'Accept: application/vnd.tietopuu' \
  --data-binary $'tietopuu 1\n\nname  str  \'Ada\'\nage   int  36\n'
```

| Status | When |
|---|---|
| `200` / `201` | success / created |
| `400` | unparseable body (the message includes the line number), bad request |
| `404` / `405` | unknown path / wrong method (with `Allow`) |
| `406` | `Accept` lists nothing the server can produce |
| `413` | body over 1 MiB |
| `415` | missing or unsupported `Content-Type`, or a version other than `1` |
| `422` | valid document, invalid data |

## Limits and safety

The parser is meant for untrusted input.

| Limit | Value |
|---|---|
| Document size | 8 MiB |
| Nesting depth | 64 |
| Number token length | 64 characters |
| `int` range (Rust) | `i64` |

There are no references, anchors, includes or custom tags, so parsing cannot expand into something larger than the input. The parser is a single pass over the lines with an explicit depth limit.

## Differences from the Python version

- `int` is limited to `i64` in Rust. Python accepts any size.
- Rust splits lines only on `\n` and `\r\n`. Python's `splitlines()` also splits on a few rarer characters.
- Floats with an exponent can print differently when written (`1e-7` in Rust, `1e-07` in Python). Both read back as the same number.

## Testing

```bash
cargo test
```

The tests in `tests/spec.rs` run the shared cases in `../spec`:

- every file in `spec/valid` must parse to the expected `.json`, and survive `dumps` then `loads` unchanged;
- every file in `spec/invalid` must fail on the line given in its `.err` file.

Set `TIETOPUU_SPEC=/path/to/spec` to use a different spec folder.

## Project layout

```
rust/
  Cargo.toml
  README.md
  src/lib.rs          parser and writer
  tests/spec.rs       shared spec tests
  examples/server.rs  std-only HTTP demo
```

## License

MIT.
