//! The `deps` check: third-party licences and the pure Rust rule (no C/C++ build deps, no
//! GPL/LGPL). See AGENTS.md rule 9 and docs/architecture.md §2.
//!
//! A workspace without the allow file allows nothing. It reads the resolved tree from `cargo metadata` (all targets and platforms, so Windows and
//! macOS deps are checked on Linux too) and the allow-lists in `xtask/deps-allow.toml`.
//!
//! - **Native code.** A package is native when it has a `links` key, its name ends in `-sys`,
//!   or it has a build dependency on a C build tool ([`C_BUILD_TOOLS`]). A native package fails
//!   unless a `[[native]]` entry names it, and then only when every workspace crate that pulls
//!   it in matches the entry's `under` patterns. An entry can also pin features: each of its
//!   `with-features` must be on and none of its `without-features` may be, so the feature that
//!   keeps a crate from compiling C (wayland-sys `dlopen`) cannot be dropped unnoticed.
//! - **Licences.** Each third-party package's SPDX `license` expression must be satisfiable with allowed
//!   licences: `[[licence]]` entries for everyone, `[[crate-licence]]` entries for one crate
//!   (MPL-2.0 goes there, after review). For `A OR B` one allowed side is enough; for `A AND B`
//!   both must be allowed. GPL, LGPL and AGPL can never be allowed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::ci::{Ctx, StepResult};

/// Build dependencies that mean a crate compiles or links C/C++ code.
pub const C_BUILD_TOOLS: &[&str] = &[
    "autotools",
    "bindgen",
    "cc",
    "cmake",
    "cxx-build",
    "pkg-config",
    "pkgconf",
    "system-deps",
    "vcpkg",
];

/// Where the allow-lists live, relative to the workspace root.
pub const ALLOW_FILE: &str = "xtask/deps-allow.toml";

/// Runs the check against the workspace at `ctx.root`.
pub fn run(ctx: &Ctx) -> StepResult {
    let allow_path = ctx.root.join(ALLOW_FILE);
    let allow = match std::fs::read_to_string(&allow_path) {
        Ok(text) => Allow::parse(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            ctx.say(&format!("deps: note: no {ALLOW_FILE}, nothing is allowed"));
            Allow::default()
        }
        Err(e) => return Err(format!("cannot read {}: {e}", allow_path.display())),
    };
    let metadata = cargo_metadata(ctx, &ctx.root)?;
    let tree = Tree::from_metadata(&metadata)?;
    let report = check(&tree, &allow);
    for note in &report.notes {
        ctx.say(&format!("deps: note: {note}"));
    }
    for problem in &report.problems {
        ctx.say(&format!("deps: {problem}"));
    }
    if report.problems.is_empty() {
        ctx.say(&format!("deps: {} packages checked", tree.packages.len()));
        Ok(())
    } else {
        Err(format!(
            "{} problem(s) in the dependency tree",
            report.problems.len()
        ))
    }
}

/// `cargo metadata` for the workspace, as JSON. Offline once `Cargo.lock` and the sources exist.
fn cargo_metadata(ctx: &Ctx, root: &Path) -> Result<Value, String> {
    let mut cmd = ctx.cargo();
    cmd.current_dir(root)
        .args(["metadata", "--format-version", "1"])
        .stdout(std::process::Stdio::piped());
    let out = cmd
        .output()
        .map_err(|e| format!("could not start `cargo metadata`: {e}"))?;
    if !out.status.success() {
        return Err(format!("`cargo metadata` failed ({})", out.status));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("bad `cargo metadata` output: {e}"))
}

/// The allow-lists from `deps-allow.toml`.
#[derive(Debug, Default)]
pub struct Allow {
    /// SPDX ids any crate may use.
    pub licences: BTreeSet<String>,
    /// Extra SPDX ids for one crate: (crate, id).
    pub crate_licences: BTreeSet<(String, String)>,
    /// Native crates that are allowed, and where.
    pub native: Vec<NativeRule>,
}

/// One `[[native]]` entry.
#[derive(Debug, Clone)]
pub struct NativeRule {
    /// Crate name pattern (`name` or `prefix*`).
    pub krate: String,
    /// Workspace crate patterns that may pull it in. Empty means any.
    pub under: Vec<String>,
    /// Features that must be on in the resolved tree.
    pub with_features: Vec<String>,
    /// Features that must be off in the resolved tree.
    pub without_features: Vec<String>,
}

