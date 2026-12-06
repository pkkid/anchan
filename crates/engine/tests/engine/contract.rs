//! Contract tests over the whole built-in registry (docs/architecture.md §10).
//!
//! Every test here loops over the live registry, so a new command is covered the moment it is
//! registered: there is no per-command list to extend. Params come from each command's own
//! schemars schema.
//!
//! Files: every session runs on a config in a [`TempDir`], and any param named `path` is
//! rewritten to a file inside that temp dir's `work/` folder (see [`Sandbox::confine`]), so
//! fuzzing never reads or writes outside it. A command that takes a file must name the param
//! `path`; [`file_params_are_named_path`] fails on any other file-like name.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anchan_core::ErrorCode;
use anchan_core::testing::proptest_cases;
use anchan_engine::{CommandSpec, Config, Effect, Session};
use anchan_fs::AppDirs;
use anchan_fs::testing::TempDir;
use anchan_platform::RgbaImage;
use proptest::prelude::*;
use proptest::strategy::{BoxedStrategy, Union};
use proptest::test_runner::{TestCaseError, TestRunner};
use serde_json::{Map, Value, json};

/// The ids of every registered command.
fn ids() -> Vec<&'static str> {
    specs().iter().map(|s| s.id).collect()
}

fn specs() -> Vec<&'static CommandSpec> {
    Session::new().unwrap().registry().iter().collect()
}

fn schema(spec: &CommandSpec) -> Value {
    serde_json::to_value((spec.params.schema)()).unwrap()
}

// ---------------------------------------------------------------------------------------------
// The sandbox: a session whose config and files live in one temp dir.

/// A session over a config file in a fresh temp dir, with a `work/` folder for `path` params
/// that holds a small PNG, a GIMP palette and a text file to read.
struct Sandbox {
    dir: TempDir,
    session: Session,
}

/// File names generated `path` params pick from. The first five (two twice, to pick them more
/// often) exist in `work/`.
const FILES: &[&str] = &[
    "img.png",
    "pal.gpl",
    "img.png",
    "pal.gpl",
    "notes.txt",
    "missing.png",
    "out.gpl",
    "out.ase",
    "out.json",
    "out.css",
    "none/x.gpl",
    "",
];

impl Sandbox {
    fn new() -> Sandbox {
        let dir = TempDir::new("m1.15-contract").unwrap();
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let mut px = Vec::new();
        for i in 0..16u8 {
            px.extend_from_slice(&[i * 16, 255 - i * 16, 128, 255]);
        }
        let png = RgbaImage::new(4, 4, px).unwrap().to_png().unwrap();
        std::fs::write(work.join("img.png"), png).unwrap();
        std::fs::write(
            work.join("pal.gpl"),
            "GIMP Palette\nName: Fixture\n#\n 53 132 228\tBlue\n255 0 0\tRed\n",
        )
        .unwrap();
        std::fs::write(work.join("notes.txt"), "not a palette\n").unwrap();
        let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
        let session = Session::new()
            .unwrap()
            .with_config(Config::open_in(&dirs).unwrap());
        Sandbox { dir, session }
    }

    fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// Rewrites every string under a `path` key (at any depth) to a file in `work/`, named by
    /// [`sanitize`], so the result is always inside the temp dir.
    fn confine(&self, value: &mut Value) {
        match value {
            Value::Object(map) => {
                for (key, v) in map.iter_mut() {
                    match v {
                        Value::String(s) if key == "path" => {
                            *s = self.work().join(sanitize(s)).to_string_lossy().into_owned();
                        }
                        v => self.confine(v),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|v| self.confine(v)),
            _ => {}
        }
    }

    /// Runs one command with confined params and checks the envelope keeps the contract:
    /// well formed, and never `internal` (which is also what a panic becomes).
    fn run(&mut self, id: &str, mut params: Value) -> Result<Value, TestCaseError> {
        self.confine(&mut params);
        let env = serde_json::to_value(self.session.execute_envelope(id, params.clone())).unwrap();
        prop_assert!(env["ok"].is_boolean(), "{id} with {params}: {env}");
        prop_assert_ne!(
            &env["error"]["code"],
            "internal",
            "{} with {}: {}",
            id,
            params,
            env
        );
        Ok(env)
    }

    /// Everything a command could change: the session (its Debug view covers the undo depths,
    /// the Pick state, the config held in memory and the quit flag) and every file under the
    /// temp dir, with its bytes.
    fn snapshot(&self) -> (String, BTreeMap<PathBuf, Vec<u8>>) {
        let mut files = BTreeMap::new();
        walk(self.dir.path(), &mut files);
        (format!("{:?}", self.session), files)
    }
}

/// One path component, made safe to join on every platform: a [`FILES`] name is kept (with
/// its folder part, as in `none/x.gpl`), and anything else becomes `f_` plus its ASCII letters,
/// digits, `.`, `-` and `_`, at most 64 of them. The prefix rules out `..`, drive letters and
/// Windows device names (`CON`, `NUL`), and the empty string stays empty (the `work/` folder
/// itself).
fn sanitize(s: &str) -> String {
    if FILES.contains(&s) {
        return s.to_owned();
    }
    let kept: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(64)
        .collect();
    if s.is_empty() {
        String::new()
    } else {
        format!("f_{}", kept.trim_end_matches('.'))
    }
}

fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.insert(path.clone(), std::fs::read(&path).unwrap_or_default());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Params from a schema.

/// Short names shared by every generated string, so separate commands in one sequence refer to
/// the same palettes and colors often enough to reach their success paths.
const NAMES: &[&str] = &["a", "A", "Fixture", "Recent colors", ""];

/// Text that is a color, almost a color, or not one.
const COLORS: &[&str] = &[
    "#3584e4",
    "#3584E480",
    "rgb(53 132 228)",
    "hsl(213, 76%, 55%)",
    "oklch(61.3% 0.159 254.6)",
    "#ff0000",
    "#000",
    "red",
    "#12",
    "rgb(300, -1, 1e9)",
    "not a color",
];

/// Strings for one schema `string`: the shared pools, every setting key and every enum
/// constant from the registry's schemas, and arbitrary text. A `path` property draws from
/// [`FILES`] as well; [`Sandbox::confine`] turns it into a path in the temp dir.
fn strings(pool: &[String]) -> BoxedStrategy<Value> {
    let pool: Vec<Value> = pool.iter().cloned().map(Value::String).collect();
    prop_oneof![
        8 => proptest::sample::select(pool),
        1 => ".{0,24}".prop_map(Value::String),
        1 => proptest::collection::vec(any::<char>(), 0..8)
            .prop_map(|cs| Value::String(cs.into_iter().collect())),
    ]
    .boxed()
}

/// Everything a generator needs: the schema's `$defs` and the shared string pool.
struct Gen<'a> {
    defs: &'a Value,
    pool: &'a [String],
}

/// Channel names `pick.adjust` and later editors take.
const CHANNELS: &[&str] = &["r", "g", "b", "h", "s", "l", "v", "c", "m", "y", "k"];

impl Gen<'_> {
    /// A narrower pool for a property whose name says what it holds, so more generated calls
    /// get past validation to the command itself. Unknown names use the whole pool.
    fn hint(&self, key: &str) -> Option<Vec<String>> {
        let list: &[&str] = match key {
            "path" => FILES,
            "color" | "value" | "text" => COLORS,
            "name" | "palette" | "to" | "to_palette" | "query" | "filter" => NAMES,
            "channel" => CHANNELS,
            "key" => {
                return Some(
                    self.pool
                        .iter()
                        .filter(|s| s.contains('.'))
                        .cloned()
                        .collect(),
                );
            }
            _ => return None,
        };
        Some(list.iter().map(|s| (*s).to_owned()).collect())
    }

    /// Values of the shape `schema` describes. A schema with no type (`true`, or a field of type
    /// `serde_json::Value`) gets any JSON.
    fn of(&self, schema: &Value, key: Option<&str>, depth: u32) -> BoxedStrategy<Value> {
        // A recursive params type would otherwise expand forever while building the strategy.
        assert!(
            depth < 16,
            "params schema nests deeper than 16 levels (recursive type?)"
        );
        let Some(obj) = schema.as_object() else {
            return any_json(self.pool, depth);
        };
        if let Some(r) = obj.get("$ref").and_then(Value::as_str) {
            let name = r.trim_start_matches("#/$defs/");
            return self.of(&self.defs[name], key, depth + 1);
        }
        if let Some(c) = obj.get("const") {
            return Just(c.clone()).boxed();
        }
        if let Some(values) = obj.get("enum").and_then(Value::as_array) {
            let mut values = values.clone();
            if types(obj).contains(&"null") {
                values.push(Value::Null);
            }
            return proptest::sample::select(values).boxed();
        }
        for any in ["oneOf", "anyOf"] {
            if let Some(alts) = obj.get(any).and_then(Value::as_array) {
                let alts: Vec<_> = alts.iter().map(|a| self.of(a, key, depth)).collect();
                return Union::new(alts).boxed();
            }
        }
        let types = types(obj);
        if types.is_empty() {
            return any_json(self.pool, depth);
        }
        let alts: Vec<_> = types
            .iter()
            .map(|t| self.of_type(t, obj, key, depth))
            .collect();
        Union::new(alts).boxed()
    }

