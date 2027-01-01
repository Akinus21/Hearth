//! Store: the Tongs CLI front-end.
//!
//! Hearth never edits Tongs state files directly. Every read and
//! write goes through the `tongs` verbs (the Billet pattern: the
//! daemon notices file changes and re-resolves). This module owns
//! the verb argument construction and the small parsers for the
//! profile verbs and focus memory; catalog row parsing lives in
//! catalog.rs. `run` is the only function that spawns `tongs`.

use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// game | tuned | generic (as printed by tongs)
    pub class: String,
    pub label: String,
    /// shipped | user | modified
    pub origin: String,
    pub internal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resolution {
    pub app_id: String,
    pub profile: Option<String>,
    pub class: Option<String>,
    pub why: Option<String>,
    pub label: Option<String>,
    pub transparent: bool,
}

/// `tongs profiles list`: name TAB class TAB label TAB origin TAB internal
pub fn parse_profiles(tsv: &str) -> Vec<Profile> {
    tsv.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some(Profile {
                name: f.next()?.to_string(),
                class: f.next().unwrap_or("generic").to_string(),
                label: f.next().unwrap_or("").to_string(),
                origin: f.next().unwrap_or("shipped").to_string(),
                internal: f.next().map(|v| v.trim() == "1").unwrap_or(false),
            })
        })
        .collect()
}

/// `tongs profiles resolve <app_id>`: key=value lines, or
/// `transparent=1` for shell surfaces that never re-resolve.
pub fn parse_resolve(out: &str) -> Resolution {
    let mut r = Resolution::default();
    for line in out.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "app_id" => r.app_id = v.trim().to_string(),
            "profile" => r.profile = Some(v.trim().to_string()),
            "class" => r.class = Some(v.trim().to_string()),
            "why" => r.why = Some(v.trim().to_string()),
            "label" => r.label = Some(v.trim().to_string()),
            "transparent" => r.transparent = v.trim() == "1",
            _ => {}
        }
    }
    r
}

/// `tongs catalog memory` prints "tab<TAB>id".
pub fn parse_memory(out: &str) -> Option<(String, String)> {
    let line = out.lines().next()?.trim_end();
    let (tab, id) = line.split_once('\t')?;
    if tab.is_empty() {
        return None;
    }
    Some((tab.to_string(), id.to_string()))
}

// ── Verb argument construction ──────────────────────────────────

pub fn args_catalog_list(all: bool) -> Vec<String> {
    let mut a = vec!["catalog".into(), "list".into()];
    if all {
        a.push("--all".into());
    }
    a
}
pub fn args_catalog_hidden() -> Vec<String> {
    vec!["catalog".into(), "hidden".into()]
}
pub fn args_catalog_launch(id: &str) -> Vec<String> {
    vec!["catalog".into(), "launch".into(), id.into()]
}
pub fn args_catalog_fav(id: &str, fav: bool) -> Vec<String> {
    vec![
        "catalog".into(),
        if fav { "fav".into() } else { "unfav".into() },
        id.into(),
    ]
}
pub fn args_catalog_hide(id: &str, hide: bool) -> Vec<String> {
    vec![
        "catalog".into(),
        if hide { "hide".into() } else { "unhide".into() },
        id.into(),
    ]
}
pub fn args_memory_get() -> Vec<String> {
    vec!["catalog".into(), "memory".into()]
}
pub fn args_memory_set(tab: &str, id: &str) -> Vec<String> {
    vec![
        "catalog".into(),
        "memory".into(),
        "--tab".into(),
        tab.into(),
        "--id".into(),
        id.into(),
    ]
}
pub fn args_profiles_list() -> Vec<String> {
    vec!["profiles".into(), "list".into()]
}
pub fn args_resolve(app_id: &str) -> Vec<String> {
    vec!["profiles".into(), "resolve".into(), app_id.into()]
}
pub fn args_switch_now(profile: &str) -> Vec<String> {
    vec!["profiles".into(), "switch-now".into(), profile.into()]
}
pub fn args_associate(app_id: &str, profile: &str) -> Vec<String> {
    vec![
        "profiles".into(),
        "associate".into(),
        app_id.into(),
        profile.into(),
    ]
}
pub fn args_create_for_app(app_id: &str) -> Vec<String> {
    vec!["profiles".into(), "create-for-app".into(), app_id.into()]
}

// ── Running the CLI ─────────────────────────────────────────────

/// The tongs binary: `HEARTH_TONGS` overrides for testing.
pub fn tongs_bin() -> String {
    std::env::var("HEARTH_TONGS").unwrap_or_else(|_| "tongs".to_string())
}

pub fn run(args: &[String]) -> Result<String, String> {
    let out = Command::new(tongs_bin())
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tongs_bin()))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if !stderr.is_empty() {
            stderr
        } else {
            stdout.trim().to_string()
        };
        Err(if msg.is_empty() {
            format!("tongs {} failed", args.join(" "))
        } else {
            msg
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_parse() {
        assert_eq!(
            parse_memory("recent\tsteam:730\n"),
            Some(("recent".into(), "steam:730".into()))
        );
        assert_eq!(parse_memory(""), None);
        assert_eq!(parse_memory("no-tab-here"), None);
        assert_eq!(parse_memory("\tsteam:1"), None);
    }

    #[test]
    fn profiles_and_resolve_parse() {
        let v = parse_profiles("niello-hearth\ttuned\tHearth\tshipped\t0\n");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].label, "Hearth");
        let r = parse_resolve("app_id=x\nprofile=niello-game\nclass=game\nwhy=association\nlabel=Passthrough\n");
        assert_eq!(r.profile.as_deref(), Some("niello-game"));
        assert_eq!(r.label.as_deref(), Some("Passthrough"));
    }

    #[test]
    fn verb_args() {
        assert_eq!(args_catalog_list(false), ["catalog", "list"]);
        assert_eq!(args_catalog_list(true), ["catalog", "list", "--all"]);
        assert_eq!(args_catalog_launch("steam:730"), ["catalog", "launch", "steam:730"]);
        assert_eq!(args_catalog_fav("app:x", true), ["catalog", "fav", "app:x"]);
        assert_eq!(args_catalog_fav("app:x", false), ["catalog", "unfav", "app:x"]);
        assert_eq!(args_catalog_hide("app:x", true), ["catalog", "hide", "app:x"]);
        assert_eq!(args_catalog_hide("app:x", false), ["catalog", "unhide", "app:x"]);
        assert_eq!(
            args_memory_set("games", "steam:1"),
            ["catalog", "memory", "--tab", "games", "--id", "steam:1"]
        );
        assert_eq!(args_switch_now("spotify"), ["profiles", "switch-now", "spotify"]);
        assert_eq!(
            args_create_for_app("com.spotify.Client"),
            ["profiles", "create-for-app", "com.spotify.Client"]
        );
    }
}
