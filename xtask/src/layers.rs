//! The `layers` check: every crate only depends on lower layers (docs/architecture.md §1).
//!
//! It reads the workspace from `cargo metadata --no-deps`, which lists every workspace package
//! with the dependencies its manifest declares (normal, dev and build). Then it checks:
//!
//! - every workspace package is in [`LAYERS`];
//! - a dependency on another workspace package points to a strictly lower layer;
//! - only `ui-kit` and `ui` declare a toolkit crate (egui, eframe, winit, wgpu);
//! - only `platform-*` crates declare an OS desktop crate (ashpd, zbus, windows, objc2, ...).
//!
//! The rules apply to declared dependencies, so a dev-dependency that climbs a layer fails too.

use std::collections::BTreeMap;

use crate::ci::{Ctx, StepResult};

/// Where a workspace package sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// L0 to L6 and the app (7). A crate may depend on workspace crates in lower ranks only.
    Rank(u8),
    /// Project tooling (`xtask`): depends on no workspace crate, and nothing depends on it.
    Tool,
}

impl Layer {
    fn label(self) -> String {
        match self {
            Layer::Rank(7) => "app".into(),
            Layer::Rank(n) => format!("L{n}"),
            Layer::Tool => "tool".into(),
        }
    }
}

/// The layer table, by package name. Keep in step with docs/architecture.md §1; a new crate
/// is registered here in the same commit.
pub const LAYERS: &[(&str, Layer)] = &[
    ("shade-core", Layer::Rank(0)),
    ("shade-fs", Layer::Rank(1)),
    ("shade-color", Layer::Rank(1)),
    ("shade-doc", Layer::Rank(1)),
    ("shade-render", Layer::Rank(1)),
    ("shade-measure", Layer::Rank(1)),
    ("shade-canvas", Layer::Rank(2)),
    ("shade-platform", Layer::Rank(2)),
    ("shade-platform-linux", Layer::Rank(3)),
    ("shade-platform-windows", Layer::Rank(3)),
    ("shade-platform-macos", Layer::Rank(3)),
    ("shade-engine", Layer::Rank(4)),
    ("shade-mcp", Layer::Rank(5)),
    ("shade-control", Layer::Rank(5)),
    ("shade-ui-kit", Layer::Rank(5)),
    ("shade-ui", Layer::Rank(6)),
    ("shade", Layer::Rank(7)),
    ("xtask", Layer::Tool),
];

/// Packages allowed to declare a toolkit crate.
const TOOLKIT_USERS: &[&str] = &["shade-ui-kit", "shade-ui"];

/// Prefix of the packages allowed to declare an OS desktop crate.
const PLATFORM_PREFIX: &str = "shade-platform-";

fn is_toolkit(dep: &str) -> bool {
    matches!(dep, "egui" | "eframe" | "winit" | "wgpu")
        || ["egui_", "egui-", "wgpu-"]
            .iter()
            .any(|p| dep.starts_with(p))
}

fn is_os_desktop(dep: &str) -> bool {
    matches!(
        dep,
        "ashpd"
            | "zbus"
            | "ksni"
            | "tray-icon"
            | "wayland-client"
            | "x11rb"
            | "windows"
            | "windows-sys"
            | "objc2"
    ) || dep.starts_with("objc2-")
}

/// One workspace package and the package names of the dependencies it declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub deps: Vec<String>,
}

/// Runs the check against the workspace at `ctx.root`.
pub fn run(ctx: &Ctx) -> StepResult {
    let mut cmd = ctx.cargo();
    cmd.args(["metadata", "--format-version", "1", "--no-deps"]);
    cmd.stdout(std::process::Stdio::piped());
    let out = cmd
        .output()
        .map_err(|e| format!("could not start `cargo metadata`: {e}"))?;
    if !out.status.success() {
        return Err(format!("`cargo metadata` failed ({})", out.status));
    }
    let text = String::from_utf8(out.stdout)
        .map_err(|_| "`cargo metadata` printed invalid UTF-8".to_string())?;
    let packages = parse_metadata(&text)?;
    if !is_shade_workspace(&packages, LAYERS) {
        ctx.say("layers: no crate from the layer table here, not a Shade workspace, skipping");
        return Ok(());
    }
    let problems = check(&packages, LAYERS);
    if problems.is_empty() {
        ctx.say(&format!(
            "layers: {} workspace crates respect the layer table",
            packages.len()
        ));
        return Ok(());
    }
    for p in &problems {
        ctx.say(&format!("  {p}"));
    }
    Err(format!("{} layering problem(s)", problems.len()))
}

