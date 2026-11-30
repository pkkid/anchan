//! The `test-layout` check: tests are shaped the way architecture.md §10 asks.
//!
//! Three rules, checked for every package in the workspace:
//!
//! 1. **One integration test binary per crate.** A crate has at most one, and it is
//!    `tests/<crate>.rs` (the crate's folder or package name). More areas are modules of it,
//!    in `tests/<crate>/`.
//! 2. **No per-milestone test files.** No `.rs` file or folder is named after a milestone
//!    (`parse_m1.rs`, `m2/`, `milestone_tests.rs`).
//! 3. **Property tests share one case count.** A file that uses proptest takes its count from
//!    `shade_core::testing::proptest_cases()`, and any `with_cases(..)` or `cases: ..` is either
//!    that call (maybe divided by a positive literal) or a literal of at most
//!    [`MAX_LITERAL_CASES`].
//!
//! The check reads source text only (comments and string literals are skipped), so it needs
//! no build and no extra dependencies.

use std::fs;
use std::path::{Path, PathBuf};

use crate::ci::{Ctx, StepResult};

/// The largest case count a property test may write as a literal.
const MAX_LITERAL_CASES: u64 = 32;

/// The name the shared case count goes by (see `crates/core/src/testing.rs`).
const SHARED_CASES: &str = "proptest_cases";

/// Folders never searched: build output, VCS data, and anything hidden.
fn skipped_dir(name: &str) -> bool {
    name == "target" || name == "node_modules" || name.starts_with('.')
}

/// Runs the check against the workspace at `ctx.root`.
pub fn run(ctx: &Ctx) -> StepResult {
    let problems = check(&ctx.root)?;
    for problem in &problems {
        ctx.say(&format!("  {problem}"));
    }
    match problems.len() {
        0 => {
            ctx.say("test-layout: ok");
            Ok(())
        }
        1 => Err("1 test layout problem".into()),
        n => Err(format!("{n} test layout problems")),
    }
}

/// Every rule broken under `root`, one line each. `Err` only when the tree cannot be read.
fn check(root: &Path) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    for dir in packages(root)? {
        let manifest = read(&dir.join("Cargo.toml"))?;
        let rel = relative(root, &dir);
        check_binaries(&dir, &rel, &manifest, &mut problems)?;
        for file in rust_files(&dir)? {
            let shown = relative(root, &file);
            check_name(&dir, &file, &shown, &mut problems);
            check_cases(&strip(&read(&file)?), &shown, &mut problems);
        }
    }
    Ok(problems)
}

