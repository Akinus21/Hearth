//! Catalog: the parsed `tongs catalog list` row set plus the pure
//! view logic — tab filtering, search, sorts, grid movement maths
//! and the scroll-follow (ensure-visible) computation.
//!
//! Everything here is pure and unit-tested; process spawning lives
//! in store.rs. The catalog server (tongs) owns de-duplication: a
//! row set is trusted as-is.

/// One catalog row. Column order is the `tongs catalog list`
/// contract (13 tab-separated columns):
/// kind, id, name, last_played, playtime_min, artwork, running,
/// meta, fav, icon, app_id, target, hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// steam | shortcut | app
    pub kind: String,
    /// steam:<appid> | shortcut:<u32> | app:<desktop-id>
    pub id: String,
    pub name: String,
    /// Epoch seconds of the last launch (0 = never).
    pub last_played: i64,
    pub playtime_min: i64,
    /// Artwork path, None when the column is "-".
    pub artwork: Option<String>,
    pub running: bool,
    /// Pre-formatted meta line from tongs ("964 h played · ...").
    pub meta: String,
    pub fav: bool,
    /// Themed icon name or icon file path, None when "-".
    pub icon: Option<String>,
    /// Window app id for profile resolution, None when "-"
    /// (shortcuts have none).
    pub app_id: Option<String>,
    pub target: String,
    pub hidden: bool,
}

impl Item {
    pub fn is_game(&self) -> bool {
        self.kind == "steam" || self.kind == "shortcut"
    }
    /// First display glyph for the generated-tile fallback.
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "?".to_string())
    }
}

fn dash_none(v: &str) -> Option<String> {
    let v = v.trim();
    if v.is_empty() || v == "-" {
        None
    } else {
        Some(v.to_string())
    }
}

/// Parse `tongs catalog list [--all]` output. Rows with fewer than
/// 2 columns are skipped; missing trailing columns default.
pub fn parse_catalog(tsv: &str) -> Vec<Item> {
    tsv.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 2 {
                return None;
            }
            let get = |i: usize| f.get(i).copied().unwrap_or("");
            Some(Item {
                kind: get(0).to_string(),
                id: get(1).to_string(),
                name: get(2).to_string(),
                last_played: get(3).trim().parse().unwrap_or(0),
                playtime_min: get(4).trim().parse().unwrap_or(0),
                artwork: dash_none(get(5)),
                running: get(6).trim() == "1",
                meta: get(7).to_string(),
                fav: get(8).trim() == "1",
                icon: dash_none(get(9)),
                app_id: dash_none(get(10)),
                target: get(11).to_string(),
                hidden: get(12).trim() == "1",
            })
        })
        .collect()
}

// ── Tabs ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    Recent,
    All,
    Games,
    Apps,
    Favourites,
}

impl Tab {
    pub const ALL_TABS: [Tab; 5] = [
        Tab::Recent,
        Tab::All,
        Tab::Games,
        Tab::Apps,
        Tab::Favourites,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            Tab::Recent => "recent",
            Tab::All => "all",
            Tab::Games => "games",
            Tab::Apps => "apps",
            Tab::Favourites => "favourites",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Tab::Recent => "Recent",
            Tab::All => "All",
            Tab::Games => "Games",
            Tab::Apps => "Apps",
            Tab::Favourites => "Favourites",
        }
    }

    pub fn from_id(id: &str) -> Option<Tab> {
        Tab::ALL_TABS.iter().copied().find(|t| t.id() == id)
    }

    pub fn next(&self) -> Tab {
        let i = Tab::ALL_TABS.iter().position(|t| t == self).unwrap_or(0);
        Tab::ALL_TABS[(i + 1) % Tab::ALL_TABS.len()]
    }

    pub fn prev(&self) -> Tab {
        let i = Tab::ALL_TABS.iter().position(|t| t == self).unwrap_or(0);
        Tab::ALL_TABS[(i + Tab::ALL_TABS.len() - 1) % Tab::ALL_TABS.len()]
    }

    pub fn includes(&self, item: &Item) -> bool {
        match self {
            // Recent is the home view: the whole catalog in catalog
            // order (running first, then recency — the server's
            // order IS the recent order).
            Tab::Recent | Tab::All => true,
            Tab::Games => item.is_game(),
            Tab::Apps => item.kind == "app",
            Tab::Favourites => item.fav,
        }
    }
}