impl Allow {
    /// Parses and validates the allow file. Every entry needs a non-empty `reason`.
    pub fn parse(text: &str) -> Result<Allow, String> {
        let table: toml::Table = text
            .parse()
            .map_err(|e| format!("{ALLOW_FILE} is not valid TOML: {e}"))?;
        let mut allow = Allow::default();
        for (key, value) in &table {
            let entries = value
                .as_array()
                .ok_or_else(|| format!("{ALLOW_FILE}: `{key}` must be an array of tables"))?;
            for entry in entries {
                let entry = entry
                    .as_table()
                    .ok_or_else(|| format!("{ALLOW_FILE}: `{key}` entries must be tables"))?;
                let field = |name: &str| -> Result<String, String> {
                    match entry.get(name).and_then(|v| v.as_str()) {
                        Some(s) if !s.trim().is_empty() => Ok(s.to_string()),
                        _ => Err(format!(
                            "{ALLOW_FILE}: a `{key}` entry needs a non-empty `{name}`"
                        )),
                    }
                };
                field("reason")?;
                match key.as_str() {
                    "licence" => {
                        let id = field("id")?;
                        check_not_copyleft(&id)?;
                        if normalise(&id).eq_ignore_ascii_case("MPL-2.0") {
                            return Err(format!(
                                "{ALLOW_FILE}: MPL-2.0 is allowed per crate only, in [[crate-licence]]"
                            ));
                        }
                        allow.licences.insert(normalise(&id));
                    }
                    "crate-licence" => {
                        let id = field("id")?;
                        check_not_copyleft(&id)?;
                        allow
                            .crate_licences
                            .insert((field("crate")?, normalise(&id)));
                    }
                    "native" => {
                        let list = |name: &str| -> Result<Vec<String>, String> {
                            match entry.get(name) {
                                None => Ok(Vec::new()),
                                Some(v) => v
                                    .as_array()
                                    .and_then(|a| {
                                        a.iter()
                                            .map(|s| s.as_str().map(str::to_string))
                                            .collect::<Option<Vec<_>>>()
                                    })
                                    .ok_or_else(|| {
                                        format!("{ALLOW_FILE}: `{name}` must be a list of strings")
                                    }),
                            }
                        };
                        if let Some(extra) = entry.keys().find(|k| {
                            ![
                                "crate",
                                "under",
                                "reason",
                                "with-features",
                                "without-features",
                            ]
                            .contains(&k.as_str())
                        }) {
                            return Err(format!("{ALLOW_FILE}: unknown [[native]] key `{extra}`"));
                        }
                        allow.native.push(NativeRule {
                            krate: field("crate")?,
                            under: list("under")?,
                            with_features: list("with-features")?,
                            without_features: list("without-features")?,
                        });
                    }
                    other => return Err(format!("{ALLOW_FILE}: unknown section `{other}`")),
                }
            }
        }
        Ok(allow)
    }
}

fn check_not_copyleft(id: &str) -> Result<(), String> {
    if is_copyleft(&normalise(id)) {
        Err(format!(
            "{ALLOW_FILE}: `{id}` can never be allowed (GPL, LGPL and AGPL always fail)"
        ))
    } else {
        Ok(())
    }
}

/// One package in the resolved tree.
#[derive(Debug, Clone, Default)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub links: Option<String>,
    /// Names of packages it uses as build dependencies.
    pub build_deps: BTreeSet<String>,
    /// Ids of every package it depends on (any kind).
    pub deps: Vec<String>,
    /// Features turned on in the resolved tree (all targets unified).
    pub features: BTreeSet<String>,
    pub workspace: bool,
}

/// The resolved tree, keyed by package id.
#[derive(Debug, Default)]
pub struct Tree {
    pub packages: BTreeMap<String, Package>,
}