/// Folders under `root` whose `Cargo.toml` has a `[package]`, sorted.
fn packages(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() && section_lines(&read(&manifest)?, "[package]").is_some() {
            found.push(dir.clone());
        }
        for (path, is_dir) in entries(&dir)? {
            if is_dir && !skipped_dir(&file_name(&path)) {
                todo.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Rule 1: at most one integration test binary, named after the crate.
fn check_binaries(
    dir: &Path,
    rel: &str,
    manifest: &str,
    problems: &mut Vec<String>,
) -> Result<(), String> {
    let mut bins: Vec<PathBuf> = Vec::new();
    let tests = dir.join("tests");
    if !manifest_flag_false(manifest, "autotests") && tests.is_dir() {
        for (path, is_dir) in entries(&tests)? {
            if is_dir && path.join("main.rs").is_file() {
                bins.push(path.join("main.rs"));
            } else if !is_dir && path.extension().is_some_and(|e| e == "rs") {
                bins.push(path);
            }
        }
    }
    for target in test_targets(manifest) {
        let path = dir.join(target);
        if !bins.contains(&path) {
            bins.push(path);
        }
    }
    bins.sort();

    let names = crate_names(dir, manifest);
    let shown: Vec<String> = bins.iter().map(|b| relative(dir, b)).collect();
    if bins.len() > 1 {
        problems.push(format!(
            "{rel}: {} integration test binaries ({}); merge them into tests/{}.rs with one module each",
            bins.len(),
            shown.join(", "),
            names[0],
        ));
    } else if let Some(bin) = bins.first() {
        let ok = bin.parent() == Some(tests.as_path())
            && bin
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|stem| names.iter().any(|n| n == stem));
        if !ok {
            problems.push(format!(
                "{rel}: integration test binary {} should be tests/{}.rs",
                shown[0], names[0],
            ));
        }
    }
    Ok(())
}

/// The names a crate's test binary may take: its folder, then its package name in both
/// spellings.
fn crate_names(dir: &Path, manifest: &str) -> Vec<String> {
    let mut names = vec![file_name(dir)];
    if let Some(name) = section_lines(manifest, "[package]")
        .and_then(|lines| lines.iter().find_map(|l| string_value(l, "name")))
    {
        names.push(name.replace('-', "_"));
        names.push(name);
    }
    names
}

/// The source paths of the `[[test]]` targets in a manifest.
fn test_targets(manifest: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut current: Option<(Option<String>, Option<String>)> = None;
    let mut finish = |entry: Option<(Option<String>, Option<String>)>| {
        if let Some((name, path)) = entry {
            match (path, name) {
                (Some(path), _) => targets.push(path),
                (None, Some(name)) => targets.push(format!("tests/{name}.rs")),
                (None, None) => {}
            }
        }
    };
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            finish(current.take());
            if line == "[[test]]" {
                current = Some((None, None));
            }
        } else if let Some((name, path)) = current.as_mut() {
            if let Some(v) = string_value(line, "name") {
                *name = Some(v);
            } else if let Some(v) = string_value(line, "path") {
                *path = Some(v);
            }
        }
    }
    finish(current);
    targets
}

/// True when the manifest's `[package]` sets `key = false`.
fn manifest_flag_false(manifest: &str, key: &str) -> bool {
    section_lines(manifest, "[package]").is_some_and(|lines| {
        lines.iter().any(|l| {
            l.split_once('=')
                .is_some_and(|(k, v)| k.trim() == key && v.trim() == "false")
        })
    })
}

/// The lines of one `[section]` of a TOML file, or `None` if it has no such section.
fn section_lines<'a>(toml: &'a str, header: &str) -> Option<Vec<&'a str>> {
    let mut lines = toml.lines().map(str::trim);
    lines.position(|l| l == header)?;
    Some(lines.take_while(|l| !l.starts_with('[')).collect())
}

/// The value of `key = "value"` on one TOML line.
fn string_value(line: &str, key: &str) -> Option<String> {
    let (k, v) = line.split_once('=')?;
    if k.trim() != key {
        return None;
    }
    let v = v.trim();
    let v = v.strip_prefix('"')?;
    Some(v[..v.find('"')?].to_string())
}

/// Rule 2: no file or folder below the package is named after a milestone.
fn check_name(dir: &Path, file: &Path, shown: &str, problems: &mut Vec<String>) {
    let rel = file.strip_prefix(dir).unwrap_or(file);
    let named = rel.iter().any(|part| {
        let part = part.to_string_lossy();
        let stem = part.strip_suffix(".rs").unwrap_or(&part);
        milestone_name(stem)
    });
    if named {
        problems.push(format!(
            "{shown}: test files are named after what they test, not a milestone"
        ));
    }
}

