//! The command registry: every [`CommandSpec`] by id, plus nearest-id suggestions.

use std::collections::HashMap;

use shade_core::Error;

use crate::spec::CommandSpec;

/// How many ids [`Registry::suggest`] returns at most.
pub const MAX_SUGGESTIONS: usize = 3;

/// All commands a session can run, in registration order.
#[derive(Debug, Clone)]
pub struct Registry {
    specs: Vec<&'static CommandSpec>,
    index: HashMap<&'static str, usize>,
}

impl Registry {
    /// The built-in commands, from every area listed in `cmd/mod.rs`.
    pub fn builtin() -> Result<Registry, Error> {
        Registry::from_specs(crate::cmd::all())
    }

    /// A registry over the given specs. Fails with `internal` on a malformed or duplicate id,
    /// which is a bug in the command table.
    pub fn from_specs(
        specs: impl IntoIterator<Item = &'static CommandSpec>,
    ) -> Result<Registry, Error> {
        let mut registry = Registry {
            specs: Vec::new(),
            index: HashMap::new(),
        };
        for spec in specs {
            if !is_valid_id(spec.id) {
                return Err(Error::internal(format!(
                    "malformed command id `{}`",
                    spec.id
                )));
            }
            if registry.index.contains_key(spec.id) {
                return Err(Error::internal(format!(
                    "duplicate command id `{}`",
                    spec.id
                )));
            }
            registry.index.insert(spec.id, registry.specs.len());
            registry.specs.push(spec);
        }
        Ok(registry)
    }

    /// The command with this id.
    pub fn get(&self, id: &str) -> Option<&'static CommandSpec> {
        self.index.get(id).and_then(|&i| self.specs.get(i)).copied()
    }

    /// Every command, in registration order.
    pub fn iter(&self) -> impl Iterator<Item = &'static CommandSpec> + '_ {
        self.specs.iter().copied()
    }

    /// The number of commands.
    pub fn len(&self) -> usize {
        self.specs.len()
    }

    /// Whether there are no commands.
    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }

    /// Up to [`MAX_SUGGESTIONS`] registered ids nearest to `query`, nearest first.
    ///
    /// An id is a candidate when its edit distance from the query is small (at most a third of
    /// the query's length, and at least 2), or when it starts with the query followed by a dot
    /// (`snap.annot` suggests `snap.annot.add`).
    pub fn suggest(&self, query: &str) -> Vec<&'static str> {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let limit = (query.chars().count() / 3).max(2);
        let prefix = format!("{query}.");
        let mut found: Vec<(usize, &'static str)> = self
            .specs
            .iter()
            .filter_map(|spec| {
                let d = edit_distance(&query, spec.id);
                if d <= limit {
                    Some((d, spec.id))
                } else if spec.id.starts_with(&prefix) {
                    Some((d.saturating_add(limit), spec.id))
                } else {
                    None
                }
            })
            .collect();
        found.sort();
        found
            .into_iter()
            .take(MAX_SUGGESTIONS)
            .map(|(_, id)| id)
            .collect()
    }
}

/// Whether `id` has the shape of a command id: two or more dot-separated segments, each a
/// lowercase ASCII letter followed by lowercase letters, digits or `_`.
pub fn is_valid_id(id: &str) -> bool {
    let mut segments = 0;
    for segment in id.split('.') {
        let mut chars = segment.chars();
        if !chars.next().is_some_and(|c| c.is_ascii_lowercase()) {
            return false;
        }
        if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return false;
        }
        segments += 1;
    }
    segments >= 2
}

/// Levenshtein distance over chars, with one row of memory.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = i;
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            let cost = usize::from(ca != cb);
            row[j + 1] = (above + 1).min(row[j] + 1).min(diag + cost);
            diag = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Effect, History, Needs, NoParams, ParamsSpec, always};
    use serde_json::{Value, json};

    fn ok(_: &mut crate::Session, _: &Value) -> Result<Value, Error> {
        Ok(json!({}))
    }

    const fn spec(id: &'static str) -> CommandSpec {
        CommandSpec {
            id,
            label: "x",
            menu: "",
            keys: &[],
            params: ParamsSpec::of::<NoParams>(),
            effect: Effect::Query,
            history: History::None,
            needs: Needs::Headless,
            enabled: always,
            run: ok,
        }
    }

    static SPECS: [CommandSpec; 4] = [
        spec("snap.annot.add"),
        spec("snap.annot.move"),
        spec("snap.save"),
        spec("app.about"),
    ];

    #[test]
    fn edit_distance_basics() {
        assert_eq!(edit_distance("", ""), 0);
        assert_eq!(edit_distance("abc", ""), 3);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
        assert_eq!(edit_distance("app.abuot", "app.about"), 2);
    }

    #[test]
    fn ids_are_validated() {
        for good in ["app.about", "snap.annot.add", "pick.sample_image", "a.b2"] {
            assert!(is_valid_id(good), "{good}");
        }
        for bad in [
            "app",
            "App.about",
            "app..x",
            ".app",
            "app.",
            "app.2x",
            "app.a-b",
            "",
        ] {
            assert!(!is_valid_id(bad), "{bad}");
        }
        let bad: &'static CommandSpec = Box::leak(Box::new(spec("Bad")));
        let err = Registry::from_specs([bad]).unwrap_err();
        assert_eq!(err.code, shade_core::ErrorCode::Internal);
    }

    #[test]
    fn duplicates_are_rejected() {
        let err = Registry::from_specs([&SPECS[0], &SPECS[0]]).unwrap_err();
        assert_eq!(err.code, shade_core::ErrorCode::Internal);
        assert!(err.message.contains("duplicate"), "{}", err.message);
    }

    #[test]
    fn lookup_and_order() {
        let r = Registry::from_specs(&SPECS).unwrap();
        assert_eq!(r.len(), 4);
        assert!(!r.is_empty());
        assert_eq!(r.get("snap.save").map(|s| s.id), Some("snap.save"));
        assert!(r.get("snap.nope").is_none());
        let ids: Vec<_> = r.iter().map(|s| s.id).collect();
        assert_eq!(
            ids,
            [
                "snap.annot.add",
                "snap.annot.move",
                "snap.save",
                "app.about"
            ]
        );
    }

    #[test]
    fn suggestions_are_nearest_first() {
        let r = Registry::from_specs(&SPECS).unwrap();
        assert_eq!(r.suggest("app.abuot"), ["app.about"]);
        assert_eq!(r.suggest("APP.ABOUT"), ["app.about"]);
        assert_eq!(r.suggest("snap.sav"), ["snap.save"]);
        assert_eq!(
            r.suggest("snap.annot"),
            ["snap.annot.add", "snap.annot.move"]
        );
        assert!(r.suggest("zzzzzzzz").is_empty());
        assert!(r.suggest("  ").is_empty());
    }
}