// ── Sorts ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sort {
    /// The catalog's own order (running first, then recency).
    Recent,
    Az,
    /// playtime_min desc, then recency.
    MostPlayed,
}

impl Sort {
    pub fn id(&self) -> &'static str {
        match self {
            Sort::Recent => "recent",
            Sort::Az => "az",
            Sort::MostPlayed => "played",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Sort::Recent => "Recent",
            Sort::Az => "A-Z",
            Sort::MostPlayed => "Most played",
        }
    }
    pub fn from_id(id: &str) -> Option<Sort> {
        match id {
            "recent" => Some(Sort::Recent),
            "az" => Some(Sort::Az),
            "played" => Some(Sort::MostPlayed),
            _ => None,
        }
    }
    pub fn next(&self) -> Sort {
        match self {
            Sort::Recent => Sort::Az,
            Sort::Az => Sort::MostPlayed,
            Sort::MostPlayed => Sort::Recent,
        }
    }
    /// Default sort per tab (proposal 4.3): Recent keeps the
    /// catalog order; All is A-Z; the rest start at Recent.
    pub fn default_for(tab: Tab) -> Sort {
        match tab {
            Tab::All => Sort::Az,
            _ => Sort::Recent,
        }
    }
}

/// The view pipeline: tab filter → search filter → sort. Search is
/// a case-insensitive name substring match over the current tab.
pub fn view_items(items: &[Item], tab: Tab, search: &str, sort: Sort) -> Vec<Item> {
    let q = search.trim().to_lowercase();
    let mut v: Vec<Item> = items
        .iter()
        .filter(|i| tab.includes(i))
        .filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q))
        .cloned()
        .collect();
    match sort {
        Sort::Recent => { /* catalog order, already correct */ }
        Sort::Az => v.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        }),
        Sort::MostPlayed => v.sort_by(|a, b| {
            b.playtime_min
                .cmp(&a.playtime_min)
                .then_with(|| b.last_played.cmp(&a.last_played))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        }),
    }
    v
}

// ── Grid maths ──────────────────────────────────────────────────

/// How many tile columns fit a viewport of `viewport_w` px when a
/// tile is `tile_w` px wide with `spacing` px between tiles.
pub fn column_count(viewport_w: i32, tile_w: i32, spacing: i32) -> usize {
    if tile_w <= 0 || viewport_w <= 0 {
        return 1;
    }
    (((viewport_w + spacing) / (tile_w + spacing)).max(1)) as usize
}

/// How many tile rows are fully visible in `viewport_h` px.
pub fn rows_per_page(viewport_h: i32, tile_h: i32, spacing: i32) -> usize {
    if tile_h <= 0 || viewport_h <= 0 {
        return 1;
    }
    (((viewport_h + spacing) / (tile_h + spacing)).max(1)) as usize
}

/// Spatial selection movement. Clamps at edges, never wraps rows:
/// horizontal moves stay inside the current row; vertical moves
/// keep the column where the target row has one, land on the last
/// item when stepping into a short final row from above, and stay
/// put when already in the last row.
pub fn move_index(cur: usize, len: usize, cols: usize, dx: i32, dy: i32) -> usize {
    if len == 0 {
        return 0;
    }
    let cols = cols.max(1);
    let cur = cur.min(len - 1);
    if dx != 0 {
        let row_start = (cur / cols) * cols;
        let row_end = (row_start + cols).min(len) - 1;
        let t = cur as i32 + dx;
        return t.clamp(row_start as i32, row_end as i32) as usize;
    }
    if dy != 0 {
        let step = dy.unsigned_abs() as usize * cols;
        if dy > 0 {
            let t = cur + step;
            if t < len {
                return t;
            }
            let last_row = (len - 1) / cols;
            if cur / cols >= last_row {
                return cur;
            }
            return len - 1;
        } else if cur >= step {
            return cur - step;
        } else {
            // Already in the top row: clamp, keeping the column.
            return cur;
        }
    }
    cur
}