/// True when a file or folder name has a milestone word in it: `m1`, `M12`, `milestone`.
fn milestone_name(stem: &str) -> bool {
    stem.split(['_', '-', '.']).any(|word| {
        let word = word.to_ascii_lowercase();
        word.starts_with("milestone")
            || word
                .strip_prefix('m')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Rule 3: property tests take their case count from the shared helper.
fn check_cases(code: &str, shown: &str, problems: &mut Vec<String>) {
    let line = |at: usize| code[..at].matches('\n').count() + 1;
    // Every `proptest!` block sets its own count, so none falls back to proptest's 256.
    for (at, after) in sites(code, "proptest", '!') {
        let body = block(&code[after..]);
        // Only the block's own `#![proptest_config(..)]` attribute sets its count.
        let configured = sites(body, "proptest_config", '(').any(|(start, at)| {
            body[..start].trim_end().ends_with("#![")
                && count_sites(block(&body[at - 1..])).next().is_some()
        });
        if !configured {
            problems.push(format!(
                "{shown}:{}: proptest! block must set its case count with ProptestConfig::with_cases(shade_core::testing::{SHARED_CASES}())",
                line(at),
            ));
        }
    }
    if !code.contains("ProptestConfig") && sites(code, "proptest", '!').next().is_none() {
        return;
    }
    for (at, after, ends) in count_sites(code) {
        let expr = expression(&code[after..], ends);
        if !case_count_ok(expr) {
            problems.push(format!(
                "{shown}:{}: case count `{expr}` must be {SHARED_CASES}() or a literal of at most {MAX_LITERAL_CASES}",
                line(at),
            ));
        }
    }
}

/// The places a case count is set: `with_cases(..)` and `cases: ..`, as (start, start of the
/// value, the characters that end the value).
fn count_sites(code: &str) -> impl Iterator<Item = (usize, usize, &'static str)> + '_ {
    let calls = sites(code, "with_cases", '(').map(|(at, after)| (at, after, ")"));
    let fields = sites(code, "cases", ':').map(|(at, after)| (at, after, ",})"));
    calls.chain(fields)
}

/// Each place `word` stands as a whole word followed (after any whitespace) by `punct`, as
/// (start of the word, just after `punct`). A `:` that starts `::` does not count.
fn sites<'a>(
    code: &'a str,
    word: &'a str,
    punct: char,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(word).filter_map(move |(at, _)| {
        if code[..at].ends_with(ident) {
            return None;
        }
        let rest = &code[at + word.len()..];
        let gap = rest.len() - rest.trim_start().len();
        let mut chars = rest[gap..].chars();
        if chars.next() != Some(punct) || (punct == ':' && chars.next() == Some(':')) {
            return None;
        }
        Some((at, at + word.len() + gap + punct.len_utf8()))
    })
}

/// The bracketed block that starts `text` (after any whitespace), or all of `text` if it is
/// not closed.
fn block(text: &str) -> &str {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &text[..=i];
                }
            }
            _ => {}
        }
    }
    text
}

/// The text up to the first of `ends` outside brackets, trimmed.
fn expression<'a>(text: &'a str, ends: &str) -> &'a str {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth > 0 => depth -= 1,
            _ if depth == 0 && (ends.contains(c) || c == ';') => return text[..i].trim(),
            _ => {}
        }
    }
    text.trim()
}

/// A case count is fine when it is exactly a call of the shared helper (maybe by its path),
/// that call divided by a positive literal (a test that runs many cases per command), or a
/// small literal.
fn case_count_ok(expr: &str) -> bool {
    let tight: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let call = format!("{SHARED_CASES}()");
    let tight = match tight.rsplit_once('/') {
        Some((head, divisor))
            if head.ends_with(&call)
                && divisor.parse::<u64>().is_ok_and(|n| n > 0)
                && !head.contains('/') =>
        {
            head.to_string()
        }
        _ => tight,
    };
    if let Some(path) = tight.strip_suffix(&call) {
        return path.is_empty()
            || (path.ends_with("::")
                && path
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == ':'));
    }
    let digits: String = tight.chars().filter(|c| *c != '_').collect();
    let digits = ["u32", "u64", "usize"]
        .iter()
        .find_map(|t| digits.strip_suffix(t))
        .unwrap_or(&digits);
    digits.parse::<u64>().is_ok_and(|n| n <= MAX_LITERAL_CASES)
}