impl Tree {
    /// Builds the tree from `cargo metadata --format-version 1` output.
    pub fn from_metadata(meta: &Value) -> Result<Tree, String> {
        let bad = |what: &str| format!("`cargo metadata` output has no {what}");
        let members: BTreeSet<&str> = meta["workspace_members"]
            .as_array()
            .ok_or_else(|| bad("workspace_members"))?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let mut tree = Tree::default();
        for p in meta["packages"].as_array().ok_or_else(|| bad("packages"))? {
            let id = p["id"].as_str().ok_or_else(|| bad("package id"))?;
            let text = |k: &str| p[k].as_str().map(str::to_string);
            tree.packages.insert(
                id.to_string(),
                Package {
                    name: text("name").ok_or_else(|| bad("package name"))?,
                    version: text("version").unwrap_or_default(),
                    license: text("license"),
                    links: text("links"),
                    workspace: members.contains(id),
                    ..Package::default()
                },
            );
        }
        let nodes = meta["resolve"]["nodes"]
            .as_array()
            .ok_or_else(|| bad("resolve graph (was it run with --no-deps?)"))?;
        for node in nodes {
            let id = node["id"].as_str().ok_or_else(|| bad("node id"))?;
            let mut deps = Vec::new();
            let mut build_deps = BTreeSet::new();
            for dep in node["deps"].as_array().into_iter().flatten() {
                let Some(dep_id) = dep["pkg"].as_str() else {
                    continue;
                };
                deps.push(dep_id.to_string());
                let is_build = dep["dep_kinds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|k| k["kind"].as_str() == Some("build"));
                if is_build && let Some(p) = tree.packages.get(dep_id) {
                    build_deps.insert(p.name.clone());
                }
            }
            if let Some(p) = tree.packages.get_mut(id) {
                p.deps = deps;
                p.build_deps = build_deps;
                p.features = node["features"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
            }
        }
        Ok(tree)
    }

    /// For each package, the workspace crates that pull it in without going through another
    /// workspace crate. A workspace crate owns itself.
    pub fn owners(&self) -> BTreeMap<&str, BTreeSet<&str>> {
        let mut owners: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (root_id, root) in self.packages.iter().filter(|(_, p)| p.workspace) {
            let mut stack = vec![root_id.as_str()];
            let mut seen = BTreeSet::new();
            while let Some(id) = stack.pop() {
                if !seen.insert(id) {
                    continue;
                }
                owners.entry(id).or_default().insert(root.name.as_str());
                let Some(p) = self.packages.get(id) else {
                    continue;
                };
                for dep in &p.deps {
                    if self.packages.get(dep).is_some_and(|d| !d.workspace) {
                        stack.push(dep);
                    }
                }
            }
        }
        owners
    }
}

/// What the check found.
#[derive(Debug, Default)]
pub struct Report {
    /// One line per failure.
    pub problems: Vec<String>,
    /// Informational lines (unused allow entries).
    pub notes: Vec<String>,
}

/// Checks every package in `tree` against `allow`.
pub fn check(tree: &Tree, allow: &Allow) -> Report {
    let mut report = Report::default();
    let owners = tree.owners();
    let mut used_native = BTreeSet::new();
    for (id, p) in &tree.packages {
        let label = format!("{} {}", p.name, p.version);
        if !p.workspace
            && let Err(why) = licence_ok(p, allow)
        {
            report.problems.push(format!("licence: {label}: {why}"));
        }
        let native = native_reason(p);
        let from: Vec<&str> = owners
            .get(id.as_str())
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default();
        let rules: Vec<(usize, &NativeRule)> = allow
            .native
            .iter()
            .enumerate()
            .filter(|(_, r)| matches(&r.krate, &p.name))
            .collect();
        // A matching entry scopes its crates even when they look pure Rust (most of the
        // objc2 family has no `links` key), so the platform-only rule always holds.
        let why = match (&native, rules.is_empty()) {
            (None, true) => continue,
            (Some(why), true) => {
                report.problems.push(format!(
                    "native: {label} ({why}) is not on the [[native]] allow-list"
                ));
                continue;
            }
            (Some(why), false) => why.clone(),
            (None, false) => "on the [[native]] list".to_string(),
        };
        let outside: Vec<&str> = from
            .iter()
            .copied()
            .filter(|w| {
                !rules
                    .iter()
                    .any(|(_, r)| r.under.is_empty() || r.under.iter().any(|u| matches(u, w)))
            })
            .collect();
        used_native.extend(rules.iter().map(|(i, _)| *i));
        for (_, rule) in &rules {
            for f in rule
                .with_features
                .iter()
                .filter(|f| !p.features.contains(*f))
            {
                report.problems.push(format!(
                    "native: {label} ({why}) needs feature `{f}` on, as its [[native]] entry says"
                ));
            }
            for f in rule
                .without_features
                .iter()
                .filter(|f| p.features.contains(*f))
            {
                report.problems.push(format!(
                    "native: {label} ({why}) has feature `{f}` on, which its [[native]] entry forbids"
                ));
            }
        }
        if !outside.is_empty() {
            report.problems.push(format!(
                "native: {label} ({why}) is pulled in by {}, outside its allowed crates",
                outside.join(", ")
            ));
        }
    }
    for (i, rule) in allow.native.iter().enumerate() {
        if !used_native.contains(&i) {
            report.notes.push(format!(
                "[[native]] `{}` matches nothing in the tree yet",
                rule.krate
            ));
        }
    }
    report
}

/// Why a package counts as native code, or `None` if it is pure Rust.
pub fn native_reason(p: &Package) -> Option<String> {
    if let Some(links) = &p.links {
        return Some(format!("links = \"{links}\""));
    }
    if p.name.ends_with("-sys") {
        return Some("name ends in -sys".into());
    }
    let tools: Vec<&str> = C_BUILD_TOOLS
        .iter()
        .copied()
        .filter(|t| p.build_deps.contains(*t))
        .collect();
    if tools.is_empty() {
        None
    } else {
        Some(format!("build-depends on {}", tools.join(", ")))
    }
}

/// `name` or `prefix*` glob match.
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => pattern == name,
    }
}

