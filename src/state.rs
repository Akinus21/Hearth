//! Hearth's own state: per-tab sort preferences.
//!
//! Focus memory (tab + tile) lives in Tongs (`tongs catalog
//! memory`) per the design; sort prefs are Hearth-local and live
//! in ~/.local/state/hearth/state.toml as simple `tab=sort` lines
//! (a hand-rolled format on purpose: the app carries no TOML
//! dependency for five lines of state).

use std::collections::HashMap;
use std::path::PathBuf;

use crate::catalog::{Sort, Tab};

pub fn state_path() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_STATE_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("hearth").join("state.toml");
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("hearth")
        .join("state.toml")
}

pub fn parse_sorts(text: &str) -> HashMap<Tab, Sort> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if let (Some(tab), Some(sort)) = (Tab::from_id(k.trim()), Sort::from_id(v.trim())) {
            out.insert(tab, sort);
        }
    }
    out
}

pub fn render_sorts(map: &HashMap<Tab, Sort>) -> String {
    let mut s = String::new();
    for tab in Tab::ALL_TABS {
        if let Some(sort) = map.get(&tab) {
            s.push_str(&format!("{}={}\n", tab.id(), sort.id()));
        }
    }
    s
}

pub fn load_sorts() -> HashMap<Tab, Sort> {
    std::fs::read_to_string(state_path())
        .map(|t| parse_sorts(&t))
        .unwrap_or_default()
}

pub fn save_sorts(map: &HashMap<Tab, Sort>) {
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, render_sorts(map));
}

pub fn sort_for(map: &HashMap<Tab, Sort>, tab: Tab) -> Sort {
    map.get(&tab).copied().unwrap_or_else(|| Sort::default_for(tab))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_round_trip() {
        let mut m = HashMap::new();
        m.insert(Tab::Recent, Sort::Az);
        m.insert(Tab::Games, Sort::MostPlayed);
        let text = render_sorts(&m);
        assert_eq!(text, "recent=az\ngames=played\n");
        assert_eq!(parse_sorts(&text), m);
    }

    #[test]
    fn sorts_parse_tolerates_junk() {
        let m = parse_sorts("garbage\nrecent=bogus\nnope=az\napps=az\n");
        assert_eq!(m.len(), 1);
        assert_eq!(m.get(&Tab::Apps), Some(&Sort::Az));
        assert_eq!(sort_for(&m, Tab::All), Sort::Az); // All defaults A-Z
        assert_eq!(sort_for(&m, Tab::Games), Sort::Recent);
    }
}