/// True when at least one package is in `table`. Scratch workspaces (such as the gate's own
/// test fixtures in `ci.rs`) hold none and are not checked; Shade itself always holds them all.
pub fn is_shade_workspace(packages: &[Package], table: &[(&str, Layer)]) -> bool {
    packages
        .iter()
        .any(|p| table.iter().any(|(name, _)| *name == p.name))
}

/// Checks `packages` against `table`. Returns one line per problem, sorted, empty if clean.
pub fn check(packages: &[Package], table: &[(&str, Layer)]) -> Vec<String> {
    let layer_of: BTreeMap<&str, Layer> = table.iter().copied().collect();
    let workspace: Vec<&str> = packages.iter().map(|p| p.name.as_str()).collect();
    let mut problems = Vec::new();
    for pkg in packages {
        let Some(&from) = layer_of.get(pkg.name.as_str()) else {
            problems.push(format!(
                "`{}` is not in the layer table (xtask/src/layers.rs)",
                pkg.name
            ));
            continue;
        };
        for dep in &pkg.deps {
            if workspace.contains(&dep.as_str()) {
                let Some(&to) = layer_of.get(dep.as_str()) else {
                    // Reported once as a missing crate above.
                    continue;
                };
                let allowed = match (from, to) {
                    (Layer::Rank(a), Layer::Rank(b)) => b < a,
                    _ => false,
                };
                if !allowed {
                    problems.push(format!(
                        "`{}` ({}) depends on `{}` ({}): a crate may only depend on lower layers",
                        pkg.name,
                        from.label(),
                        dep,
                        to.label()
                    ));
                }
            } else if is_toolkit(dep) && !TOOLKIT_USERS.contains(&pkg.name.as_str()) {
                problems.push(format!(
                    "`{}` depends on `{dep}`: only ui-kit and ui may use the UI toolkit",
                    pkg.name
                ));
            } else if is_os_desktop(dep) && !pkg.name.starts_with(PLATFORM_PREFIX) {
                problems.push(format!(
                    "`{}` depends on `{dep}`: only platform-* crates may use OS desktop APIs",
                    pkg.name
                ));
            }
        }
    }
    problems.sort();
    problems.dedup();
    problems
}

/// Pulls the workspace packages and their declared dependency names out of the JSON from
/// `cargo metadata --no-deps`. A renamed dependency is reported by its real package name.
pub fn parse_metadata(text: &str) -> Result<Vec<Package>, String> {
    let root = json::parse(text)?;
    let packages = root
        .get("packages")
        .and_then(json::Value::as_array)
        .ok_or("`cargo metadata` output has no `packages` list")?;
    let mut out = Vec::new();
    for pkg in packages {
        let name = pkg
            .get("name")
            .and_then(json::Value::as_str)
            .ok_or("a package in `cargo metadata` has no name")?;
        let mut deps = Vec::new();
        for dep in pkg
            .get("dependencies")
            .and_then(json::Value::as_array)
            .unwrap_or(&[])
        {
            let dep_name = dep
                .get("name")
                .and_then(json::Value::as_str)
                .ok_or_else(|| format!("a dependency of `{name}` has no name"))?;
            if !deps.iter().any(|d| d == dep_name) {
                deps.push(dep_name.to_string());
            }
        }
        out.push(Package {
            name: name.to_string(),
            deps,
        });
    }
    Ok(out)
}