    fn of_type(
        &self,
        ty: &str,
        obj: &Map<String, Value>,
        key: Option<&str>,
        depth: u32,
    ) -> BoxedStrategy<Value> {
        match ty {
            "null" => Just(Value::Null).boxed(),
            "boolean" => any::<bool>().prop_map(Value::Bool).boxed(),
            "integer" => integers(obj),
            "number" => prop_oneof![
                3 => (-2.0..400.0f64).prop_map(|f| json!(f)),
                1 => proptest::sample::select(vec![0.0, 1.0, -0.0, 1e-300, -1e300, f64::MAX, f64::MIN])
                    .prop_map(|f| json!(f)),
                1 => any::<f64>().prop_filter("finite", |f| f.is_finite()).prop_map(|f| json!(f)),
            ]
            .boxed(),
            "string" => match key.and_then(|k| self.hint(k)) {
                Some(hint) => prop_oneof![3 => strings(&hint), 1 => strings(self.pool)].boxed(),
                None => strings(self.pool),
            },
            "array" => {
                let items = obj.get("items").cloned().unwrap_or(Value::Bool(true));
                proptest::collection::vec(self.of(&items, None, depth + 1), 0..4)
                    .prop_map(Value::Array)
                    .boxed()
            }
            "object" => self.object(obj, depth),
            other => panic!("schema type `{other}` has no generator; add one here"),
        }
    }

    /// An object with every required property and some of the optional ones.
    fn object(&self, obj: &Map<String, Value>, depth: u32) -> BoxedStrategy<Value> {
        let required: BTreeSet<&str> = obj
            .get("required")
            .and_then(Value::as_array)
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let Some(props) = obj.get("properties").and_then(Value::as_object) else {
            return Just(json!({})).boxed();
        };
        let fields: Vec<BoxedStrategy<Option<(String, Value)>>> = props
            .iter()
            .map(|(name, s)| {
                let name = name.clone();
                let value = self.of(s, Some(&name), depth + 1);
                if required.contains(name.as_str()) {
                    value.prop_map(move |v| Some((name.clone(), v))).boxed()
                } else {
                    proptest::option::of(value.prop_map(move |v| (name.clone(), v))).boxed()
                }
            })
            .collect();
        fields
            .prop_map(|fs| Value::Object(fs.into_iter().flatten().collect()))
            .boxed()
    }
}

fn types(obj: &Map<String, Value>) -> Vec<&str> {
    match obj.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Integers inside the schema's format: mostly small (indexes, steps, pixels), sometimes at
/// the edges of the type.
fn integers(obj: &Map<String, Value>) -> BoxedStrategy<Value> {
    let format = obj.get("format").and_then(Value::as_str).unwrap_or("");
    let unsigned =
        obj.get("minimum").and_then(Value::as_f64) == Some(0.0) || format.starts_with('u');
    let max: u64 = match format {
        "uint8" => u8::MAX.into(),
        "uint16" => u16::MAX.into(),
        "uint32" => u32::MAX.into(),
        "int32" => i32::MAX as u64,
        "int64" => i64::MAX as u64,
        _ => u64::MAX,
    };
    let edges = vec![
        json!(0),
        json!(1),
        json!(max),
        json!(max / 2),
        json!(max - 1),
    ];
    let mut alts = vec![
        (4, (0u64..12).prop_map(|n| json!(n)).boxed()),
        (1, (0u64..=max).prop_map(|n| json!(n)).boxed()),
        (1, proptest::sample::select(edges).boxed()),
    ];
    if !unsigned {
        alts.push((1, (-12i64..0).prop_map(|n| json!(n)).boxed()));
    }
    Union::new_weighted(alts).boxed()
}

/// Any JSON value, nesting at most a few levels below `depth`'s start.
fn any_json(pool: &[String], depth: u32) -> BoxedStrategy<Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-3i64..300).prop_map(|n| json!(n)),
        (-1.0..2.0f64).prop_map(|f| json!(f)),
        strings(pool),
    ];
    if depth > 3 {
        return leaf.boxed();
    }
    let pool = pool.to_vec();
    leaf.prop_recursive(2, 8, 3, move |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..3).prop_map(Value::Array),
            proptest::collection::btree_map(
                strings(&pool).prop_map(|v| v.to_string()),
                inner,
                0..3
            )
            .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
    .boxed()
}

