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

use serde_json::Value;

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
    let packages = packages(&ctx.metadata(true)?)?;
    if !is_shade_workspace(&packages) {
        ctx.say("layers: no crate from the layer table here, not a Shade workspace, skipping");
        return Ok(());
    }
    let problems = check(&packages);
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

/// True when at least one package is in [`LAYERS`]. Scratch workspaces (such as the gate's
/// own test fixtures in `ci.rs`) hold none and are not checked; Shade itself holds them all.
pub fn is_shade_workspace(packages: &[Package]) -> bool {
    packages
        .iter()
        .any(|p| LAYERS.iter().any(|(name, _)| *name == p.name))
}

/// Checks `packages` against [`LAYERS`]. Returns one line per problem, sorted, empty if clean.
pub fn check(packages: &[Package]) -> Vec<String> {
    let layer_of: BTreeMap<&str, Layer> = LAYERS.iter().copied().collect();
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
pub fn packages(meta: &Value) -> Result<Vec<Package>, String> {
    let packages = meta["packages"]
        .as_array()
        .ok_or("`cargo metadata` output has no `packages` list")?;
    let mut out = Vec::new();
    for pkg in packages {
        let name = pkg["name"]
            .as_str()
            .ok_or("a package in `cargo metadata` has no name")?;
        let mut deps: Vec<String> = Vec::new();
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            let dep_name = dep["name"]
                .as_str()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::quiet;

    fn pkg(name: &str, deps: &[&str]) -> Package {
        Package {
            name: name.into(),
            deps: deps.iter().map(|d| d.to_string()).collect(),
        }
    }

    /// Every crate in the table, with `deps` set for the named ones.
    fn workspace(deps: &[(&str, &[&str])]) -> Vec<Package> {
        LAYERS
            .iter()
            .map(|(name, _)| {
                let own = deps
                    .iter()
                    .find(|(n, _)| n == name)
                    .map_or(&[][..], |d| d.1);
                pkg(name, own)
            })
            .collect()
    }

    /// The problems with the table's crates when `name` declares `deps`.
    fn problems(name: &str, deps: &[&str]) -> Vec<String> {
        check(&workspace(&[(name, deps)]))
    }

    /// Asserts exactly one problem, holding every needle.
    fn one_problem(problems: &[String], needles: &[&str]) {
        assert_eq!(problems.len(), 1, "{problems:?}");
        for needle in needles {
            assert!(problems[0].contains(needle), "{needle}: {problems:?}");
        }
    }

    #[test]
    fn downward_dependencies_pass() {
        let packages = workspace(&[
            ("shade-engine", &["shade-core", "shade-platform"]),
            (
                "shade-ui",
                &["shade-engine", "shade-ui-kit", "egui", "eframe"],
            ),
            (
                "shade-platform-linux",
                &["shade-platform", "ashpd", "zbus", "serde"],
            ),
            ("shade-ui-kit", &["egui", "wgpu"]),
            ("shade-platform-macos", &["objc2", "objc2-app-kit"]),
            ("shade-fs", &["shade-core"]),
            ("shade", &["shade-ui", "shade-core", "shade-engine"]),
        ]);
        assert_eq!(check(&packages), Vec::<String>::new());
    }

    #[test]
    fn upward_and_same_layer_dependencies_are_rejected_naming_both_crates() {
        for (from, to, needle) in [
            (
                "shade-core",
                "shade-engine",
                "`shade-core` (L0) depends on `shade-engine` (L4)",
            ),
            (
                "shade-core",
                "shade-fs",
                "`shade-core` (L0) depends on `shade-fs` (L1)",
            ),
            (
                "shade-doc",
                "shade-color",
                "`shade-doc` (L1) depends on `shade-color` (L1)",
            ),
            (
                "shade-color",
                "shade-fs",
                "`shade-color` (L1) depends on `shade-fs` (L1)",
            ),
            (
                "xtask",
                "shade-core",
                "`xtask` (tool) depends on `shade-core` (L0)",
            ),
            ("shade", "xtask", "`shade` (app) depends on `xtask` (tool)"),
        ] {
            one_problem(
                &problems(from, &[to]),
                &[needle, "only depend on lower layers"],
            );
        }
    }

    #[test]
    fn crate_missing_from_the_table_is_rejected() {
        let mut packages = workspace(&[("shade", &["shade-new"])]);
        packages.push(pkg("shade-new", &["shade-core"]));
        one_problem(
            &check(&packages),
            &["`shade-new` is not in the layer table"],
        );
    }

    #[test]
    fn toolkit_outside_ui_is_rejected() {
        for dep in ["egui", "eframe", "winit", "wgpu", "egui_extras"] {
            let needle = format!("`shade-engine` depends on `{dep}`");
            one_problem(
                &problems("shade-engine", &[dep]),
                &[&needle, "only ui-kit and ui"],
            );
        }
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
            one_problem(&problems("shade-ui", &[dep]), &["only platform-* crates"]);
        }
        // The `platform` traits crate is not a backend.
        one_problem(
            &problems("shade-platform", &["zbus"]),
            &["only platform-* crates"],
        );
    }

    #[test]
    fn parses_cargo_metadata_output() {
        let meta = serde_json::json!({
            "packages": [
                {"name": "shade-core", "dependencies": []},
                {"name": "shade", "id": "x", "dependencies": [
                    {"name": "shade-core", "rename": null, "kind": null, "optional": false},
                    {"name": "shade-engine", "rename": "eng", "kind": "dev", "req": "*"},
                    {"name": "shade-core", "kind": "build"}
                ]}
            ],
            "version": 1, "workspace_root": "/w"
        });
        assert_eq!(
            packages(&meta).unwrap(),
            [
                pkg("shade-core", &[]),
                pkg("shade", &["shade-core", "shade-engine"]),
            ]
        );
    }

    #[test]
    fn bad_metadata_is_an_error_not_a_panic() {
        for text in [
            "{}",
            r#"{"packages": 3}"#,
            r#"{"packages": [{"dependencies": []}]}"#,
            r#"{"packages": [{"name": "a", "dependencies": [{"kind": null}]}]}"#,
        ] {
            let meta: Value = serde_json::from_str(text).unwrap();
            assert!(packages(&meta).is_err(), "{text}");
        }
    }

    #[test]
    fn foreign_workspace_is_skipped_but_a_new_shade_crate_is_not() {
        assert!(!is_shade_workspace(&[pkg("fixture", &[])]));
        let mut packages = workspace(&[]);
        packages.push(pkg("fixture", &[]));
        assert!(is_shade_workspace(&packages));
        assert_eq!(check(&packages).len(), 1);
    }

    #[test]
    fn real_workspace_passes() {
        assert_eq!(run(&quiet(crate::workspace_root())), Ok(()));
    }
}