fn licence_ok(p: &Package, allow: &Allow) -> Result<(), String> {
    let Some(expr) = p.license.as_deref() else {
        return Err("no SPDX `license` field".into());
    };
    let parsed = Expr::parse(expr).map_err(|e| format!("cannot read `{expr}`: {e}"))?;
    let ok = |id: &str| {
        !is_copyleft(id)
            && (allow.licences.contains(id)
                || allow
                    .crate_licences
                    .contains(&(p.name.clone(), id.to_string())))
    };
    if parsed.eval(&ok) {
        Ok(())
    } else {
        Err(format!("`{expr}` is not allowed"))
    }
}

/// Folds the `+`, `-only` and `-or-later` suffixes, so `LGPL-2.1+` and `LGPL-2.1-or-later`
/// read the same.
fn normalise(id: &str) -> String {
    let id = id.trim();
    let id = id.strip_suffix('+').unwrap_or(id);
    let id = id.strip_suffix("-or-later").unwrap_or(id);
    let id = id.strip_suffix("-only").unwrap_or(id);
    id.to_string()
}

fn is_copyleft(id: &str) -> bool {
    let up = id.to_ascii_uppercase();
    ["GPL", "LGPL", "AGPL"].iter().any(|f| {
        up.strip_prefix(f)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    })
}

/// A parsed SPDX licence expression.
#[derive(Debug, PartialEq)]
enum Expr {
    Id(String),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
}

impl Expr {
    /// Parses `A`, `A OR B`, `A AND B`, `A WITH exception`, parentheses, and the old `A/B`.
    /// AND binds tighter than OR. A `WITH` exception only adds permissions, so it is dropped.
    fn parse(text: &str) -> Result<Expr, String> {
        let spaced = text
            .replace('(', " ( ")
            .replace(')', " ) ")
            .replace('/', " OR ");
        let tokens: Vec<&str> = spaced.split_whitespace().collect();
        let mut pos = 0;
        let expr = Self::or(&tokens, &mut pos)?;
        if pos != tokens.len() {
            return Err(format!("unexpected `{}`", tokens[pos]));
        }
        Ok(expr)
    }

    fn or(t: &[&str], pos: &mut usize) -> Result<Expr, String> {
        let mut left = Self::and(t, pos)?;
        while t.get(*pos).is_some_and(|s| s.eq_ignore_ascii_case("OR")) {
            *pos += 1;
            left = Expr::Or(Box::new(left), Box::new(Self::and(t, pos)?));
        }
        Ok(left)
    }

    fn and(t: &[&str], pos: &mut usize) -> Result<Expr, String> {
        let mut left = Self::atom(t, pos)?;
        while t.get(*pos).is_some_and(|s| s.eq_ignore_ascii_case("AND")) {
            *pos += 1;
            left = Expr::And(Box::new(left), Box::new(Self::atom(t, pos)?));
        }
        Ok(left)
    }