/// A small JSON reader, enough for `cargo metadata`, so xtask needs no dependencies.
mod json {
    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Number(f64),
        String(String),
        Array(Vec<Value>),
        Object(Vec<(String, Value)>),
    }

    impl Value {
        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }

        pub fn as_str(&self) -> Option<&str> {
            match self {
                Value::String(s) => Some(s),
                _ => None,
            }
        }

        pub fn as_array(&self) -> Option<&[Value]> {
            match self {
                Value::Array(items) => Some(items),
                _ => None,
            }
        }
    }

    pub fn parse(text: &str) -> Result<Value, String> {
        let mut p = Parser {
            src: text.as_bytes(),
            pos: 0,
        };
        let value = p.value(0)?;
        p.ws();
        if p.pos != p.src.len() {
            return Err(p.err("trailing characters"));
        }
        Ok(value)
    }

    struct Parser<'a> {
        src: &'a [u8],
        pos: usize,
    }

    impl Parser<'_> {
        fn err(&self, what: &str) -> String {
            format!(
                "bad JSON from `cargo metadata` at byte {}: {what}",
                self.pos
            )
        }

        fn ws(&mut self) {
            while let Some(b' ' | b'\n' | b'\r' | b'\t') = self.src.get(self.pos) {
                self.pos += 1;
            }
        }

        fn peek(&self) -> Option<u8> {
            self.src.get(self.pos).copied()
        }

        fn eat(&mut self, byte: u8) -> Result<(), String> {
            if self.peek() == Some(byte) {
                self.pos += 1;
                Ok(())
            } else {
                Err(self.err(&format!("expected `{}`", byte as char)))
            }
        }

        fn literal(&mut self, word: &str, value: Value) -> Result<Value, String> {
            if self.src[self.pos..].starts_with(word.as_bytes()) {
                self.pos += word.len();
                Ok(value)
            } else {
                Err(self.err("unknown literal"))
            }
        }

        fn value(&mut self, depth: usize) -> Result<Value, String> {
            if depth > 128 {
                return Err(self.err("nested too deep"));
            }
            self.ws();
            match self.peek() {
                Some(b'{') => self.object(depth),
                Some(b'[') => self.array(depth),
                Some(b'"') => self.string().map(Value::String),
                Some(b't') => self.literal("true", Value::Bool(true)),
                Some(b'f') => self.literal("false", Value::Bool(false)),
                Some(b'n') => self.literal("null", Value::Null),
                Some(b'-' | b'0'..=b'9') => self.number(),
                _ => Err(self.err("expected a value")),
            }
        }

        fn object(&mut self, depth: usize) -> Result<Value, String> {
            self.eat(b'{')?;
            let mut fields = Vec::new();
            self.ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(Value::Object(fields));
            }
            loop {
                self.ws();
                let key = self.string()?;
                self.ws();
                self.eat(b':')?;
                fields.push((key, self.value(depth + 1)?));
                self.ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        return Ok(Value::Object(fields));
                    }
                    _ => return Err(self.err("expected `,` or `}`")),
                }
            }
        }

        fn array(&mut self, depth: usize) -> Result<Value, String> {
            self.eat(b'[')?;
            let mut items = Vec::new();
            self.ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(Value::Array(items));
            }
            loop {
                items.push(self.value(depth + 1)?);
                self.ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        return Ok(Value::Array(items));
                    }
                    _ => return Err(self.err("expected `,` or `]`")),
                }
            }
        }

        fn number(&mut self) -> Result<Value, String> {
            let start = self.pos;
            while let Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
            std::str::from_utf8(&self.src[start..self.pos])
                .ok()
                .and_then(|s| s.parse().ok())
                .map(Value::Number)
                .ok_or_else(|| self.err("bad number"))
        }

        fn hex4(&mut self) -> Result<u32, String> {
            let digits = self
                .src
                .get(self.pos..self.pos + 4)
                .and_then(|d| std::str::from_utf8(d).ok())
                .and_then(|d| u32::from_str_radix(d, 16).ok())
                .ok_or_else(|| self.err("bad \\u escape"))?;
            self.pos += 4;
            Ok(digits)
        }

        fn string(&mut self) -> Result<String, String> {
            self.eat(b'"')?;
            let mut out = Vec::new();
            loop {
                let Some(byte) = self.peek() else {
                    return Err(self.err("unterminated string"));
                };
                self.pos += 1;
                match byte {
                    b'"' => break,
                    b'\\' => {
                        let Some(esc) = self.peek() else {
                            return Err(self.err("unterminated escape"));
                        };
                        self.pos += 1;
                        let ch = match esc {
                            b'"' => '"',
                            b'\\' => '\\',
                            b'/' => '/',
                            b'b' => '\u{8}',
                            b'f' => '\u{c}',
                            b'n' => '\n',
                            b'r' => '\r',
                            b't' => '\t',
                            b'u' => {
                                let hi = self.hex4()?;
                                let code = if (0xD800..0xDC00).contains(&hi) {
                                    self.eat(b'\\')?;
                                    self.eat(b'u')?;
                                    let lo = self.hex4()?;
                                    if !(0xDC00..0xE000).contains(&lo) {
                                        return Err(self.err("bad surrogate pair"));
                                    }
                                    0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                                } else {
                                    hi
                                };
                                char::from_u32(code).ok_or_else(|| self.err("bad code point"))?
                            }
                            _ => return Err(self.err("unknown escape")),
                        };
                        let mut buf = [0; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    _ => out.push(byte),
                }
            }
            String::from_utf8(out).map_err(|_| self.err("invalid UTF-8 in string"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, deps: &[&str]) -> Package {
        Package {
            name: name.into(),
            deps: deps.iter().map(|d| d.to_string()).collect(),
        }
    }

    /// Every crate in the table, with no dependencies.
    fn scaffold() -> Vec<Package> {
        LAYERS.iter().map(|(name, _)| pkg(name, &[])).collect()
    }

    fn with(mut packages: Vec<Package>, name: &str, deps: &[&str]) -> Vec<Package> {
        for p in &mut packages {
            if p.name == name {
                p.deps = deps.iter().map(|d| d.to_string()).collect();
            }
        }
        packages
    }

    #[test]
    fn downward_dependencies_pass() {
        let packages = with(
            with(
                with(
                    scaffold(),
                    "shade-engine",
                    &["shade-core", "shade-platform"],
                ),
                "shade-ui",
                &["shade-engine", "shade-ui-kit", "egui", "eframe"],
            ),
            "shade-platform-linux",
            &["shade-platform", "ashpd", "zbus", "serde"],
        );
        let packages = with(
            packages,
            "shade",
            &["shade-ui", "shade-core", "shade-engine"],
        );
        assert_eq!(check(&packages, LAYERS), Vec::<String>::new());
    }

    #[test]
    fn upward_dependency_is_rejected_naming_both_crates() {
        let packages = with(scaffold(), "shade-core", &["shade-engine"]);
        let problems = check(&packages, LAYERS);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("`shade-core` (L0)"), "{}", problems[0]);
        assert!(
            problems[0].contains("`shade-engine` (L4)"),
            "{}",
            problems[0]
        );
    }

    #[test]
    fn same_layer_dependency_is_rejected() {
        let packages = with(scaffold(), "shade-doc", &["shade-color"]);
        let problems = check(&packages, LAYERS);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("`shade-doc` (L1) depends on `shade-color` (L1)"));
    }

    #[test]
    fn fs_sits_above_core_and_beside_the_other_l1_crates() {
        let ok = with(scaffold(), "shade-fs", &["shade-core"]);
        assert_eq!(check(&ok, LAYERS), Vec::<String>::new());
        let same = check(&with(scaffold(), "shade-color", &["shade-fs"]), LAYERS);
        assert_eq!(same.len(), 1, "{same:?}");
        assert!(same[0].contains("`shade-color` (L1) depends on `shade-fs` (L1)"));
        let up = check(&with(scaffold(), "shade-core", &["shade-fs"]), LAYERS);
        assert_eq!(up.len(), 1, "{up:?}");
    }

    #[test]
    fn crate_missing_from_the_table_is_rejected() {
        let mut packages = scaffold();
        packages.push(pkg("shade-new", &["shade-core"]));
        packages = with(packages, "shade", &["shade-new"]);
        let problems = check(&packages, LAYERS);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("`shade-new` is not in the layer table"));
    }

    #[test]
    fn xtask_stays_apart_from_the_workspace() {
        let up = check(&with(scaffold(), "xtask", &["shade-core"]), LAYERS);
        assert_eq!(up.len(), 1, "{up:?}");
        assert!(up[0].contains("`xtask` (tool) depends on `shade-core` (L0)"));
        let down = check(&with(scaffold(), "shade", &["xtask"]), LAYERS);
        assert_eq!(down.len(), 1, "{down:?}");
        assert!(down[0].contains("`shade` (app) depends on `xtask` (tool)"));
    }

    #[test]
    fn toolkit_outside_ui_is_rejected() {
        for dep in ["egui", "eframe", "winit", "wgpu", "egui_extras"] {
            let problems = check(&with(scaffold(), "shade-engine", &[dep]), LAYERS);
            assert_eq!(problems.len(), 1, "{dep}: {problems:?}");
            assert!(problems[0].contains(&format!("`shade-engine` depends on `{dep}`")));
            assert!(problems[0].contains("only ui-kit and ui"));
        }
        let ok = with(scaffold(), "shade-ui-kit", &["egui", "wgpu"]);
        assert_eq!(check(&ok, LAYERS), Vec::<String>::new());
    }

    #[test]
    fn os_desktop_crates_outside_platform_are_rejected() {
        for dep in [
            "ashpd",
            "zbus",
            "wayland-client",
            "x11rb",
            "windows",
            "windows-sys",
            "objc2",
            "objc2-app-kit",
        ] {
            let problems = check(&with(scaffold(), "shade-ui", &[dep]), LAYERS);
            assert_eq!(problems.len(), 1, "{dep}: {problems:?}");
            assert!(problems[0].contains("only platform-* crates"));
        }
        // The `platform` traits crate is not a backend.
        let traits = check(&with(scaffold(), "shade-platform", &["zbus"]), LAYERS);
        assert_eq!(traits.len(), 1, "{traits:?}");
        let ok = with(
            scaffold(),
            "shade-platform-macos",
            &["objc2", "objc2-app-kit"],
        );
        assert_eq!(check(&ok, LAYERS), Vec::<String>::new());
    }

    #[test]
    fn parses_cargo_metadata_output() {
        let text = r#"{
            "packages": [
                {"name": "shade-core", "dependencies": []},
                {"name": "shade", "id": "x", "dependencies": [
                    {"name": "shade-core", "rename": null, "kind": null, "optional": false,
                     "path": "/w/crates/core", "features": []},
                    {"name": "shade-engine", "rename": "eng", "kind": "dev", "req": "*"},
                    {"name": "shade-core", "kind": "build"}
                ], "authors": ["A \"B\" \u00e9 \ud83d\ude00"], "n": -1.5e3, "t": true}
            ],
            "version": 1, "workspace_root": "/w"
        }"#;
        let packages = parse_metadata(text).unwrap();
        assert_eq!(
            packages,
            vec![
                pkg("shade-core", &[]),
                pkg("shade", &["shade-core", "shade-engine"]),
            ]
        );
    }

    #[test]
    fn bad_metadata_is_an_error_not_a_panic() {
        for text in ["", "{", "[1,]", "{\"packages\": 3}", "\"\\q\"", "{} x"] {
            assert!(parse_metadata(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn foreign_workspace_is_skipped_but_a_new_shade_crate_is_not() {
        assert!(!is_shade_workspace(&[pkg("fixture", &[])], LAYERS));
        let mut packages = scaffold();
        packages.push(pkg("fixture", &[]));
        assert!(is_shade_workspace(&packages, LAYERS));
        assert_eq!(check(&packages, LAYERS).len(), 1);
    }

    #[test]
    fn real_workspace_passes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let ctx = Ctx {
            quiet: true,
            ..Ctx::new(root)
        };
        assert_eq!(run(&ctx), Ok(()));
    }
}
