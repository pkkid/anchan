//! The M2 exit check: `anchan pick` from a shortcut reaches the running Anchan, and a commit
//! there leaves the color on the clipboard and in "Recent colors", across real processes.

use serde_json::{Value, json};

use crate::support::{Home, TestResult};

const BLUE: [u8; 3] = [0x33, 0x66, 0xcc];

#[test]
fn a_forwarded_pick_and_a_commit_copy_the_color_and_keep_it_recent() -> TestResult {
    let home = Home::new("M2.19-pick")?;
    let screen = home.screen(&[[0, 0, 0], BLUE, [255, 255, 255]])?;
    let mut primary = home.spawn(&["serve", "--screen", &screen])?;
    assert_eq!(
        primary.first["result"]["serving"], true,
        "{}",
        primary.first
    );

    // The shortcut line forwards `pick.eyedropper` (the loupe: the magnifier is on by default) and prints the primary's envelope.
    let pick = home.run(&["pick"])?;
    assert_eq!(pick.code, Some(0), "{}", pick.stderr);
    let opened = pick.json()?;
    assert_eq!(opened["ok"], true, "{opened}");
    assert_eq!(opened["result"]["width"], 3);
    assert_eq!(opened["result"]["height"], 1);

    // Clicking the blue pixel, through the control channel as the loupe would.
    let committed = home.request("pick.loupe.commit", json!({"x": 1, "y": 0}))?;
    assert_eq!(committed["ok"], true, "{committed}");
    assert_eq!(
        committed["result"]["color"]["hex"], "#3366CC",
        "{committed}"
    );
    assert!(!committed["result"]["copied"].is_null(), "{committed}");

    // The Fixture clipboard holds it: move away, then paste it back.
    let moved = home.request("pick.set", json!({"value": "#000000"}))?;
    assert_eq!(moved["ok"], true, "{moved}");
    let pasted = home.request("pick.paste", json!({}))?;
    assert_eq!(pasted["ok"], true, "{pasted}");
    assert_eq!(pasted["result"]["hex"], "#3366CC", "{pasted}");

    let quit = home.request("app.quit", json!({}))?;
    assert_eq!(quit["ok"], true, "{quit}");
    assert_eq!(primary.wait()?, Some(0));

    // "Recent colors" in anchan.json has it, stamped with the real clock.
    let config: Value = serde_json::from_slice(&std::fs::read(home.config_file())?)?;
    let items = config["palettes"]["items"]
        .as_array()
        .ok_or_else(|| format!("no palettes in anchan.json: {config}"))?;
    let today = items
        .iter()
        .find(|p| p["auto"] == "recent")
        .ok_or_else(|| format!("no Recent colors: {config}"))?;
    let colors = today["colors"].as_array().ok_or("no colors")?;
    assert_eq!(colors.len(), 1, "{today}");
    for (channel, byte) in ["r", "g", "b"].iter().zip(BLUE) {
        let stored = colors[0]["color"][channel].as_f64().ok_or("no channel")?;
        assert!((stored - f64::from(byte) / 255.0).abs() < 1e-6, "{today}");
    }
    let picked_at = colors[0]["picked_at"].as_u64().ok_or("no picked_at")?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    assert!(now.as_secs().abs_diff(picked_at) < 600, "{today}");
    Ok(())
}

#[test]
fn pick_with_a_screen_and_no_instance_runs_headless_until_the_loupe_closes() -> TestResult {
    let home = Home::new("M2.19-headless")?;
    let screen = home.screen(&[BLUE, [255, 255, 255]])?;
    // No display and no session bus in the environment: a window could not open.
    let mut primary = home.spawn(&["pick", "--screen", &screen])?;
    assert_eq!(primary.first["ok"], true, "{}", primary.first);
    assert_eq!(primary.first["result"]["width"], 2);
    assert!(primary.running()?, "it serves while the loupe is open");

    let committed = home.request("pick.loupe.commit", json!({"x": 0, "y": 0}))?;
    assert_eq!(committed["ok"], true, "{committed}");
    assert_eq!(committed["result"]["open"], false);
    assert_eq!(primary.wait()?, Some(0), "the loupe closed, so it exits");
    let config = std::fs::read_to_string(home.config_file())?;
    assert!(config.contains("\"recent\""), "{config}");
    Ok(())
}

#[test]
fn pick_window_and_mini_forward_app_open() -> TestResult {
    let home = Home::new("M2.19-open")?;
    let screen = home.screen(&[BLUE])?;
    let _primary = home.spawn(&["serve", "--screen", &screen])?;
    for (flag, mode) in [("--window", "full"), ("--mini", "mini")] {
        let out = home.run(&["pick", flag])?;
        let got = out.json()?;
        // The headless primary has no window, so it refuses `app.open` with its own envelope.
        assert_eq!(got["ok"], false, "{flag}: {got}");
        assert_eq!(out.code, Some(1), "{flag}");
        let direct = home.request("app.open", json!({"tool": "pick", "mode": mode}))?;
        assert_eq!(got, direct, "{flag} forwards app.open {{ mode: {mode} }}");
    }
    Ok(())
}
