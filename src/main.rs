//! Hearth — console-style launcher for Niello Handheld.
//!
//! A standalone GTK4 front-end over the `tongs catalog` (see
//! catalog.rs / store.rs). Hearth owns no catalog state: rows come
//! from the CLI, mutations go back through it, focus memory lives
//! in `tongs catalog memory`, and only per-tab sort prefs are
//! Hearth-local (state.rs).
//!
//! Navigation is a designed grid controller (capture-phase key
//! controller on the window), not GTK's focus chain: selection is
//! an index into the current view, arrows move spatially by the
//! real column count, and scroll-follow (ensure the selected tile
//! is fully inside the viewport) runs after every move. Under the
//! tuned `niello-hearth` pad profile the pad sends real keys
//! (arrows / Return / Escape / F2 / Menu / Ctrl+PageUp+Down /
//! PageDown); under Generic Desktop the same keys plus standard
//! GTK focus on the header controls and tiles keep it usable.

mod catalog;
mod niri;
mod state;
mod store;

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, FlowBox,
    FlowBoxChild, HeaderBar, Image, Label, Orientation, Picture, ScrolledWindow,
    SearchEntry, ToggleButton, Window,
};

use catalog::{Item, Sort, Tab};

const APP_ID: &str = "org.blueak.hearth";

// Tile geometry. Artwork is portrait 2:3 (600x900 capsules).
const TILE_W: i32 = 148;
const TILE_H: i32 = 258;
const ART_W: i32 = 132;
const ART_H: i32 = 198;
const GRID_SPACING: u32 = 12;

