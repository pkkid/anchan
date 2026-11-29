//! Checks that the Linux packaging files agree with the app identity in `shade_core::app`.
//!
//! The parse checks always run. When `desktop-file-validate` or `appstreamcli` is on `PATH`
//! the files are also run through it.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;
use std::process::Command;

use shade_core::app;

type TestResult = Result<(), Box<dyn Error>>;
type Groups = BTreeMap<String, BTreeMap<String, String>>;

fn linux_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packaging/linux")
}

fn desktop_path() -> PathBuf {
    linux_dir().join(format!("{}.desktop", app::APP_ID))
}

fn metainfo_path() -> PathBuf {
    linux_dir().join(format!("{}.metainfo.xml", app::APP_ID))
}

fn icon_path() -> PathBuf {
    linux_dir().join(format!("icons/hicolor/scalable/apps/{}.svg", app::APP_ID))
}

/// Minimal desktop entry parser: groups of `key=value` lines.
fn parse_desktop(text: &str) -> Result<Groups, String> {
    let mut groups = Groups::new();
    let mut current: Option<String> = None;
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if groups.insert(name.to_owned(), BTreeMap::new()).is_some() {
                return Err(format!("line {}: duplicate group {name}", number + 1));
            }
            current = Some(name.to_owned());
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: expected key=value", number + 1))?;
        let group = current
            .as_ref()
            .and_then(|name| groups.get_mut(name))
            .ok_or_else(|| format!("line {}: key outside a group", number + 1))?;
        group.insert(key.trim().to_owned(), value.trim().to_owned());
    }
    Ok(groups)
}

fn get<'a>(groups: &'a Groups, group: &str, key: &str) -> Result<&'a str, String> {
    groups
        .get(group)
        .and_then(|g| g.get(key))
        .map(String::as_str)
        .ok_or_else(|| format!("missing [{group}] {key}"))
}

/// Text of the first `<tag>...</tag>` element (no attributes on the tag).
fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&close)?;
    Some(xml[start..end].trim())
}

#[test]
fn desktop_entry_matches_app_identity() -> TestResult {
    let groups = parse_desktop(&std::fs::read_to_string(desktop_path())?)?;
    let entry = "Desktop Entry";
    assert_eq!(get(&groups, entry, "Type")?, "Application");
    assert_eq!(get(&groups, entry, "Name")?, app::APP_NAME);
    assert_eq!(get(&groups, entry, "Icon")?, app::APP_ID);
    assert_eq!(get(&groups, entry, "Exec")?, app::BIN_NAME);
    Ok(())
}

#[test]
fn desktop_actions_run_shade_cli_lines() -> TestResult {
    let groups = parse_desktop(&std::fs::read_to_string(desktop_path())?)?;
    let expected = [
        ("capture-area", "Capture Area", "snap --area"),
        ("pick-color", "Pick a Color", "pick"),
        ("show-ruler", "Show Ruler", "ruler"),
    ];
    let actions: Vec<&str> = get(&groups, "Desktop Entry", "Actions")?
        .split(';')
        .filter(|a| !a.is_empty())
        .collect();
    assert_eq!(actions, expected.map(|(id, _, _)| id));
    for (id, name, args) in expected {
        let group = format!("Desktop Action {id}");
        assert_eq!(get(&groups, &group, "Name")?, name);
        assert_eq!(
            get(&groups, &group, "Exec")?,
            format!("{} {args}", app::BIN_NAME)
        );
    }
    Ok(())
}

#[test]
fn metainfo_matches_app_identity() -> TestResult {
    let xml = std::fs::read_to_string(metainfo_path())?;
    assert!(xml.starts_with("<?xml"));
    assert!(xml.contains(r#"<component type="desktop-application">"#));
    assert!(xml.trim_end().ends_with("</component>"));
    assert_eq!(element(&xml, "id"), Some(app::APP_ID));
    assert_eq!(element(&xml, "name"), Some(app::APP_NAME));
    assert_eq!(element(&xml, "binary"), Some(app::BIN_NAME));
    let launchable = format!(
        r#"<launchable type="desktop-id">{}.desktop</launchable>"#,
        app::APP_ID
    );
    assert!(xml.contains(&launchable));
    let release = format!(r#"<release version="{}""#, app::VERSION);
    assert!(
        xml.contains(&release),
        "metainfo has no release for {}",
        app::VERSION
    );
    Ok(())
}

#[test]
fn icon_is_an_svg() -> TestResult {
    let svg = std::fs::read_to_string(icon_path())?;
    assert!(svg.trim_start().starts_with("<svg"));
    assert!(svg.trim_end().ends_with("</svg>"));
    Ok(())
}

/// Runs `program args file` when the program is installed. Returns false when it is not.
fn validate_with(program: &str, args: &[&str], file: PathBuf) -> Result<bool, Box<dyn Error>> {
    let output = match Command::new(program).args(args).arg(&file).output() {
        Ok(output) => output,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "{program} not installed; skipped validating {}",
                file.display()
            );
            return Ok(false);
        }
        Err(err) => return Err(err.into()),
    };
    assert!(
        output.status.success(),
        "{program} failed:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(true)
}

#[test]
fn desktop_file_validate_passes_when_installed() -> TestResult {
    validate_with("desktop-file-validate", &[], desktop_path())?;
    Ok(())
}

#[test]
fn appstreamcli_validate_passes_when_installed() -> TestResult {
    validate_with("appstreamcli", &["validate", "--no-net"], metainfo_path())?;
    Ok(())
}

#[test]
fn parser_rejects_malformed_entries() {
    assert!(parse_desktop("Name=Shade").is_err());
    assert!(parse_desktop("[A]\nno equals sign").is_err());
    assert!(parse_desktop("[A]\n[A]").is_err());
}
