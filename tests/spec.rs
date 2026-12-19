use std::fs;
use std::path::{Path, PathBuf};

use tietopuu::{Value, dumps, loads};

fn spec_dir() -> PathBuf {
    match std::env::var("TIETOPUU_SPEC") {
        Ok(p) => PathBuf::from(p),
        Err(_) => Path::new(env!("CARGO_MANIFEST_DIR")).join("spec"),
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

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", dir.display(), e))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().map_or(false, |x| x == "tietopuu"))
        .collect();
    v.sort();
    v
}

#[test]
fn valid_cases() {
    let dir = spec_dir().join("valid");
    let mut failures = Vec::new();
    let all = files(&dir);
    assert!(!all.is_empty(), "no valid cases found in {}", dir.display());
    for f in all {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let text = fs::read_to_string(&f).unwrap();
        let expected: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(f.with_extension("json")).unwrap()).unwrap();
        match loads(&text) {
            Err(e) => failures.push(format!("{}: parse failed: {}", name, e)),
            Ok(got) => {
                if to_json(&got) != expected {
                    failures.push(format!("{}: data differs", name));
                    continue;
                }
                match dumps(&got).and_then(|t| loads(&t)) {
                    Ok(again) if again == got => {}
                    Ok(_) => failures.push(format!("{}: round trip changed data", name)),
                    Err(e) => failures.push(format!("{}: round trip failed: {}", name, e)),
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn invalid_cases() {
    let dir = spec_dir().join("invalid");
    let mut failures = Vec::new();
    let all = files(&dir);
    assert!(
        !all.is_empty(),
        "no invalid cases found in {}",
        dir.display()
    );
    for f in all {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let text = fs::read_to_string(&f).unwrap();
        let want: usize = fs::read_to_string(f.with_extension("err"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        match loads(&text) {
            Ok(_) => failures.push(format!("{}: should have failed", name)),
            Err(e) => {
                let got = e.line.unwrap_or(0);
                if got != want {
                    failures.push(format!(
                        "{}: expected line {}, got {} ({})",
                        name, want, got, e
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