/// Scroll-follow: given a child's top/height in content
/// coordinates and the current viewport top/height, return the new
/// viewport top that makes the child fully visible, moving as
/// little as possible. A child taller than the viewport aligns its
/// top. The caller clamps to the adjustment's range.
pub fn ensure_visible(child_top: f64, child_h: f64, view_top: f64, view_h: f64) -> f64 {
    if child_h >= view_h {
        return child_top;
    }
    if child_top < view_top {
        child_top
    } else if child_top + child_h > view_top + view_h {
        child_top + child_h - view_h
    } else {
        view_top
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &str = "steam\tsteam:730\tCounter-Strike 2\t1700000000\t57640\t/tmp/cs2.jpg\t1\t964 h played\t1\t-\tsteam_app_730\tsteam://rungameid/730\t0\n\
        app\tapp:org.blueak.iron\tIron\t0\t0\t-\t0\t\t0\torg.blueak.iron\torg.blueak.iron\t/usr/share/applications/org.blueak.iron.desktop\t0\n\
        shortcut\tshortcut:42\tFirefox (BoilR)\t1690000000\t120\t-\t0\t2 h played\t0\tfirefox\t-\tfirefox\t0\n\
        app\tapp:secret\tSecret\t0\t0\t-\t0\t\t0\t-\t-\tsecret\t1\n";

    #[test]
    fn parse_full_rows() {
        let v = parse_catalog(ROWS);
        assert_eq!(v.len(), 4);
        let cs = &v[0];
        assert_eq!(cs.kind, "steam");
        assert_eq!(cs.id, "steam:730");
        assert_eq!(cs.last_played, 1700000000);
        assert_eq!(cs.playtime_min, 57640);
        assert_eq!(cs.artwork.as_deref(), Some("/tmp/cs2.jpg"));
        assert!(cs.running);
        assert!(cs.fav);
        assert_eq!(cs.icon, None);
        assert_eq!(cs.app_id.as_deref(), Some("steam_app_730"));
        assert!(!cs.hidden);
        let iron = &v[1];
        assert_eq!(iron.artwork, None);
        assert_eq!(iron.icon.as_deref(), Some("org.blueak.iron"));
        assert_eq!(iron.meta, "");
        let sc = &v[2];
        assert!(sc.is_game());
        assert_eq!(sc.app_id, None); // shortcuts have no profile identity
        assert!(v[3].hidden);
    }

    #[test]
    fn parse_tolerates_short_and_blank_rows() {
        assert_eq!(parse_catalog("").len(), 0);
        assert_eq!(parse_catalog("\n\n").len(), 0);
        assert_eq!(parse_catalog("lone-column\n").len(), 0);
        let v = parse_catalog("app\tapp:x\tX\n");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "X");
        assert_eq!(v[0].playtime_min, 0);
        assert!(!v[0].running);
    }

    #[test]
    fn tab_filters() {
        let v = parse_catalog(ROWS);
        assert_eq!(view_items(&v, Tab::Recent, "", Sort::Recent).len(), 4);
        assert_eq!(view_items(&v, Tab::All, "", Sort::Recent).len(), 4);
        assert_eq!(view_items(&v, Tab::Games, "", Sort::Recent).len(), 2);
        assert_eq!(view_items(&v, Tab::Apps, "", Sort::Recent).len(), 2);
        let favs = view_items(&v, Tab::Favourites, "", Sort::Recent);
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].id, "steam:730");
    }

    #[test]
    fn tab_cycle_and_ids() {
        assert_eq!(Tab::Recent.next(), Tab::All);
        assert_eq!(Tab::Favourites.next(), Tab::Recent);
        assert_eq!(Tab::Recent.prev(), Tab::Favourites);
        assert_eq!(Tab::from_id("apps"), Some(Tab::Apps));
        assert_eq!(Tab::from_id("nope"), None);
    }

    #[test]
    fn search_filters_within_tab_case_insensitive() {
        let v = parse_catalog(ROWS);
        let hits = view_items(&v, Tab::All, "iron", Sort::Recent);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Iron");
        // "firefox" is a game (shortcut): no hit in Apps.
        assert_eq!(view_items(&v, Tab::Apps, "FIREFOX", Sort::Recent).len(), 0);
        assert_eq!(view_items(&v, Tab::Games, "fire", Sort::Recent).len(), 1);
        // Blank search is no filter.
        assert_eq!(view_items(&v, Tab::All, "  ", Sort::Recent).len(), 4);
    }

    #[test]
    fn sort_orders() {
        let v = parse_catalog(ROWS);
        let az = view_items(&v, Tab::All, "", Sort::Az);
        let names: Vec<&str> = az.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Counter-Strike 2", "Firefox (BoilR)", "Iron", "Secret"]);
        let played = view_items(&v, Tab::All, "", Sort::MostPlayed);
        assert_eq!(played[0].id, "steam:730");
        assert_eq!(played[1].id, "shortcut:42");
        // Recent keeps the server's order untouched.
        let recent = view_items(&v, Tab::All, "", Sort::Recent);
        assert_eq!(recent[0].id, "steam:730");
        assert_eq!(recent[3].id, "app:secret");
    }

    #[test]
    fn sort_cycle_and_defaults() {
        assert_eq!(Sort::Recent.next(), Sort::Az);
        assert_eq!(Sort::Az.next(), Sort::MostPlayed);
        assert_eq!(Sort::MostPlayed.next(), Sort::Recent);
        assert_eq!(Sort::default_for(Tab::All), Sort::Az);
        assert_eq!(Sort::default_for(Tab::Recent), Sort::Recent);
        assert_eq!(Sort::from_id("played"), Some(Sort::MostPlayed));
    }

    #[test]
    fn column_and_page_math() {
        assert_eq!(column_count(1160, 148, 12), 7);
        assert_eq!(column_count(148, 148, 12), 1);
        assert_eq!(column_count(0, 148, 12), 1);
        assert_eq!(column_count(100, 0, 12), 1);
        assert_eq!(rows_per_page(600, 252, 12), 2);
        assert_eq!(rows_per_page(252, 252, 12), 1);
    }

    #[test]
    fn movement_clamps_and_never_wraps() {
        // 10 items, 4 cols: rows of 4, 4, 2.
        assert_eq!(move_index(0, 10, 4, 1, 0), 1);
        assert_eq!(move_index(3, 10, 4, 1, 0), 3); // right edge clamps
        assert_eq!(move_index(4, 10, 4, -1, 0), 4); // left edge clamps
        assert_eq!(move_index(9, 10, 4, 1, 0), 9); // short last row right edge
        assert_eq!(move_index(8, 10, 4, -1, 0), 8);
        assert_eq!(move_index(0, 10, 4, 0, 1), 4);
        assert_eq!(move_index(1, 10, 4, 0, 1), 5);
        assert_eq!(move_index(5, 10, 4, 0, 1), 9);
        // Column 3 has no cell in the last row: land on last item.
        assert_eq!(move_index(7, 10, 4, 0, 1), 9);
        // Already in the last row: Down stays.
        assert_eq!(move_index(8, 10, 4, 0, 1), 8);
        assert_eq!(move_index(9, 10, 4, 0, 1), 9);
        // Up clamps at the top row, keeping the column.
        assert_eq!(move_index(2, 10, 4, 0, -1), 2);
        assert_eq!(move_index(6, 10, 4, 0, -1), 2);
        // Page moves are just bigger dy steps.
        assert_eq!(move_index(0, 10, 4, 0, 2), 8);
        assert_eq!(move_index(0, 0, 4, 1, 0), 0);
        assert_eq!(move_index(0, 10, 0, 0, 1), 1); // cols floored to 1
    }

    #[test]
    fn ensure_visible_math() {
        // Already visible: no movement.
        assert_eq!(ensure_visible(300.0, 100.0, 250.0, 400.0), 250.0);
        // Below the fold: scroll just enough to show the bottom.
        assert_eq!(ensure_visible(700.0, 100.0, 250.0, 400.0), 400.0);
        // Above the viewport: align tops.
        assert_eq!(ensure_visible(100.0, 100.0, 250.0, 400.0), 100.0);
        // Exactly at the bottom edge counts as visible.
        assert_eq!(ensure_visible(550.0, 100.0, 250.0, 400.0), 250.0);
        // Taller than the viewport: align top.
        assert_eq!(ensure_visible(500.0, 900.0, 250.0, 400.0), 500.0);
        // First tile from scroll 0: no movement.
        assert_eq!(ensure_visible(0.0, 252.0, 0.0, 600.0), 0.0);
    }
}
