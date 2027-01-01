//! Niri IPC helpers: window lookup for the Focus/Close actions.
//!
//! Hand-rolled parsing, same rationale as Billet's apps.rs: the
//! only fields Hearth needs are `id` and `app_id`, and a full JSON
//! dependency is not justified by them. Degrades to empty results
//! on any shape it does not recognise, and to no-ops when niri is
//! absent (off-session, tests).

use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NiriWindow {
    pub id: u64,
    pub app_id: String,
}

/// Extract the string value of `"key"` inside one JSON object
/// chunk, honouring backslash escapes only enough to find the real
/// closing quote.
fn json_string(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let after = &obj[pos + needle.len()..];
    let colon = after.find(':')?;
    let after = after[colon + 1..].trim_start();
    let stripped = after.strip_prefix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for c in stripped.chars() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn json_u64(obj: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let after = &obj[pos + needle.len()..];
    let colon = after.find(':')?;
    let digits: String = after[colon + 1..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Parse `niri msg --json windows` output into (id, app_id) pairs.
/// Objects with a null app_id are skipped.
pub fn parse_windows(json: &str) -> Vec<NiriWindow> {
    let mut out = Vec::new();
    // Window objects are flat; splitting on the object boundary is
    // enough for the two scalar fields we read.
    for chunk in json.split('{').skip(1) {
        let Some(app_id) = json_string(chunk, "app_id") else {
            continue;
        };
        let Some(id) = json_u64(chunk, "id") else {
            continue;
        };
        if !app_id.is_empty() {
            out.push(NiriWindow { id, app_id });
        }
    }
    out
}

/// The first window whose app_id matches, if any.
pub fn find_window(windows: &[NiriWindow], app_id: &str) -> Option<u64> {
    windows.iter().find(|w| w.app_id == app_id).map(|w| w.id)
}

pub fn list_windows() -> Vec<NiriWindow> {
    let out = Command::new("niri")
        .args(["msg", "--json", "windows"])
        .output();
    let Ok(out) = out else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    parse_windows(&String::from_utf8_lossy(&out.stdout))
}

/// Fire-and-forget niri action; silently does nothing when niri is
/// absent (the caller treats that as "leave the key unhandled"
/// territory — focus return is best-effort by design).
pub fn action(args: &[&str]) -> bool {
    let mut full: Vec<&str> = vec!["msg", "action"];
    full.extend_from_slice(args);
    Command::new("niri")
        .args(&full)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"[{"id":3,"title":"Iron","app_id":"org.blueak.iron","pid":11,"workspace_id":1},{"id":7,"title":"CS2","app_id":"steam_app_730","pid":12,"workspace_id":1},{"id":9,"title":"x","app_id":null,"pid":13,"workspace_id":2}]"#;

    #[test]
    fn windows_parse() {
        let v = parse_windows(JSON);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], NiriWindow { id: 3, app_id: "org.blueak.iron".into() });
        assert_eq!(find_window(&v, "steam_app_730"), Some(7));
        assert_eq!(find_window(&v, "com.missing.App"), None);
        assert_eq!(parse_windows("").len(), 0);
        assert_eq!(parse_windows("not json").len(), 0);
    }
}