/// The string pool: [`NAMES`], [`COLORS`], every enum constant in any schema, and every
/// setting key the live `settings.get` lists.
fn pool() -> Vec<String> {
    let mut pool: BTreeSet<String> = NAMES
        .iter()
        .chain(COLORS)
        .map(|s| (*s).to_owned())
        .collect();
    for spec in specs() {
        collect_consts(&schema(spec), &mut pool);
    }
    let mut s = Session::new().unwrap();
    if let Ok(Value::Object(all)) = s.execute("settings.get", json!({})) {
        collect_keys(&Value::Object(all), &mut pool);
    }
    pool.into_iter().collect()
}

fn collect_consts(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(c)) = m.get("const") {
                out.insert(c.clone());
            }
            if let Some(Value::Array(e)) = m.get("enum") {
                out.extend(e.iter().filter_map(Value::as_str).map(str::to_owned));
            }
            m.values().for_each(|v| collect_consts(v, out));
        }
        Value::Array(a) => a.iter().for_each(|v| collect_consts(v, out)),
        _ => {}
    }
}

/// Any string under a `key` field of the `settings.get` listing.
fn collect_keys(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                match v {
                    Value::String(s) if k == "key" => {
                        out.insert(s.clone());
                    }
                    _ => collect_keys(v, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| collect_keys(v, out)),
        _ => {}
    }
}

/// Valid-shaped params for one command, generated from its schema.
fn params_for(spec: &CommandSpec, pool: &[String]) -> BoxedStrategy<Value> {
    let schema = schema(spec);
    let defs = schema.get("$defs").cloned().unwrap_or(Value::Null);
    Gen { defs: &defs, pool }.of(&schema, None, 0)
}

/// A command from the registry and valid-shaped params for it.
fn any_call(
    pool: &[String],
    pick: impl Fn(&CommandSpec) -> bool,
) -> BoxedStrategy<(&'static str, Value)> {
    let alts: Vec<_> = specs()
        .into_iter()
        .filter(|s| pick(s))
        .map(|s| params_for(s, pool).prop_map(move |p| (s.id, p)).boxed())
        .collect();
    Union::new(alts).boxed()
}

fn runner() -> TestRunner {
    TestRunner::new(ProptestConfig::with_cases(proptest_cases()))
}

/// A runner for one command's own params, for tests that loop over the whole registry: an
/// eighth of the shared count, since [`command_sequences_from_the_whole_registry_keep_the_contract`]
/// already fuzzes every command at the full count. A command with no params has one input
/// (`{}`), so it runs one case.
fn per_command_runner(spec: &CommandSpec) -> TestRunner {
    let config = ProptestConfig::with_cases(proptest_cases() / 8);
    let cases = if properties(spec).is_empty() {
        1
    } else {
        config.cases.max(1)
    };
    TestRunner::new(ProptestConfig { cases, ..config })
}