const CSS: &str = "
window { background: #0C070D; color: #EDE6F2; }
headerbar { background: #0C070D; color: #EDE6F2; }
.tab-btn { border-radius: 8px; padding: 4px 12px; }
.tab-btn:checked { background: #6B3FA0; color: #FFFFFF; }
.tile { background: #1C1024; border: 3px solid transparent; border-radius: 8px; padding: 4px; }
.tile:hover { background: #241430; }
.tile.selected { border-color: #A8E000; background: #2A1738; }
.tile-name { font-size: 12px; }
.tile-meta { font-size: 10px; color: #B9A8C9; }
.gen-tile { background: #2A1738; border-radius: 8px; }
.gen-initial { font-size: 56px; font-weight: bold; color: #A8E000; }
.running-pill { background: #A8E000; color: #0C070D; border-radius: 6px; padding: 0 6px; font-size: 10px; font-weight: bold; }
.fav-star { color: #A8E000; font-size: 13px; }
.sheet-row { border-radius: 8px; padding: 8px 12px; }
.sheet-row.selected { background: #6B3FA0; color: #FFFFFF; }
.sheet-row:disabled { color: #8A779E; }
.status { color: #B9A8C9; font-size: 11px; }
";

// ── State ───────────────────────────────────────────────────────

struct State {
    items: Vec<Item>,
    view: Vec<Item>,
    tab: Tab,
    sorts: HashMap<Tab, Sort>,
    search: String,
    selection: usize,
    sel_id: Option<String>,
    syncing_tabs: bool,
}

impl State {
    fn sort(&self) -> Sort {
        state::sort_for(&self.sorts, self.tab)
    }
    fn selected_item(&self) -> Option<&Item> {
        self.view.get(self.selection)
    }
}

type Shared = Rc<RefCell<State>>;

struct Ui {
    window: ApplicationWindow,
    flow: FlowBox,
    scroll: ScrolledWindow,
    search: SearchEntry,
    tab_btns: Vec<ToggleButton>,
    sort_btn: Button,
    status: Label,
}

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        // Single instance: a second invocation re-presents.
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        build_ui(app);
    });
    app.run_with_args(&["hearth"]);
}

// ── UI construction ─────────────────────────────────────────────

fn build_ui(app: &Application) {
    let provider = CssProvider::new();
    provider.load_from_data(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let st: Shared = Rc::new(RefCell::new(State {
        items: Vec::new(),
        view: Vec::new(),
        tab: Tab::Recent,
        sorts: state::load_sorts(),
        search: String::new(),
        selection: 0,
        sel_id: None,
        syncing_tabs: false,
    }));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Hearth")
        .default_width(1200)
        .default_height(660)
        .build();

    // Header: tab strip left, search + sort + hidden right.
    let header = HeaderBar::new();
    header.set_show_title_buttons(true);
    let tab_box = GtkBox::new(Orientation::Horizontal, 4);
    let mut tab_btns: Vec<ToggleButton> = Vec::new();
    let mut first: Option<ToggleButton> = None;
    for tab in Tab::ALL_TABS {
        let b = ToggleButton::with_label(tab.label());
        b.add_css_class("tab-btn");
        if let Some(f) = &first {
            b.set_group(Some(f));
        } else {
            first = Some(b.clone());
        }
        tab_box.append(&b);
        tab_btns.push(b);
    }
    header.pack_start(&tab_box);

    let search = SearchEntry::new();
    search.set_placeholder_text(Some("Search"));
    search.set_size_request(220, -1);
    let sort_btn = Button::with_label("Sort: Recent");
    let hidden_btn = Button::with_label("Hidden");
    header.pack_end(&search);
    header.pack_end(&sort_btn);
    header.pack_end(&hidden_btn);
    window.set_titlebar(Some(&header));

    let flow = FlowBox::new();
    // Not homogeneous: homogeneous sizing keys every tile to
    // the largest child's natural size (see make_tile).
    flow.set_homogeneous(false);
    flow.set_selection_mode(gtk4::SelectionMode::None);
    flow.set_column_spacing(GRID_SPACING);
    flow.set_row_spacing(GRID_SPACING);
    flow.set_can_focus(true);
    flow.set_margin_top(10);
    flow.set_margin_bottom(10);
    flow.set_margin_start(10);
    flow.set_margin_end(10);
    let scroll = ScrolledWindow::new();
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    scroll.set_child(Some(&flow));

    let status = Label::new(None);
    status.add_css_class("status");
    status.set_xalign(0.0);
    status.set_margin_start(10);
    status.set_margin_top(4);
    status.set_margin_bottom(4);

    let root = GtkBox::new(Orientation::Vertical, 0);
    root.append(&scroll);
    root.append(&status);
    window.set_child(Some(&root));

    let ui = Rc::new(Ui {
        window: window.clone(),
        flow,
        scroll,
        search,
        tab_btns,
        sort_btn,
        status,
    });

    wire(&ui, &st, &hidden_btn);

    // Initial catalog + focus-memory restore.
    reload_catalog(&ui, &st, false);
    if let Ok(out) = store::run(&store::args_memory_get()) {
        if let Some((tab_id, id)) = store::parse_memory(&out) {
            let mut s = st.borrow_mut();
            if let Some(tab) = Tab::from_id(&tab_id) {
                s.tab = tab;
            }
            if !id.is_empty() {
                s.sel_id = Some(id);
            }
        }
    }
    rebuild(&ui, &st);

    window.present();
    let flow = ui.flow.clone();
    glib::idle_add_local_once(move || {
        flow.grab_focus();
    });
}

// ── Catalog loading / grid rebuild ──────────────────────────────

fn set_status(ui: &Rc<Ui>, msg: &str) {
    ui.status.set_text(msg);
}

fn reload_catalog(ui: &Rc<Ui>, st: &Shared, keep_status: bool) {
    match store::run(&store::args_catalog_list(false)) {
        Ok(out) => {
            st.borrow_mut().items = catalog::parse_catalog(&out);
        }
        Err(e) => {
            st.borrow_mut().items = Vec::new();
            if !keep_status {
                set_status(ui, &format!("tongs catalog list failed: {e}"));
            }
        }
    }
}

fn refresh(ui: &Rc<Ui>, st: &Shared) {
    reload_catalog(ui, st, true);
    rebuild(ui, st);
}

fn rebuild(ui: &Rc<Ui>, st: &Shared) {
    let view = {
        let s = st.borrow();
        catalog::view_items(&s.items, s.tab, &s.search, s.sort())
    };
    // Resolve the selection from the remembered id, else clamp.
    {
        let mut s = st.borrow_mut();
        s.view = view;
        if let Some(id) = &s.sel_id {
            if let Some(pos) = s.view.iter().position(|i| &i.id == id) {
                s.selection = pos;
            } else {
                s.selection = s.selection.min(s.view.len().saturating_sub(1));
            }
        } else {
            s.selection = s.selection.min(s.view.len().saturating_sub(1));
        }
        if let Some(item) = s.view.get(s.selection) {
            s.sel_id = Some(item.id.clone());
        }
    }
    // Sync tab toggles + sort label. No state borrow may be held
    // across set_active: it fires the toggled handler synchronously,
    // and that handler borrows the state.
    let (tab, sort_label) = {
        let s = st.borrow();
        (s.tab, s.sort().label())
    };
    st.borrow_mut().syncing_tabs = true;
    for (i, b) in ui.tab_btns.iter().enumerate() {
        b.set_active(Tab::ALL_TABS[i] == tab);
    }
    st.borrow_mut().syncing_tabs = false;
    ui.sort_btn.set_label(&format!("Sort: {sort_label}"));
    // Rebuild tiles.
    while let Some(child) = ui.flow.first_child() {
        ui.flow.remove(&child);
    }
    let items_snapshot: Vec<Item> = st.borrow().view.clone();
    for (idx, item) in items_snapshot.iter().enumerate() {
        ui.flow.insert(&make_tile(ui, st, item, idx), -1);
    }
    apply_selection_classes(ui, st);
    scroll_to_selection(ui, st);
}

/// The generated tile for items without artwork: the themed
/// icon (file icons pre-scaled like artwork, for the same
/// natural-size reason) or the item's initial glyph, centred
/// on the surface-colour art box.
fn gen_tile(item: &Item) -> GtkBox {
    let gen = GtkBox::new(Orientation::Vertical, 0);
    gen.add_css_class("gen-tile");
    gen.set_size_request(ART_W, ART_H);
    gen.set_halign(gtk4::Align::Center);
    gen.set_valign(gtk4::Align::Center);
    let inner: gtk4::Widget = match &item.icon {
        Some(icon) if icon.contains('/') => {
            match gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(icon, 88, 88, true) {
                // Paintable storage, not pixbuf storage —
                // same icon-sizing trap as the artwork path.
                Ok(pix) => Image::from_paintable(Some(&gtk4::gdk::Texture::for_pixbuf(&pix))).upcast(),
                Err(_) => {
                    let img = Image::from_file(icon);
                    img.set_pixel_size(88);
                    img.upcast()
                }
            }
        }
        Some(icon) => {
            let img = Image::from_icon_name(icon);
            img.set_pixel_size(88);
            img.upcast()
        }
        None => {
            let l = Label::new(Some(&item.initial()));
            l.add_css_class("gen-initial");
            l.upcast()
        }
    };
    inner.set_vexpand(true);
    inner.set_valign(gtk4::Align::Center);
    gen.append(&inner);
    gen
}

fn make_tile(ui: &Rc<Ui>, st: &Shared, item: &Item, idx: usize) -> FlowBoxChild {
    let btn = Button::new();
    btn.add_css_class("tile");
    btn.set_size_request(TILE_W, TILE_H);
    let v = GtkBox::new(Orientation::Vertical, 4);

    // Art area: artwork, else themed icon on a generated tile,
    // else a generated tile with the initial glyph.
    //
    // Artwork loads as a pixbuf PRE-SCALED to the art box: a
    // GtkPicture (or a file GtkImage) reports the image's
    // intrinsic size as its natural size, and one 1920px hero
    // image in the catalog then stretches every homogeneous
    // FlowBox line to a single full-width tile (found on the
    // device, Dec 31, 2026). A scaled pixbuf reports exactly
    // the art-box size, so tile geometry stays the design's.
    if let Some(path) = &item.artwork {
        match gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(path, ART_W, ART_H, true) {
            Ok(pix) => {
                // Display via a texture paintable on a
                // GtkPicture: GtkImage's pixbuf storage is
                // icon-sized by GTK (an inherited ~16-32px
                // icon size), which shrank full capsules to
                // thumbnails on the device. A texture's
                // intrinsic size IS the scaled pixbuf size,
                // and the Picture fills its allocation with
                // it — no icon semantics, no intrinsic-size
                // blowup.
                let tex = gtk4::gdk::Texture::for_pixbuf(&pix);
                let pic = Picture::for_paintable(&tex);
                pic.set_size_request(ART_W, ART_H);
                pic.set_halign(gtk4::Align::Center);
                v.append(&pic);
            }
            Err(_) => v.append(&gen_tile(item)),
        }
    } else {
        v.append(&gen_tile(item));
    }

    // Name row: name + favourite star.
    let name_row = GtkBox::new(Orientation::Horizontal, 4);
    let name = Label::new(Some(&item.name));
    name.add_css_class("tile-name");
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name_row.append(&name);
    if item.fav {
        let star = Label::new(Some("★"));
        star.add_css_class("fav-star");
        name_row.append(&star);
    }
    v.append(&name_row);

    // Meta row: meta text + Running pill.
    let meta_row = GtkBox::new(Orientation::Horizontal, 4);
    let meta = Label::new(Some(&item.meta));
    meta.add_css_class("tile-meta");
    meta.set_xalign(0.0);
    meta.set_hexpand(true);
    meta.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    meta_row.append(&meta);
    if item.running {
        let pill = Label::new(Some("Running"));
        pill.add_css_class("running-pill");
        meta_row.append(&pill);
    }
    v.append(&meta_row);

    btn.set_child(Some(&v));
    {
        let ui = ui.clone();
        let st = st.clone();
        btn.connect_clicked(move |_| {
            let already = {
                let s = st.borrow();
                s.selection == idx
            };
            if already {
                launch_selected(&ui, &st);
            } else {
                set_selection(&ui, &st, idx, true);
            }
        });
    }
    let child = FlowBoxChild::new();
    child.set_child(Some(&btn));
    child.set_can_focus(false);
    child
}

fn apply_selection_classes(ui: &Rc<Ui>, st: &Shared) {
    let sel = st.borrow().selection;
    let mut i = 0usize;
    let mut child = ui.flow.first_child();
    while let Some(c) = child {
        if let Some(btn) = c
            .downcast_ref::<FlowBoxChild>()
            .and_then(|fc| fc.child())
            .and_then(|w| w.downcast::<Button>().ok())
        {
            if i == sel {
                btn.add_css_class("selected");
            } else {
                btn.remove_css_class("selected");
            }
        }
        child = c.next_sibling();
        i += 1;
    }
}

// ── Selection, scroll-follow, memory ────────────────────────────

fn columns(ui: &Rc<Ui>) -> usize {
    let w = ui.flow.width();
    catalog::column_count(if w > 0 { w } else { 1160 }, TILE_W, GRID_SPACING as i32)
}

fn set_selection(ui: &Rc<Ui>, st: &Shared, idx: usize, persist: bool) {
    {
        let mut s = st.borrow_mut();
        if s.view.is_empty() {
            return;
        }
        s.selection = idx.min(s.view.len() - 1);
        s.sel_id = s.view.get(s.selection).map(|i| i.id.clone());
    }
    apply_selection_classes(ui, st);
    scroll_to_selection(ui, st);
    if persist {
        persist_memory(st);
    }
}

fn move_selection(ui: &Rc<Ui>, st: &Shared, dx: i32, dy: usize, up: bool) {
    let (cur, len) = {
        let s = st.borrow();
        (s.selection, s.view.len())
    };
    if len == 0 {
        return;
    }
    let cols = columns(ui);
    let next = if dx != 0 {
        catalog::move_index(cur, len, cols, dx, 0)
    } else if up {
        catalog::move_index(cur, len, cols, 0, -(dy as i32))
    } else {
        catalog::move_index(cur, len, cols, 0, dy as i32)
    };
    if next != cur {
        set_selection(ui, st, next, true);
    }
}

fn page_move(ui: &Rc<Ui>, st: &Shared, up: bool) {
    let page = ui.scroll.vadjustment().page_size() as i32;
    let rows = catalog::rows_per_page(if page > 0 { page } else { 560 }, TILE_H, GRID_SPACING as i32);
    move_selection(ui, st, 0, rows, up);
}

/// Scroll-follow: after a selection move, bring the selected tile
/// fully inside the viewport. Deferred to idle so allocations are
/// real when we measure.
fn scroll_to_selection(ui: &Rc<Ui>, st: &Shared) {
    let idx = st.borrow().selection;
    let ui = ui.clone();
    glib::idle_add_local_once(move || {
        let Some(child) = ui.flow.child_at_index(idx as i32) else {
            return;
        };
        let adj = ui.scroll.vadjustment();
        let page = adj.page_size();
        if page <= 0.0 {
            return;
        }
        let (x, y) = child
            .translate_coordinates(&ui.flow, 0.0, 0.0)
            .unwrap_or((0.0, 0.0));
        let _ = x;
        let top = y + ui.flow.margin_top() as f64;
        let target = catalog::ensure_visible(top, child.height() as f64, adj.value(), page);
        let max = (adj.upper() - page).max(0.0);
        adj.set_value(target.clamp(0.0, max));
    });
}

fn persist_memory(st: &Shared) {
    let (tab, id) = {
        let s = st.borrow();
        match s.selected_item() {
            Some(item) => (s.tab.id().to_string(), item.id.clone()),
            None => return,
        }
    };
    let _ = store::run(&store::args_memory_set(&tab, &id));
}

fn set_tab(ui: &Rc<Ui>, st: &Shared, tab: Tab) {
    {
        let mut s = st.borrow_mut();
        if s.tab == tab {
            return;
        }
        s.tab = tab;
        s.selection = 0;
        // Keep sel_id: rebuild resolves it if the item is in this
        // tab, else selection clamps to the first tile.
    }
    rebuild(ui, st);
    persist_memory(st);
}

fn launch_selected(ui: &Rc<Ui>, st: &Shared) {
    let item = {
        let s = st.borrow();
        s.selected_item().cloned()
    };
    let Some(item) = item else { return };
    persist_memory(st);
    match store::run(&store::args_catalog_launch(&item.id)) {
        Ok(_) => set_status(ui, &format!("Launched {}", item.name)),
        Err(e) => set_status(ui, &format!("Launch failed: {e}")),
    }
    // Running state lags the launch; refresh shortly after.
    let ui2 = ui.clone();
    let st2 = st.clone();
    glib::timeout_add_local_once(Duration::from_millis(1500), move || {
        refresh(&ui2, &st2);
    });
}

// ── Wiring ──────────────────────────────────────────────────────

fn wire(ui: &Rc<Ui>, st: &Shared, hidden_btn: &Button) {
    // Tab strip.
    for (i, b) in ui.tab_btns.iter().enumerate() {
        let ui = ui.clone();
        let st = st.clone();
        b.connect_toggled(move |btn| {
            if st.borrow().syncing_tabs || !btn.is_active() {
                return;
            }
            set_tab(&ui, &st, Tab::ALL_TABS[i]);
        });
    }
    // Sort cycler.
    {
        let ui = ui.clone();
        let st = st.clone();
        let sort_btn = ui.sort_btn.clone();
        sort_btn.connect_clicked(move |_| {
            {
                let mut s = st.borrow_mut();
                let next = s.sort().next();
                let tab = s.tab;
                s.sorts.insert(tab, next);
                state::save_sorts(&s.sorts);
            }
            rebuild(&ui, &st);
        });
    }
    // Search: typing filters the current tab live.
    {
        let ui = ui.clone();
        let st = st.clone();
        let search = ui.search.clone();
        search.connect_search_changed(move |e| {
            st.borrow_mut().search = e.text().to_string();
            rebuild(&ui, &st);
        });
    }
    // Hidden management view.
    {
        let ui = ui.clone();
        let st = st.clone();
        hidden_btn.connect_clicked(move |_| open_hidden_view(&ui, &st));
    }
    // The grid key controller.
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let ui = ui.clone();
        let st = st.clone();
        keys.connect_key_pressed(move |_, key, _, modifier| {
            let ctrl = modifier.contains(gdk::ModifierType::CONTROL_MASK);
            // Tab switching works even from the search entry.
            if ctrl && key == gdk::Key::Page_Down {
                let t = st.borrow().tab.next();
                set_tab(&ui, &st, t);
                return glib::Propagation::Stop;
            }
            if ctrl && key == gdk::Key::Page_Up {
                let t = st.borrow().tab.prev();
                set_tab(&ui, &st, t);
                return glib::Propagation::Stop;
            }
            if ui.search.has_focus() {
                if key == gdk::Key::Escape {
                    ui.flow.grab_focus();
                    return glib::Propagation::Stop;
                }
                // Everything else belongs to the entry (typing,
                // cursor keys); the OSK follows entry focus via
                // Tongs' imbridge on its own.
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Up => move_selection(&ui, &st, 0, 1, true),
                gdk::Key::Down => move_selection(&ui, &st, 0, 1, false),
                gdk::Key::Left => move_selection(&ui, &st, -1, 0, false),
                gdk::Key::Right => move_selection(&ui, &st, 1, 0, false),
                gdk::Key::Page_Down => page_move(&ui, &st, false),
                gdk::Key::Page_Up => page_move(&ui, &st, true),
                gdk::Key::Return | gdk::Key::KP_Enter => launch_selected(&ui, &st),
                gdk::Key::F2 => {
                    ui.search.grab_focus();
                    ui.search.select_region(0, -1);
                }
                gdk::Key::Menu => open_action_sheet(&ui, &st),
                gdk::Key::Escape => {
                    // Top level: hand focus back to the previous
                    // window; Hearth stays resident. Without niri
                    // the key is simply unhandled.
                    if !niri::action(&["focus-window-previous"]) {
                        return glib::Propagation::Proceed;
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    ui.window.add_controller(keys);
}

// ── Menu dialogs (action sheet, pickers, hidden view) ───────────

/// A menu entry's action receives the dialog window so it can
/// close it (or leave it open) when it completes.
type MenuAction = Rc<dyn Fn(&Window)>;

struct MenuEntry {
    label: String,
    sensitive: bool,
    action: Option<MenuAction>,
}

impl MenuEntry {
    fn item(label: impl Into<String>, action: MenuAction) -> MenuEntry {
        MenuEntry {
            label: label.into(),
            sensitive: true,
            action: Some(action),
        }
    }
    fn header(label: impl Into<String>) -> MenuEntry {
        MenuEntry {
            label: label.into(),
            sensitive: false,
            action: None,
        }
    }
}

/// A pad-safe menu dialog: a vertical list of full-width buttons
/// driven by Up/Down + Return + Escape (capture-phase controller),
/// and equally clickable / focusable for mouse and Generic Desktop
/// keyboard use.
fn show_menu(parent: &ApplicationWindow, title: &str, entries: Vec<MenuEntry>) {
    let win = Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(440)
        .build();
    let v = GtkBox::new(Orientation::Vertical, 6);
    v.set_margin_top(12);
    v.set_margin_bottom(12);
    v.set_margin_start(12);
    v.set_margin_end(12);
    let mut btns: Vec<Button> = Vec::new();
    for e in &entries {
        let b = Button::with_label(&e.label);
        b.add_css_class("sheet-row");
        b.set_halign(gtk4::Align::Fill);
        b.set_sensitive(e.sensitive);
        if let Some(action) = &e.action {
            let action = action.clone();
            let win_c = win.clone();
            b.connect_clicked(move |_| action(&win_c));
        }
        v.append(&b);
        btns.push(b);
    }
    win.set_child(Some(&v));

    let sel = Rc::new(RefCell::new(
        entries.iter().position(|e| e.sensitive).unwrap_or(0),
    ));
    let paint = {
        let btns = btns.clone();
        let sel = sel.clone();
        Rc::new(move || {
            let cur = *sel.borrow();
            for (i, b) in btns.iter().enumerate() {
                if i == cur {
                    b.add_css_class("selected");
                } else {
                    b.remove_css_class("selected");
                }
            }
        })
    };
    paint();

    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let win = win.clone();
        let btns = btns.clone();
        let sel = sel.clone();
        let sensitive: Vec<bool> = entries.iter().map(|e| e.sensitive).collect();
        let n = entries.len();
        keys.connect_key_pressed(move |_, key, _, _| {
            match key {
                gdk::Key::Escape => {
                    win.close();
                    glib::Propagation::Stop
                }
                gdk::Key::Up | gdk::Key::Down => {
                    if n == 0 {
                        return glib::Propagation::Stop;
                    }
                    let dir: i32 = if key == gdk::Key::Down { 1 } else { -1 };
                    let mut cur = *sel.borrow() as i32;
                    for _ in 0..n {
                        cur = (cur + dir).rem_euclid(n as i32);
                        if sensitive[cur as usize] {
                            break;
                        }
                    }
                    *sel.borrow_mut() = cur as usize;
                    paint();
                    btns[cur as usize].grab_focus();
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    let cur = *sel.borrow();
                    if sensitive.get(cur).copied().unwrap_or(false) {
                        btns[cur].emit_clicked();
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    win.add_controller(keys);
    win.present();
    let initial = *sel.borrow();
    if let Some(b) = btns.get(initial) {
        b.grab_focus();
    }
}

fn spawn_detached(prog: &str, args: &[&str]) {
    let _ = Command::new(prog).args(args).spawn();
}

// ── Action sheet ────────────────────────────────────────────────

fn open_action_sheet(ui: &Rc<Ui>, st: &Shared) {
    let item = {
        let s = st.borrow();
        s.selected_item().cloned()
    };
    let Some(item) = item else { return };
    let parent = ui.window.clone();
    let mut entries: Vec<MenuEntry> = Vec::new();

    // Launch.
    {
        let ui = ui.clone();
        let st = st.clone();
        entries.push(MenuEntry::item(
            format!("Launch {}", item.name),
            Rc::new(move |win: &Window| {
                win.close();
                launch_selected(&ui, &st);
            }),
        ));
    }
    // Favourite toggle.
    {
        let ui = ui.clone();
        let st = st.clone();
        let id = item.id.clone();
        let fav = !item.fav;
        entries.push(MenuEntry::item(
            if item.fav {
                "Remove from favourites"
            } else {
                "Add to favourites"
            },
            Rc::new(move |win: &Window| {
                win.close();
                match store::run(&store::args_catalog_fav(&id, fav)) {
                    Ok(_) => set_status(
                        &ui,
                        if fav {
                            "Added to favourites"
                        } else {
                            "Removed from favourites"
                        },
                    ),
                    Err(e) => set_status(&ui, &format!("Favourite failed: {e}")),
                }
                refresh(&ui, &st);
            }),
        ));
    }
    // Per-game settings deep link (games only). Hearth routes; the
    // shipped pergame panel is the editor.
    if item.is_game() {
        entries.push(MenuEntry::item(
            "Per-game settings…",
            Rc::new(move |win: &Window| {
                win.close();
                spawn_detached(
                    "noctalia",
                    &["msg", "panel-toggle", "akinus/niello-handheld:pergame"],
                );
            }),
        ));
    }
    // Pad profile section.
    match &item.app_id {
        Some(app_id) => {
            let resolution = store::run(&store::args_resolve(app_id))
                .map(|out| store::parse_resolve(&out))
                .unwrap_or_default();
            let resolved_label = resolution
                .label
                .clone()
                .or_else(|| resolution.profile.clone())
                .unwrap_or_else(|| "Generic Desktop".into());
            entries.push(MenuEntry::header(format!("Pad profile: {resolved_label}")));
            let profiles: Vec<store::Profile> = store::run(&store::args_profiles_list())
                .map(|out| store::parse_profiles(&out))
                .unwrap_or_default()
                .into_iter()
                .filter(|p| !p.internal)
                .collect();
            // Switch now picker.
            {
                let parent = parent.clone();
                let has_profiles = !profiles.is_empty();
                let profiles = profiles.clone();
                let mut e = MenuEntry::item(
                    "Switch profile now…",
                    Rc::new(move |sheet: &Window| {
                        let sheet = sheet.clone();
                        let items: Vec<MenuEntry> = profiles
                            .iter()
                            .map(|p| {
                                let name = p.name.clone();
                                let sheet = sheet.clone();
                                MenuEntry::item(
                                    format!("{}  ({})", p.label, p.name),
                                    Rc::new(move |picker: &Window| {
                                        let _ = store::run(&store::args_switch_now(&name));
                                        picker.close();
                                        sheet.close();
                                    }),
                                )
                            })
                            .collect();
                        show_menu(&parent, "Switch profile now", items);
                    }),
                );
                e.sensitive = has_profiles;
                entries.push(e);
            }
            // Associate picker.
            {
                let parent = parent.clone();
                let app_id = app_id.clone();
                let has_profiles = !profiles.is_empty();
                let profiles = profiles.clone();
                let mut e = MenuEntry::item(
                    "Associate profile…",
                    Rc::new(move |sheet: &Window| {
                        let sheet = sheet.clone();
                        let items: Vec<MenuEntry> = profiles
                            .iter()
                            .map(|p| {
                                let name = p.name.clone();
                                let app_id = app_id.clone();
                                let sheet = sheet.clone();
                                MenuEntry::item(
                                    format!("{}  ({})", p.label, p.name),
                                    Rc::new(move |picker: &Window| {
                                        let _ =
                                            store::run(&store::args_associate(&app_id, &name));
                                        picker.close();
                                        sheet.close();
                                    }),
                                )
                            })
                            .collect();
                        show_menu(&parent, "Associate profile", items);
                    }),
                );
                e.sensitive = has_profiles;
                entries.push(e);
            }
            // Create profile for this app.
            {
                let ui = ui.clone();
                let st = st.clone();
                let app_id = app_id.clone();
                entries.push(MenuEntry::item(
                    "Create profile for this app",
                    Rc::new(move |win: &Window| {
                        win.close();
                        match store::run(&store::args_create_for_app(&app_id)) {
                            Ok(msg) => set_status(&ui, msg.trim()),
                            Err(e) => {
                                set_status(&ui, &format!("Create profile failed: {e}"))
                            }
                        }
                        refresh(&ui, &st);
                    }),
                ));
            }
            // Edit in Billet.
            {
                let app_id = app_id.clone();
                match resolution.profile.clone() {
                    Some(p) => entries.push(MenuEntry::item(
                        "Edit in Billet",
                        Rc::new(move |win: &Window| {
                            win.close();
                            spawn_detached("billet", &["--app", &app_id, "--profile", &p]);
                        }),
                    )),
                    None => {
                        let mut e = MenuEntry::item("Edit in Billet", Rc::new(|_| {}));
                        e.sensitive = false;
                        entries.push(e);
                    }
                }
            }
        }
        None => {
            entries.push(MenuEntry::header(
                "Pad profile: shortcuts have no pad profile identity",
            ));
        }
    }
    // Running actions.
    if item.running {
        if let Some(app_id) = &item.app_id {
            if let Some(wid) = niri::find_window(&niri::list_windows(), app_id) {
                entries.push(MenuEntry::item(
                    "Focus window",
                    Rc::new(move |win: &Window| {
                        win.close();
                        niri::action(&["focus-window", "--id", &wid.to_string()]);
                    }),
                ));
                let ui = ui.clone();
                let st = st.clone();
                entries.push(MenuEntry::item(
                    "Close window",
                    Rc::new(move |win: &Window| {
                        win.close();
                        niri::action(&["close-window", "--id", &wid.to_string()]);
                        let ui = ui.clone();
                        let st = st.clone();
                        glib::timeout_add_local_once(Duration::from_millis(800), move || {
                            refresh(&ui, &st);
                        });
                    }),
                ));
            }
        }
    }
    // Hide (apps only).
    if item.kind == "app" {
        let ui = ui.clone();
        let st = st.clone();
        let id = item.id.clone();
        entries.push(MenuEntry::item(
            "Hide from launcher",
            Rc::new(move |win: &Window| {
                win.close();
                match store::run(&store::args_catalog_hide(&id, true)) {
                    Ok(_) => set_status(&ui, "Hidden from launcher"),
                    Err(e) => set_status(&ui, &format!("Hide failed: {e}")),
                }
                refresh(&ui, &st);
            }),
        ));
    }
    show_menu(&parent, &item.name, entries);
}

// ── Hidden apps management ──────────────────────────────────────

fn open_hidden_view(ui: &Rc<Ui>, st: &Shared) {
    let rows = store::run(&store::args_catalog_hidden())
        .map(|out| catalog::parse_catalog(&out))
        .unwrap_or_default();
    let parent = ui.window.clone();
    let mut entries: Vec<MenuEntry> = Vec::new();
    if rows.is_empty() {
        entries.push(MenuEntry::header("No hidden apps"));
    }
    for item in rows {
        let ui = ui.clone();
        let st = st.clone();
        let id = item.id.clone();
        entries.push(MenuEntry::item(
            format!("Unhide: {}", item.name),
            Rc::new(move |win: &Window| {
                win.close();
                match store::run(&store::args_catalog_hide(&id, false)) {
                    Ok(_) => set_status(&ui, "Unhidden"),
                    Err(e) => set_status(&ui, &format!("Unhide failed: {e}")),
                }
                refresh(&ui, &st);
            }),
        ));
    }
    show_menu(&parent, "Hidden apps", entries);
}