/// Rust source with comments, string literals and char literals blanked out, so text inside
/// them never trips a rule. Newlines are kept so line numbers still match.
fn strip(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let blank = |out: &mut String, c: char| out.push(if c == '\n' { '\n' } else { ' ' });
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, chars[i]);
                    i += 1;
                }
            }
        } else if let Some(hashes) = raw_string_start(&chars, i) {
            // r"..", r#".."#, br"..": skip to the quote followed by the same number of #.
            i += chars[i..].iter().position(|&c| c == '"').unwrap_or(0) + 1;
            while i < chars.len() {
                if chars[i] == '"' && (1..=hashes).all(|h| chars.get(i + h) == Some(&'#')) {
                    i += hashes + 1;
                    break;
                }
                blank(&mut out, chars[i]);
                i += 1;
            }
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                if let Some(&c) = chars.get(i) {
                    blank(&mut out, c);
                }
                i += 1;
            }
            i += 1;
        } else if c == '\'' && next == Some('\\') {
            i += 2;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i += 1;
        } else if c == '\'' && chars.get(i + 2) == Some(&'\'') {
            i += 3;
        } else {
            if c.is_alphanumeric() || c == '_' {
                // Copy a whole word so `br"` inside an identifier is not read as a string.
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    out.push(chars[i]);
                    i += 1;
                }
                continue;
            }
            out.push(c);
            i += 1;
        }
    }
    out
}

