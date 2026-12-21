//! Keeps `docs/openapi.json` in step with the router.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn spec() -> Value {
    let path = manifest_dir().join("../../docs/openapi.json");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

fn route_literals(src: &str) -> Vec<String> {
    const NEEDLE: &str = ".route(";
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find(NEEDLE) {
        rest = &rest[i + NEEDLE.len()..];
        let after = rest.trim_start();
        if let Some(lit) = after.strip_prefix('"') {
            if let Some(end) = lit.find('"') {
                out.push(lit[..end].to_owned());
            }
        }
    }
    out
}

fn normalise(path: &str) -> String {
    path.split('/')
        .map(|seg| match seg.strip_prefix(':') {
            Some(name) => format!("{{{name}}}"),
            None => seg.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

fn router_paths() -> BTreeSet<String> {
    let src = manifest_dir().join("src");
    let mut files = vec![src.join("app.rs")];
    rust_files(&src.join("routes"), &mut files);
    let mut set = BTreeSet::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        set.extend(route_literals(&text).iter().map(|p| normalise(p)));
    }
    set
}

fn resolve<'a>(doc: &'a Value, pointer: &str) -> Option<&'a Value> {
    doc.pointer(pointer.strip_prefix('#')?)
}

fn collect_refs(v: &Value, at: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == "$ref" {
                    if let Some(s) = x.as_str() {
                        out.push((at.to_owned(), s.to_owned()));
                    }
                } else {
                    collect_refs(x, &format!("{at}/{k}"), out);
                }
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                collect_refs(x, &format!("{at}/{i}"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn spec_paths_equal_router_paths() {
    let doc = spec();
    let spec_paths: BTreeSet<String> = doc["paths"]
        .as_object()
        .expect("paths object")
        .keys()
        .cloned()
        .collect();
    let routes = router_paths();
    assert!(
        routes.len() > 50,
        "route scan found only {} routes; did the router move?",
        routes.len()
    );
    let missing_in_spec: Vec<_> = routes.difference(&spec_paths).collect();
    let missing_in_router: Vec<_> = spec_paths.difference(&routes).collect();
    assert!(
        missing_in_spec.is_empty() && missing_in_router.is_empty(),
        "docs/openapi.json and the router disagree.\n  routes missing from the spec: {missing_in_spec:?}\n  spec paths without a route: {missing_in_router:?}"
    );
}

#[test]
fn every_operation_is_complete() {
    let doc = spec();
    assert!(
        doc["openapi"]
            .as_str()
            .is_some_and(|v| v.starts_with("3.1")),
        "openapi must be 3.1.x"
    );
    assert_eq!(
        doc["info"]["version"],
        env!("CARGO_PKG_VERSION"),
        "info.version must equal the crate version"
    );
    let declared: BTreeSet<&str> = doc["tags"]
        .as_array()
        .expect("tags array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    let mut ids = BTreeSet::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        let item = item.as_object().unwrap();
        let methods: Vec<&String> = item.keys().collect();
        if !path.starts_with("/api/notify/") {
            assert_eq!(methods, ["get"], "{path}: only GET is served");
        }
        let methods = methods.len() - usize::from(item.contains_key("parameters"));
        assert!(methods > 0, "{path}: no operation");
        for (method, op) in item {
            if method == "parameters" {
                continue;
            }
            assert!(
                ["get", "post", "put", "patch", "delete"].contains(&method.as_str()),
                "{path}: unexpected method {method}"
            );
            let id = op["operationId"]
                .as_str()
                .unwrap_or_else(|| panic!("{path} {method}: operationId missing"));
            assert!(ids.insert(id), "{path}: duplicate operationId {id}");
            let tags = op["tags"]
                .as_array()
                .unwrap_or_else(|| panic!("{path} {method}: tags missing"));
            assert!(!tags.is_empty(), "{path} {method}: tags empty");
            for t in tags {
                let t = t.as_str().unwrap();
                assert!(declared.contains(t), "{path}: undeclared tag {t}");
            }
            assert!(
                ["200", "201", "204"]
                    .iter()
                    .any(|code| op["responses"][code].is_object()),
                "{path} {method}: no 200, 201 or 204 response"
            );
        }
    }
}

#[test]
fn path_templates_have_path_parameters() {
    let doc = spec();
    for (path, item) in doc["paths"].as_object().unwrap() {
        let shared = item["parameters"].as_array().cloned().unwrap_or_default();
        let templated: BTreeSet<String> = path
            .split('/')
            .filter_map(|s| s.strip_prefix('{')?.strip_suffix('}').map(str::to_owned))
            .collect();
        for (method, op) in item.as_object().unwrap() {
            if method == "parameters" {
                continue;
            }
            let own = op["parameters"].as_array().cloned().unwrap_or_default();
            let declared: BTreeSet<String> = shared
                .iter()
                .chain(&own)
                .filter_map(|p| {
                    let p = match p["$ref"].as_str() {
                        Some(r) => resolve(&doc, r)?,
                        None => p,
                    };
                    (p["in"] == "path").then(|| p["name"].as_str().unwrap().to_owned())
                })
                .collect();
            assert_eq!(
                declared, templated,
                "{path} {method}: path parameters differ from the template"
            );
        }
    }
}

#[test]
fn every_ref_resolves() {
    let doc = spec();
    let mut refs = Vec::new();
    collect_refs(&doc, "", &mut refs);
    assert!(!refs.is_empty());
    let bad: Vec<_> = refs
        .iter()
        .filter(|(_, r)| resolve(&doc, r).is_none())
        .collect();
    assert!(
        bad.is_empty(),
        "unresolved $ref (location, target): {bad:?}"
    );
}

#[test]
fn route_scan_handles_multiline_calls() {
    let src = "Router::new()\n.route(\"/a\", get(x))\n.route(\n    \"/b/{c}\",\n    get(y),\n)\n// .route(foo)\n";
    assert_eq!(route_literals(src), ["/a", "/b/{c}"]);
    assert_eq!(normalise("/u/:id/x"), "/u/{id}/x");
}