    fn atom(t: &[&str], pos: &mut usize) -> Result<Expr, String> {
        let Some(&tok) = t.get(*pos) else {
            return Err("ends early".into());
        };
        *pos += 1;
        let expr = if tok == "(" {
            let inner = Self::or(t, pos)?;
            if t.get(*pos) != Some(&")") {
                return Err("missing `)`".into());
            }
            *pos += 1;
            inner
        } else if tok == ")" || ["AND", "OR", "WITH"].contains(&tok.to_ascii_uppercase().as_str()) {
            return Err(format!("unexpected `{tok}`"));
        } else {
            Expr::Id(normalise(tok))
        };
        if t.get(*pos).is_some_and(|s| s.eq_ignore_ascii_case("WITH")) {
            if t.get(*pos + 1).is_none() {
                return Err("`WITH` needs an exception".into());
            }
            *pos += 2;
        }
        Ok(expr)
    }

    fn eval(&self, ok: &dyn Fn(&str) -> bool) -> bool {
        match self {
            Expr::Id(id) => ok(id),
            Expr::And(a, b) => a.eval(ok) && b.eval(ok),
            Expr::Or(a, b) => a.eval(ok) || b.eval(ok),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The real allow file, so tests prove the checked-in policy and not a test copy.
    fn real_allow() -> Allow {
        let text =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("deps-allow.toml"))
                .unwrap();
        Allow::parse(&text).unwrap()
    }

    /// (name, licence, links, [(dep name, dep kind)]) for [`meta`].
    type FakePkg<'a> = (&'a str, &'a str, Option<&'a str>, &'a [(&'a str, &'a str)]);

    /// A tiny `cargo metadata` document. Each package is
    /// (name, licence, links, [(dep name, kind)]); names starting `shade` are workspace crates.
    fn meta(pkgs: &[FakePkg]) -> Value {
        let id = |n: &str| format!("{n} 1.0.0");
        let packages: Vec<Value> = pkgs
            .iter()
            .map(|(n, lic, links, _)| {
                json!({"id": id(n), "name": n, "version": "1.0.0", "license": lic, "links": links})
            })
            .collect();
        let nodes: Vec<Value> = pkgs
            .iter()
            .map(|(n, _, _, deps)| {
                let deps: Vec<Value> = deps
                    .iter()
                    .map(|(d, kind)| {
                        let kind = if kind.is_empty() { Value::Null } else { json!(kind) };
                        json!({"name": d, "pkg": id(d), "dep_kinds": [{"kind": kind, "target": null}]})
                    })
                    .collect();
                json!({"id": id(n), "deps": deps})
            })
            .collect();
        let members: Vec<String> = pkgs
            .iter()
            .filter(|p| p.0.starts_with("shade"))
            .map(|p| id(p.0))
            .collect();
        json!({"packages": packages, "workspace_members": members, "resolve": {"nodes": nodes}})
    }

    fn problems(m: Value) -> Vec<String> {
        check(&Tree::from_metadata(&m).unwrap(), &real_allow()).problems
    }

    const MIT: &str = "MIT OR Apache-2.0";

    #[test]
    fn clean_tree_passes() {
        let m = meta(&[
            ("shade-core", MIT, None, &[("serde", "")]),
            ("serde", MIT, None, &[]),
        ]);
        assert_eq!(problems(m), Vec::<String>::new());
    }

    #[test]
    fn sys_crate_is_rejected() {
        let m = meta(&[
            ("shade-ui", MIT, None, &[("libfoo-sys", "")]),
            ("libfoo-sys", MIT, None, &[]),
        ]);
        let p = problems(m);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].contains("libfoo-sys") && p[0].contains("-sys"),
            "{p:?}"
        );
    }

    #[test]
    fn links_key_is_rejected() {
        let m = meta(&[
            ("shade-ui", MIT, None, &[("zlib", "")]),
            ("zlib", MIT, Some("z"), &[]),
        ]);
        let p = problems(m);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("links = \"z\""), "{p:?}");
    }

    #[test]
    fn cc_build_dependency_is_rejected() {
        let m = meta(&[
            ("shade-render", MIT, None, &[("fastblur", "")]),
            ("fastblur", MIT, None, &[("cc", "build")]),
            ("cc", MIT, None, &[]),
        ]);
        let p = problems(m);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].contains("fastblur") && p[0].contains("build-depends on cc"),
            "{p:?}"
        );
    }

    #[test]
    fn cc_as_a_normal_dependency_is_fine() {
        let m = meta(&[
            ("shade-core", MIT, None, &[("cc", "")]),
            ("cc", MIT, None, &[]),
        ]);
        assert_eq!(problems(m), Vec::<String>::new());
    }

    #[test]
    fn lgpl_licence_is_rejected() {
        for lic in [
            "LGPL-2.1",
            "LGPL-2.1-or-later",
            "LGPL-3.0+",
            "MIT AND LGPL-3.0-only",
        ] {
            let m = meta(&[
                ("shade-core", MIT, None, &[("libthing", "")]),
                ("libthing", lic, None, &[]),
            ]);
            let p = problems(m);
            assert_eq!(p.len(), 1, "{lic}: {p:?}");
            assert!(p[0].starts_with("licence: libthing"), "{p:?}");
        }
    }

    #[test]
    fn unknown_or_missing_licence_is_rejected() {
        let m = json!({
            "packages": [
                {"id": "shade-core 1.0.0", "name": "shade-core", "version": "1.0.0", "license": MIT},
                {"id": "a 1.0.0", "name": "a", "version": "1.0.0", "license": "WTFPL"},
                {"id": "b 1.0.0", "name": "b", "version": "1.0.0", "license": null},
            ],
            "workspace_members": ["shade-core 1.0.0"],
            "resolve": {"nodes": []},
        });
        assert_eq!(problems(m).len(), 2);
    }

    #[test]
    fn workspace_crates_licence_is_not_checked() {
        let m = meta(&[("shade-core", "LicenseRef-ours", None, &[])]);
        assert_eq!(problems(m), Vec::<String>::new());
    }

    #[test]
    fn empty_allow_list_still_rejects_native_and_licences() {
        let m = meta(&[
            ("shade-core", MIT, None, &[("x-sys", "")]),
            ("x-sys", MIT, None, &[]),
        ]);
        let found = check(&Tree::from_metadata(&m).unwrap(), &Allow::default()).problems;
        assert_eq!(found.len(), 2, "{found:?}");
    }

    #[test]
    fn or_choice_lets_a_dual_licence_through() {
        let m = meta(&[
            ("shade-core", MIT, None, &[("r-efi", "")]),
            ("r-efi", "MIT OR Apache-2.0 OR LGPL-2.1-or-later", None, &[]),
        ]);
        assert_eq!(problems(m), Vec::<String>::new());
    }

    #[test]
    fn mpl_needs_a_crate_entry() {
        let mut allow = real_allow();
        let m = meta(&[
            ("shade-core", MIT, None, &[("mozthing", "")]),
            ("mozthing", "MPL-2.0", None, &[]),
        ]);
        let tree = Tree::from_metadata(&m).unwrap();
        assert_eq!(check(&tree, &allow).problems.len(), 1);
        allow
            .crate_licences
            .insert(("mozthing".into(), "MPL-2.0".into()));
        assert!(check(&tree, &allow).problems.is_empty());
    }

    /// `workspace` pulls `krate` in through a third-party crate, the way eframe does.
    fn through_dep(workspace: &'static str, krate: &'static str) -> Value {
        meta(&[
            (workspace, MIT, None, &[("toolkit", "")]),
            ("toolkit", MIT, None, &[(krate, "")]),
            (krate, MIT, None, &[]),
        ])
    }

    /// Turns `features` on for `name` in a [`meta`] document.
    fn with_features(mut m: Value, name: &str, features: &[&str]) -> Value {
        let id = format!("{name} 1.0.0");
        for node in m["resolve"]["nodes"].as_array_mut().unwrap() {
            if node["id"] == json!(id) {
                node["features"] = json!(features);
            }
        }
        m
    }

    #[test]
    fn windows_sys_is_allowed_only_under_platform_and_ui_crates() {
        for ok in ["shade-platform-windows", "shade-ui", "shade-ui-kit"] {
            assert_eq!(
                problems(through_dep(ok, "windows-sys")),
                Vec::<String>::new(),
                "{ok}"
            );
        }
        let p = problems(through_dep("shade-engine", "windows-sys"));
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("pulled in by shade-engine"), "{p:?}");
    }

    #[test]
    fn objc2_crates_without_links_are_still_scoped() {
        let p = problems(through_dep("shade-engine", "objc2-foundation"));
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].contains("objc2-foundation") && p[0].contains("shade-engine"),
            "{p:?}"
        );
        for ok in ["shade-platform-macos", "shade-ui", "shade-ui-kit"] {
            let m = through_dep(ok, "objc2-foundation");
            assert_eq!(problems(m), Vec::<String>::new(), "{ok}");
        }
    }

    /// The crates eframe, winit and wgpu bring in pass under ui and ui-kit and fail under
    /// a core crate.
    #[test]
    fn ui_stack_native_crates_are_scoped_to_ui() {
        let crates = [
            ("objc-sys", None),
            ("core-foundation-sys", None),
            ("wayland-sys", Some("dlopen")),
            ("wayland-backend", None),
            ("x11-dl", None),
            ("khronos-egl", None),
            ("renderdoc-sys", None),
            ("android-activity", None),
            ("ndk-sys", None),
            ("jni-sys", None),
            ("web-sys", None),
        ];
        for (krate, feature) in crates {
            let features: Vec<&str> = feature.into_iter().collect();
            for ok in ["shade-ui", "shade-ui-kit"] {
                let m = with_features(through_dep(ok, krate), krate, &features);
                assert_eq!(problems(m), Vec::<String>::new(), "{krate} under {ok}");
            }
            let m = with_features(through_dep("shade-engine", krate), krate, &features);
            let p = problems(m);
            assert_eq!(p.len(), 1, "{krate}: {p:?}");
            assert!(p[0].contains("pulled in by shade-engine"), "{krate}: {p:?}");
        }
    }

    #[test]
    fn unlisted_native_crate_under_ui_still_fails() {
        for (krate, links) in [("xkbcommon-sys", None), ("freetype", Some("freetype"))] {
            let m = meta(&[
                ("shade-ui", MIT, None, &[("eframe", "")]),
                ("eframe", MIT, None, &[(krate, "")]),
                (krate, MIT, links, &[]),
            ]);
            let p = problems(m);
            assert_eq!(p.len(), 1, "{krate}: {p:?}");
            assert!(
                p[0].contains(krate) && p[0].contains("not on the [[native]] allow-list"),
                "{p:?}"
            );
        }
    }

    #[test]
    fn native_feature_pins_hold() {
        let sys = through_dep("shade-ui", "wayland-sys");
        let p = problems(sys.clone());
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("needs feature `dlopen`"), "{p:?}");
        let ok = with_features(sys, "wayland-sys", &["client", "dlopen"]);
        assert_eq!(problems(ok), Vec::<String>::new());

        let backend = through_dep("shade-ui", "wayland-backend");
        let m = with_features(
            backend.clone(),
            "wayland-backend",
            &["client_system", "log"],
        );
        let p = problems(m);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("feature `log` on"), "{p:?}");
        let ok = with_features(backend, "wayland-backend", &["client_system"]);
        assert_eq!(problems(ok), Vec::<String>::new());
    }

    #[test]
    fn allow_file_rejects_unknown_native_keys() {
        let text = "[[native]]\ncrate = \"x\"\nreason = \"y\"\nwithout = [\"a\"]\n";
        assert!(Allow::parse(text).is_err());
        let text = "[[native]]\ncrate = \"x\"\nreason = \"y\"\nwith-features = [\"a\"]\n";
        assert_eq!(Allow::parse(text).unwrap().native[0].with_features, ["a"]);
    }

    #[test]
    fn allow_file_rejects_copyleft_and_missing_reasons() {
        assert!(Allow::parse("[[licence]]\nid = \"LGPL-2.1\"\nreason = \"x\"\n").is_err());
        assert!(Allow::parse("[[licence]]\nid = \"GPL-3.0-or-later\"\nreason = \"x\"\n").is_err());
        assert!(Allow::parse("[[licence]]\nid = \"MIT\"\n").is_err());
        assert!(Allow::parse("[[native]]\ncrate = \"x\"\nreason = \" \"\n").is_err());
        assert!(Allow::parse("[[other]]\ncrate = \"x\"\nreason = \"y\"\n").is_err());
        assert!(Allow::parse("[[licence]]\nid = \"MIT\"\nreason = \"y\"\n").is_ok());
        assert!(Allow::parse("[[licence]]\nid = \"MPL-2.0\"\nreason = \"y\"\n").is_err());
        let mpl = "[[crate-licence]]\ncrate = \"m\"\nid = \"MPL-2.0\"\nreason = \"y\"\n";
        assert!(Allow::parse(mpl).is_ok());
    }

    #[test]
    fn spdx_expressions_parse() {
        let ok = |id: &str| id == "MIT" || id == "Apache-2.0";
        let eval = |s: &str| Expr::parse(s).unwrap().eval(&ok);
        assert!(eval("MIT"));
        assert!(eval("MIT/Apache-2.0"));
        assert!(eval("(MIT OR Apache-2.0) AND MIT"));
        assert!(eval("Apache-2.0 WITH LLVM-exception"));
        assert!(!eval("MIT AND ISC"));
        assert!(eval("ISC OR MIT"));
        assert!(!eval("(ISC OR Zlib) AND MIT"));
        for bad in ["", "MIT OR", "(MIT", "MIT)", "MIT WITH", "AND MIT"] {
            assert!(Expr::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn copyleft_detection() {
        for id in ["GPL-2.0", "LGPL-2.1", "AGPL-3.0", "gpl-3.0"] {
            assert!(is_copyleft(&normalise(id)), "{id}");
        }
        for id in ["MIT", "MPL-2.0", "GPLv-like-but-not"] {
            assert!(!is_copyleft(id), "{id}");
        }
    }

    /// Writes a crate at `dir` with the given extra manifest lines.
    fn write_crate(dir: &Path, name: &str, extra: &str) {
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{extra}"
            ),
        )
        .unwrap();
        std::fs::write(dir.join("src/lib.rs"), "").unwrap();
    }

    #[test]
    #[ignore = "heavy: runs cargo metadata on a scratch workspace"]
    fn real_metadata_rejects_sys_cc_and_lgpl() {
        let dir = std::env::temp_dir().join(format!("shade-m0.4-deps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vendor = dir.join("vendor");
        write_crate(&vendor.join("cc"), "cc", "license = \"MIT\"\n");
        write_crate(&vendor.join("foo-sys"), "foo-sys", "license = \"MIT\"\n");
        write_crate(
            &vendor.join("blur"),
            "blur",
            "license = \"MIT\"\n[build-dependencies]\ncc = { path = \"../cc\" }\n",
        );
        write_crate(
            &vendor.join("lgpl"),
            "lgpl",
            "license = \"LGPL-2.1-or-later\"\n",
        );
        write_crate(
            &dir,
            "shade-fixture",
            "license = \"MIT\"\n[dependencies]\nfoo-sys = { path = \"vendor/foo-sys\" }\n\
             blur = { path = \"vendor/blur\" }\nlgpl = { path = \"vendor/lgpl\" }\n\
             [workspace]\nexclude = [\"vendor\"]\n",
        );
        std::fs::create_dir_all(dir.join("xtask")).unwrap();
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("deps-allow.toml"),
            dir.join(ALLOW_FILE),
        )
        .unwrap();
        let ctx = Ctx {
            quiet: true,
            ..Ctx::new(dir.clone())
        };
        let meta = cargo_metadata(&ctx, &dir).unwrap();
        let tree = Tree::from_metadata(&meta).unwrap();
        let mut found = check(&tree, &real_allow()).problems;
        found.sort();
        let failed = run(&ctx);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(failed, Err("3 problem(s) in the dependency tree".into()));
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].starts_with("licence: lgpl 0.1.0"), "{found:?}");
        assert!(
            found[1].contains("blur 0.1.0 (build-depends on cc)"),
            "{found:?}"
        );
        assert!(
            found[2].contains("foo-sys 0.1.0 (name ends in -sys)"),
            "{found:?}"
        );
    }

    #[test]
    fn workspace_passes() {
        let ctx = Ctx {
            quiet: true,
            ..Ctx::new(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
        };
        assert_eq!(run(&ctx), Ok(()));
    }
}