/// If a raw string literal starts at `i`, the number of `#` around it.
fn raw_string_start(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    if chars.get(j) == Some(&'b') || chars.get(j) == Some(&'c') {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let hashes = chars[j..].iter().take_while(|&&c| c == '#').count();
    (chars.get(j + hashes) == Some(&'"')).then_some(hashes)
}

/// Every `.rs` file in a package, skipping build output and nested packages.
fn rust_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(here) = todo.pop() {
        for (path, is_dir) in entries(&here)? {
            if is_dir {
                if !skipped_dir(&file_name(&path)) && !path.join("Cargo.toml").is_file() {
                    todo.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The entries of a folder as (path, is a folder), sorted.
fn entries(dir: &Path) -> Result<Vec<(PathBuf, bool)>, String> {
    let read_dir = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        out.push((entry.path(), is_dir));
    }
    out.sort();
    Ok(out)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `path` below `base`, with `/` separators; `.` for `base` itself.
fn relative(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    let parts: Vec<String> = rel
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch workspace with one crate, `crates/demo` (package `shade-demo`).
    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let root = std::env::temp_dir().join(format!(
                "shade-M0.5-test-layout-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            let fixture = Fixture { root };
            fixture.write(
                "Cargo.toml",
                "[workspace]\nresolver = \"3\"\nmembers = [\"crates/*\"]\n",
            );
            fixture.write(
                "crates/demo/Cargo.toml",
                "[package]\nname = \"shade-demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            );
            fixture.write("crates/demo/src/lib.rs", "pub fn one() -> u8 {\n    1\n}\n");
            fixture
        }

        fn write(&self, rel: &str, text: &str) -> &Fixture {
            let path = self.root.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, text).unwrap();
            self
        }

        fn problems(&self) -> Vec<String> {
            check(&self.root).unwrap()
        }

        fn passes(&self) {
            assert_eq!(self.problems(), Vec::<String>::new());
        }

        /// Asserts exactly one problem, mentioning `needle`.
        fn fails_with(&self, needle: &str) {
            let problems = self.problems();
            assert_eq!(problems.len(), 1, "{problems:#?}");
            assert!(problems[0].contains(needle), "{problems:#?}");
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn quiet(root: PathBuf) -> Ctx {
        Ctx {
            quiet: true,
            ..Ctx::new(root)
        }
    }

    /// A test file using proptest with the given case count expression.
    fn prop_file(cases: &str) -> String {
        format!(
            "use proptest::prelude::*;\nuse shade_core::testing::proptest_cases;\n\n\
             proptest! {{\n    #![proptest_config(ProptestConfig::with_cases({cases}))]\n    \
             #[test]\n    fn holds(x in 0u8..) {{\n        prop_assert!(x >= 0);\n    }}\n}}\n"
        )
    }

    #[test]
    fn the_real_workspace_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        assert_eq!(check(&root).unwrap(), Vec::<String>::new());
        assert_eq!(run(&quiet(root)), Ok(()));
    }

    #[test]
    fn a_crate_with_one_named_test_binary_and_modules_passes() {
        let f = Fixture::new("one-bin");
        f.write(
            "crates/demo/tests/demo.rs",
            "#[path = \"demo/parse.rs\"]\nmod parse;\n",
        )
        .write("crates/demo/tests/demo/parse.rs", "#[test]\nfn ok() {}\n")
        .passes();
        // The package name works as well as the folder name.
        fs::rename(
            f.root.join("crates/demo/tests/demo.rs"),
            f.root.join("crates/demo/tests/shade_demo.rs"),
        )
        .unwrap();
        f.passes();
    }

    #[test]
    fn two_test_binaries_fail() {
        let f = Fixture::new("two-bins");
        f.write("crates/demo/tests/demo.rs", "")
            .write("crates/demo/tests/extra.rs", "")
            .fails_with("2 integration test binaries");
        assert_eq!(
            run(&quiet(f.root.clone())),
            Err("1 test layout problem".into())
        );
    }

    #[test]
    fn a_main_rs_test_folder_counts_as_a_binary() {
        Fixture::new("main-rs")
            .write("crates/demo/tests/demo.rs", "")
            .write("crates/demo/tests/other/main.rs", "")
            .fails_with("2 integration test binaries");
    }

    #[test]
    fn a_manifest_test_target_counts_as_a_binary() {
        let f = Fixture::new("manifest-target");
        f.write("crates/demo/tests/demo.rs", "").write(
            "crates/demo/Cargo.toml",
            "[package]\nname = \"shade-demo\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
             [[test]]\nname = \"slow\"\npath = \"checks/slow.rs\"\n",
        );
        f.fails_with("checks/slow.rs");
    }

    #[test]
    fn a_misnamed_test_binary_fails() {
        Fixture::new("misnamed")
            .write("crates/demo/tests/integration.rs", "")
            .fails_with("should be tests/demo.rs");
    }

    #[test]
    fn milestone_files_fail() {
        Fixture::new("milestone-tests")
            .write("crates/demo/tests/demo.rs", "mod parse_m1;\n")
            .write("crates/demo/tests/parse_m1.rs", "")
            .problems()
            .iter()
            .find(|p| p.contains("not a milestone"))
            .unwrap();
        Fixture::new("milestone-src")
            .write("crates/demo/src/m2/mod.rs", "")
            .fails_with("crates/demo/src/m2/mod.rs");
        Fixture::new("milestone-word")
            .write("crates/demo/src/milestone_checks.rs", "")
            .fails_with("not a milestone");
    }

    #[test]
    fn milestone_names_are_recognised() {
        for bad in [
            "parse_m1",
            "m1",
            "M12_parse",
            "parse-m3",
            "milestone",
            "milestones",
        ] {
            assert!(milestone_name(bad), "{bad}");
        }
        for good in [
            "main", "mod", "m", "mime", "m1x", "parse", "demo", "matrix_2",
        ] {
            assert!(!milestone_name(good), "{good}");
        }
    }

    #[test]
    fn property_tests_with_the_shared_count_or_a_small_literal_pass() {
        Fixture::new("prop-ok")
            .write("crates/demo/tests/demo.rs", &prop_file("proptest_cases()"))
            .write("crates/demo/src/small.rs", &prop_file("32"))
            .passes();
    }

    #[test]
    fn a_large_literal_case_count_fails() {
        Fixture::new("prop-literal")
            .write("crates/demo/tests/demo.rs", &prop_file("1_000"))
            .fails_with("case count `1_000`");
        Fixture::new("prop-struct")
            .write(
                "crates/demo/src/lib.rs",
                "fn config() -> ProptestConfig {\n    \
                 ProptestConfig { cases: 256, ..ProptestConfig::default() }\n}\n",
            )
            .fails_with("lib.rs:2: case count `256`");
    }

    #[test]
    fn a_count_from_anywhere_else_fails() {
        Fixture::new("prop-const")
            .write("crates/demo/tests/demo.rs", &prop_file("MY_CASES"))
            .fails_with("case count `MY_CASES`");
    }

    #[test]
    fn property_tests_without_the_shared_count_fail() {
        let default_count = "use proptest::prelude::*;\nproptest! {\n    #[test]\n    \
                             fn holds(x in 0u8..) {\n        prop_assert!(x >= 0);\n    }\n}\n";
        Fixture::new("prop-default")
            .write("crates/demo/tests/demo.rs", default_count)
            .fails_with("demo.rs:2: proptest! block must set its case count");
    }

    #[test]
    fn a_configured_block_does_not_cover_an_unconfigured_one() {
        let unconfigured = "proptest! {\n    #[test]\n    fn bare(x in 0u8..) {}\n}\n";
        Fixture::new("prop-mask")
            .write(
                "crates/demo/tests/demo.rs",
                &(prop_file("proptest_cases()") + unconfigured),
            )
            .fails_with("demo.rs:11: proptest! block must set its case count");
    }

    #[test]
    fn a_count_in_a_test_body_does_not_configure_the_block() {
        let body_only = "proptest! {\n    #[test]\n    fn bare(x in 0u8..) {\n        \
                         let _ = ProptestConfig::with_cases(proptest_cases());\n    }\n}\n";
        Fixture::new("prop-body")
            .write("crates/demo/tests/demo.rs", body_only)
            .fails_with("demo.rs:1: proptest! block must set its case count");
        let helper = body_only.replace(
            "let _ = ProptestConfig::with_cases(proptest_cases());",
            "proptest_config(ProptestConfig::with_cases(proptest_cases()));",
        );
        Fixture::new("prop-helper")
            .write("crates/demo/tests/demo.rs", &helper)
            .fails_with("demo.rs:1: proptest! block must set its case count");
    }

    #[test]
    fn spacing_does_not_hide_a_large_count() {
        Fixture::new("prop-space-call")
            .write(
                "crates/demo/tests/demo.rs",
                &prop_file("1024").replace("with_cases(", "with_cases ("),
            )
            .fails_with("case count `1024`");
        Fixture::new("prop-space-field")
            .write(
                "crates/demo/src/lib.rs",
                "fn config() -> ProptestConfig {\n    \
                 ProptestConfig { cases : 1024, ..ProptestConfig::default() }\n}\n",
            )
            .fails_with("lib.rs:2: case count `1024`");
    }

    #[test]
    fn comments_and_strings_do_not_count() {
        let src = "// proptest! with_cases(1000)\n/* ProptestConfig { cases: 999 } */\n\
                   const S: &str = \"proptest! with_cases(500)\";\n\
                   const R: &str = r#\"ProptestConfig \"cases: 400\"\"#;\n\
                   fn f<'a>(x: &'a str) -> char { '\"' }\n";
        Fixture::new("prop-comments")
            .write("crates/demo/src/lib.rs", src)
            .passes();
    }

    #[test]
    fn strip_blanks_comments_and_literals_but_keeps_lines() {
        let src = "a // x\nb /* y\n/* z */ */ c \"q\\\"w\" 'd' '\\n' r##\"e\"#f\"## g<'h>";
        let out = strip(src);
        assert_eq!(out.lines().count(), src.lines().count());
        for word in ["a", "b", "c", "g<'h>"] {
            assert!(out.contains(word), "{out:?}");
        }
        for word in ["x", "y", "z", "q", "w", "d", "e", "f"] {
            assert!(!out.contains(word), "{word} in {out:?}");
        }
    }

    #[test]
    fn case_counts_are_judged() {
        for ok in [
            "32",
            "1",
            "16u32",
            "proptest_cases()",
            "shade_core::testing::proptest_cases()",
            "proptest_cases() / 8",
            "shade_core::testing::proptest_cases()/2",
        ] {
            assert!(case_count_ok(ok), "{ok}");
        }
        for bad in [
            "33",
            "1_000",
            "256u32",
            "N",
            "",
            "cases()",
            "proptest_cases() + 1024",
            "2 * proptest_cases()",
            "my_proptest_cases()",
            "proptest_cases() / 0",
            "proptest_cases() / n",
            "1024 / proptest_cases()",
            "proptest_cases() / 2 / 2",
        ] {
            assert!(!case_count_ok(bad), "{bad}");
        }
    }
}