/// The names of a command's params.
fn properties(spec: &CommandSpec) -> Vec<String> {
    schema(spec)["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// The registry's shape.

#[test]
fn every_command_has_a_unique_id_and_a_label() {
    let specs = specs();
    let mut seen = BTreeSet::new();
    for spec in &specs {
        assert!(anchan_engine::registry::is_valid_id(spec.id), "{}", spec.id);
        assert!(seen.insert(spec.id), "`{}` registered twice", spec.id);
        assert!(
            !spec.label.trim().is_empty() && spec.label.trim() == spec.label,
            "{}: label `{}`",
            spec.id,
            spec.label
        );
    }
    // Every area registered today is iterated; a new one joins without a test change.
    let areas: BTreeSet<&str> = seen.iter().filter_map(|id| id.split('.').next()).collect();
    for area in ["app", "settings", "pick", "palette"] {
        assert!(areas.contains(area), "no `{area}` commands registered");
    }
}

#[test]
fn every_params_schema_is_a_closed_object() {
    for spec in specs() {
        let schema = schema(spec);
        assert_eq!(schema["type"], "object", "{}", spec.id);
        assert_eq!(
            schema["additionalProperties"], false,
            "{}: deny_unknown_fields",
            spec.id
        );
        if spec.effect == Effect::Destructive {
            assert!(
                schema["properties"].get("confirm").is_some(),
                "{}: confirm",
                spec.id
            );
        }
    }
}

/// [`Sandbox::confine`] keeps file params inside the temp dir only if they are called `path`.
#[test]
fn file_params_are_named_path() {
    fn check(id: &str, v: &Value) {
        if let Some(props) = v.get("properties").and_then(Value::as_object) {
            for (name, prop) in props {
                // A flag such as `as_file` names no file of its own.
                if prop.get("type") == Some(&Value::from("boolean")) {
                    continue;
                }
                let n = name.to_ascii_lowercase();
                assert!(
                    n == "path" || !(n.contains("path") || n.contains("file") || n.contains("dir")),
                    "{id}: file param `{name}` must be called `path` so contract tests confine it"
                );
            }
        }
        match v {
            Value::Object(m) => m.values().for_each(|v| check(id, v)),
            Value::Array(a) => a.iter().for_each(|v| check(id, v)),
            _ => {}
        }
    }
    for spec in specs() {
        check(spec.id, &schema(spec));
    }
}

#[test]
fn paths_are_confined_to_the_sandbox() {
    let sb = Sandbox::new();
    for hostile in [
        "/etc/passwd",
        "../../x",
        "..",
        "C:\\x",
        "a/../../b",
        "\0",
        "~/x",
        "CON",
        "x. ",
        "\\\\server\\share",
    ] {
        let mut v = json!({"path": hostile, "nested": [{"path": hostile}]});
        sb.confine(&mut v);
        for p in [&v["path"], &v["nested"][0]["path"]] {
            let p = PathBuf::from(p.as_str().unwrap());
            assert_eq!(p.parent(), Some(sb.work().as_path()), "{hostile}");
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            assert!(
                name.starts_with("f_") && !name.ends_with('.'),
                "{hostile} -> {name}"
            );
            assert!(
                !p.components().any(|c| c == std::path::Component::ParentDir),
                "{hostile} -> {}",
                p.display()
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Hostile params.

#[test]
fn every_command_rejects_unknown_fields() {
    for id in ids() {
        let err = Session::new()
            .unwrap()
            .execute(id, json!({"__hostile__": 1}))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{id}: {err}");
    }
}

fn deep(levels: usize) -> Value {
    let mut v = json!(0);
    for _ in 0..levels {
        v = json!({ "a": [v] });
    }
    v
}

/// Whole params that are not an object: always `bad_params`.
fn non_objects() -> Vec<Value> {
    vec![
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(1e308),
        json!(u64::MAX),
        json!(""),
        json!("x".repeat(100_000)),
        json!([]),
        json!([{}]),
        json!([1, 2, 3]),
    ]
}

/// Values put into each property of otherwise valid params: wrong types, out of range, huge,
/// deeply nested and odd text. Some may be accepted (a `null` for an optional field), which is
/// fine; none may panic or answer `internal`.
fn hostile_values() -> Vec<Value> {
    vec![
        Value::Null,
        json!(true),
        json!(-1),
        json!(-1.5),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(1e308),
        json!(-1e308),
        json!(f64::MIN_POSITIVE),
        json!(""),
        json!("\u{0}\u{FFFF}\u{10FFFF}"),
        json!("..\\..\\..\\x"),
        json!("x".repeat(100_000)),
        json!("#".repeat(10_000)),
        json!([]),
        json!(["x"]),
        json!((0..10_000).collect::<Vec<_>>()),
        json!({}),
        json!({"color": "#fff", "name": null}),
        deep(256),
    ]
}

/// Whole params: empty, huge and deeply nested objects. Unknown or missing fields make these
/// `bad_params` for most commands; never `internal`.
fn hostile_objects() -> Vec<Value> {
    let huge: Map<String, Value> = (0..10_000).map(|i| (format!("k{i}"), json!(i))).collect();
    vec![
        Value::Null,
        json!({}),
        json!({ "confirm": true }),
        json!({ "confirm": "yes" }),
        Value::Object(huge),
        deep(256),
    ]
}

#[test]
fn every_command_handles_hostile_params_gracefully() {
    let pool = pool();
    let mut sampler = TestRunner::deterministic();
    // Built once: the huge and deeply nested values are slow to make in a debug build.
    let (non_objects, objects, values) = (non_objects(), hostile_objects(), hostile_values());
    for spec in specs() {
        let id = spec.id;
        let mut sb = Sandbox::new();

        for params in &non_objects {
            let env = sb.run(id, params.clone()).unwrap();
            assert_eq!(
                env["error"]["code"], "bad_params",
                "{id} with {params}: {env}"
            );
        }
        for params in &objects {
            sb.run(id, params.clone()).unwrap();
        }

        // One valid-shaped base, then each property replaced by each hostile value.
        let base = params_for(spec, &pool)
            .new_tree(&mut sampler)
            .unwrap()
            .current();
        for prop in properties(spec) {
            for value in &values {
                let mut params = base.clone();
                params[prop.as_str()] = value.clone();
                sb.run(id, params).unwrap();
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Schema-driven fuzzing.

/// Every command, with params generated from its schema, on a fresh sandbox: it may succeed or
/// fail with any error but `internal`, and never panics. Each command runs
/// [`per_command_runner`]'s cases.
#[test]
fn every_command_survives_params_from_its_schema() {
    let pool = pool();
    for spec in specs() {
        per_command_runner(spec)
            .run(&params_for(spec, &pool), |params| {
                let mut sb = Sandbox::new();
                sb.run(spec.id, params)?;
                Ok(())
            })
            .unwrap_or_else(|e| panic!("{}: {e}", spec.id));
    }
}

/// Sequences of commands from the whole registry on one sandbox, so later commands meet the
/// palettes, picks, settings, files and undo steps earlier ones made.
#[test]
fn command_sequences_from_the_whole_registry_keep_the_contract() {
    let pool = pool();
    let calls = proptest::collection::vec(any_call(&pool, |_| true), 1..24);
    runner()
        .run(&calls, |calls| {
            let mut sb = Sandbox::new();
            for (id, params) in calls {
                sb.run(id, params)?;
            }
            Ok(())
        })
        .unwrap();
}

// ---------------------------------------------------------------------------------------------
// Destructive commands.

/// Every `Destructive` command, with valid-shaped params and `confirm` left out, then with
/// `confirm: false`, after a random run of other commands: each form answers `needs_confirm`
/// (or an earlier step's error) and changes neither the session nor any file, and each form
/// reaches `needs_confirm` at least once.
#[test]
fn every_destructive_command_needs_confirm_and_changes_nothing() {
    let pool = pool();
    let destructive: Vec<_> = specs()
        .into_iter()
        .filter(|s| s.effect == Effect::Destructive)
        .collect();
    assert!(!destructive.is_empty(), "no Destructive command to check");
    let warm_up =
        proptest::collection::vec(any_call(&pool, |s| s.effect != Effect::Destructive), 0..8);
    for spec in destructive {
        // How often each form (left out, false) answered `needs_confirm`.
        let asked = [std::cell::Cell::new(0u32), std::cell::Cell::new(0u32)];
        let cases = (warm_up.clone(), params_for(spec, &pool));
        runner()
            .run(&cases, |(calls, params)| {
                let mut sb = Sandbox::new();
                for (id, p) in calls {
                    sb.run(id, p)?;
                }
                for (form, confirm) in [None, Some(json!(false))].into_iter().enumerate() {
                    let mut params = params.clone();
                    if let Some(obj) = params.as_object_mut() {
                        obj.remove("confirm");
                        if let Some(c) = confirm {
                            obj.insert("confirm".into(), c);
                        }
                    }
                    let before = sb.snapshot();
                    let env = sb.run(spec.id, params.clone())?;
                    let code = env["error"]["code"].as_str().unwrap_or("ok (no error)");
                    // Steps 1 to 4 of the execute contract come before the confirm check.
                    prop_assert!(
                        ["needs_confirm", "disabled", "unsupported"].contains(&code),
                        "{} with {}: {}",
                        spec.id,
                        params,
                        env
                    );
                    if code == "needs_confirm" {
                        asked[form].set(asked[form].get() + 1);
                    }
                    let after = sb.snapshot();
                    prop_assert_eq!(&before.0, &after.0, "{}: session changed", spec.id);
                    prop_assert!(before.1 == after.1, "{}: files changed", spec.id);
                }
                Ok(())
            })
            .unwrap_or_else(|e| panic!("{}: {e}", spec.id));
        for (form, n) in ["left out", "false"].iter().zip(&asked) {
            assert!(
                n.get() > 0,
                "{}: never answered needs_confirm with confirm {form}",
                spec.id
            );
        }
    }
}
