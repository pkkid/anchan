//! The M4 exit check: the ruler's settings survive a restart. One process sets the length,
//! orientation, preset and lock; a second process reads the same state back through
//! `settings.get` and `ruler.*`; and a forwarded `shade ruler` reaches a running `shade serve`
//! that reads the same `shade.json`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::support::{Home, TestResult};

/// Writes `steps` as a script in the home dir and returns its path.
fn script(
    home: &Home,
    name: &str,
    steps: &[(&str, Value)],
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut lines = String::new();
    for (id, params) in steps {
        lines.push_str(&json!({"id": id, "params": params}).to_string());
        lines.push('\n');
    }
    let path = home.dir.path().join(name);
    std::fs::write(&path, lines)?;
    Ok(path)
}

fn text(path: &Path) -> Result<&str, Box<dyn std::error::Error>> {
    Ok(path.to_str().ok_or("temp path is not UTF-8")?)
}

/// Runs `steps` as a `shade run` script in a process of its own, and returns each result.
fn run_steps(
    home: &Home,
    name: &str,
    steps: &[(&str, Value)],
) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let out = home.run(&["run", text(&script(home, name, steps)?)?])?;
    assert_eq!(out.code, Some(0), "{}{}", out.stdout, out.stderr);
    let lines = out.lines()?;
    assert_eq!(lines.len(), steps.len(), "{}", out.stdout);
    for line in &lines {
        assert_eq!(line["ok"], true, "{line}");
    }
    Ok(lines.into_iter().map(|l| l["result"].clone()).collect())
}

/// The keys the first process sets, and the values it sets them to. Ink is 40 px with 11 pt
/// numbers, a #1E1E1E background and #FFFFFF ticks at 85%.
fn saved() -> Vec<(&'static str, Value)> {
    vec![
        ("ruler.length", json!(720)),
        ("ruler.orientation", json!("vertical")),
        ("ruler.preset", json!("ink")),
        ("ruler.background", json!("#1E1E1E")),
        ("ruler.foreground", json!("#FFFFFF")),
        ("ruler.lock", json!(true)),
    ]
}

/// `settings.get` for each saved key, as `(key, value)`.
fn read_back(results: &[Value]) -> Vec<(String, Value)> {
    results
        .iter()
        .map(|r| {
            (
                r["key"].as_str().unwrap_or_default().to_owned(),
                r["value"].clone(),
            )
        })
        .collect()
}

fn want() -> Vec<(String, Value)> {
    saved()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
}

#[test]
fn ruler_settings_set_in_one_process_are_read_back_by_the_next_and_by_serve() -> TestResult {
    let home = Home::new("M4.8-ruler")?;

    // Process 1 sets length, orientation, preset and lock.
    let set = run_steps(
        &home,
        "set-M4.8.jsonl",
        &[
            ("ruler.length.set", json!({"px": 720})),
            ("ruler.orientation.set", json!({"value": "vertical"})),
            ("ruler.preset.apply", json!({"name": "ink"})),
            ("ruler.lock.set", json!({"on": true})),
        ],
    )?;
    assert_eq!(set[3]["ruler"]["lock"], true, "{}", set[3]);
    let on_disk: Value = serde_json::from_slice(&std::fs::read(home.config_file())?)?;
    assert_eq!(on_disk["settings"]["ruler"]["length"], 720, "{on_disk}");

    // Process 2 reads the same state back through `settings.get` and `ruler.*`.
    let mut steps: Vec<(&str, Value)> = saved()
        .into_iter()
        .map(|(key, _)| ("settings.get", json!({ "key": key })))
        .collect();
    // Given nothing to change, a ruler command saves nothing and returns the whole ruler.
    steps.push(("ruler.style.set", json!({})));
    // A flip reads the saved lock (on) and turns it off; the next process sees that too.
    steps.push(("ruler.lock.set", json!({})));
    let read = run_steps(&home, "read-M4.8.jsonl", &steps)?;
    let keys = saved().len();
    assert_eq!(read_back(&read[..keys]), want());
    let ruler = &read[keys]["ruler"];
    assert_eq!(read[keys]["previous"], json!({}), "{}", read[keys]);
    assert_eq!(ruler["length"], 720, "{ruler}");
    assert_eq!(ruler["orientation"], "vertical", "{ruler}");
    assert_eq!(ruler["preset"], "ink", "{ruler}");
    assert_eq!(ruler["thickness"], 40, "{ruler}");
    assert_eq!(ruler["opacity"], 85, "{ruler}");
    assert_eq!(ruler["font_size"], 11, "{ruler}");
    assert_eq!(ruler["lock"], true, "{ruler}");
    assert_eq!(read[keys + 1]["ruler"]["lock"], false, "{}", read[keys + 1]);
    assert_eq!(read[keys + 1]["previous"], json!({"lock": true}));

    // A running `shade serve` reads the same shade.json, and a forwarded `shade ruler`
    // reaches it: `ruler.show` needs the UI, so the headless primary answers `unsupported`
    // exactly as it does to the same request sent straight to it, and changes nothing.
    let screen = home.screen(&[[0, 0, 0]])?;
    let mut primary = home.spawn(&["serve", "--screen", &screen])?;
    assert_eq!(
        primary.first["result"]["serving"], true,
        "{}",
        primary.first
    );
    let direct = home.request("ruler.show", json!({"orientation": "horizontal"}))?;
    assert_eq!(direct["ok"], false, "{direct}");
    assert_eq!(direct["error"]["code"], "unsupported", "{direct}");
    let forwarded = home.run(&["ruler", "--horizontal"])?;
    assert_eq!(forwarded.code, Some(1), "{}", forwarded.stderr);
    assert_eq!(forwarded.json()?, direct);
    let plain = home.run(&["ruler"])?;
    assert_eq!(plain.code, Some(1), "{}", plain.stderr);
    assert_eq!(plain.json()?, home.request("ruler.show", json!({}))?);

    let mut served = Vec::new();
    for (key, _) in saved() {
        let reply = home.request("settings.get", json!({ "key": key }))?;
        assert_eq!(reply["ok"], true, "{reply}");
        served.push(reply["result"].clone());
    }
    let mut after_flip = want();
    after_flip[5].1 = json!(false);
    assert_eq!(
        read_back(&served),
        after_flip,
        "serve sees process 2's flip"
    );
    assert_eq!(home.request("app.quit", json!({}))?["ok"], true);
    assert_eq!(primary.wait()?, Some(0));
    Ok(())
}

#[test]
fn bad_ruler_flags_exit_with_code_2() -> TestResult {
    let home = Home::new("M4.8-usage")?;
    for args in [
        &["ruler", "--vertical", "--horizontal"][..],
        &["ruler", "--vertical=yes"],
        &["ruler", "--screen", "s.png"],
        &["ruler", "vertical"],
    ] {
        let out = home.run(args)?;
        assert_eq!(out.code, Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {}", out.stdout);
        assert!(out.stderr.contains("Usage:"), "{args:?}: {}", out.stderr);
    }
    Ok(())
}
