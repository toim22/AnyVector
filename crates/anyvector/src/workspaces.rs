//! Workspaces (Window ▸ Workspace, Tools ▸ Options ▸ Workspaces): the built-in layouts, the
//! user's own workspaces and workspace files (*.cdws).
//!
//! A workspace holds the toolbars (and how the user arranged them, `crate::customize`), the
//! dockers, the menu bar and the shortcut keys. Each workspace keeps the layout it had when the
//! user left it, so switching back restores it.

use std::collections::BTreeSet;
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

use crate::app::AnyVectorApp;
use crate::dialogs::options::WORKSPACES;
use crate::dockers::DockerId;
use crate::settings::{ButtonSize, MenuBarMode, Settings};

/// What a workspace holds: the toolbars, the dockers, the menu bar and the shortcut keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub show_menu_bar: bool,
    pub menu_bar_mode: MenuBarMode,
    pub show_standard: bool,
    pub show_property_bar: bool,
    pub show_toolbox: bool,
    pub show_status_bar: bool,
    pub extra_toolbars: Vec<String>,
    pub button_size: ButtonSize,
    pub lock_toolbars: bool,
    pub open_dockers: Vec<String>,
    pub docker_width: f32,
    /// Where the dockers sit (#144); empty in workspaces saved before 0.6.1, which then put
    /// `open_dockers` in one group on the right.
    pub docker_layout: crate::dockers::DockerLayout,
    #[serde(deserialize_with = "crate::customize::current_shortcuts")]
    pub shortcuts: Vec<(String, String)>,
    /// Toolbox items shown or hidden with Quick Customize.
    #[serde(deserialize_with = "crate::customize::current_toolbox")]
    pub toolbox_items: Vec<(String, bool)>,
    /// The command bars as the user arranged them, and the bars the user made.
    pub bar_layouts: Vec<crate::customize::BarLayout>,
}

impl Default for Layout {
    fn default() -> Layout {
        let mut l = Layout::of(&Settings::default());
        l.open_dockers.clear();
        l.docker_layout = Default::default();
        l
    }
}

impl Layout {
    /// The layout the settings hold now.
    pub fn of(s: &Settings) -> Layout {
        Layout {
            show_menu_bar: s.show_menu_bar,
            menu_bar_mode: s.menu_bar_mode,
            show_standard: s.show_standard,
            show_property_bar: s.show_property_bar,
            show_toolbox: s.show_toolbox,
            show_status_bar: s.show_status_bar,
            extra_toolbars: s.extra_toolbars.clone(),
            button_size: s.button_size,
            lock_toolbars: s.lock_toolbars,
            open_dockers: s.open_dockers.clone(),
            docker_width: s.docker_width,
            docker_layout: s.docker_layout.clone(),
            shortcuts: s.shortcuts.clone(),
            toolbox_items: s.toolbox_items.clone(),
            bar_layouts: s.bar_layouts.clone(),
        }
    }

    /// Puts the layout into the settings.
    /// The arrangement of the dockers: `docker_layout`, or the open dockers in one group on the
    /// right for a workspace saved before 0.6.1.
    pub fn dockers(&self) -> crate::dockers::DockerLayout {
        crate::dockers::layout::effective(&self.docker_layout, &self.open_dockers, self.docker_width)
    }

    pub fn put(&self, s: &mut Settings) {
        s.show_menu_bar = self.show_menu_bar;
        s.menu_bar_mode = self.menu_bar_mode;
        s.show_standard = self.show_standard;
        s.show_property_bar = self.show_property_bar;
        s.show_toolbox = self.show_toolbox;
        s.show_status_bar = self.show_status_bar;
        s.extra_toolbars = self.extra_toolbars.clone();
        s.button_size = self.button_size;
        s.lock_toolbars = self.lock_toolbars;
        s.open_dockers = self.open_dockers.clone();
        s.docker_width = self.docker_width;
        s.docker_layout = self.docker_layout.clone();
        s.shortcuts = self.shortcuts.clone();
        s.toolbox_items = self.toolbox_items.clone();
        s.bar_layouts = self.bar_layouts.clone();
    }
}

/// A workspace the user made (New, Duplicate or Import).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Custom {
    pub name: String,
    /// The workspace it was based on.
    pub base: String,
    pub description: String,
}

/// The name shown in the lists.
pub fn display(name: &str) -> &str {
    match name {
        "Adobe Illustrator" => "Adobe® Illustrator®",
        n => n,
    }
}

/// What the built-in workspaces are for (Options ▸ Workspaces ▸ Description).
fn builtin_description(name: &str) -> &'static str {
    match name {
        "Lite" => "The Lite workspace is ideal for new users who are getting started. Its clean look invites you to explore AnyVector in a friendly environment.",
        "Default" => "The Default workspace places tools and controls where they are easy to find. It suits users who know other vector graphics software as well as long-time users.",
        "Touch" => "Optimized for touch-enabled devices, the Touch workspace is ideal for field work and sketching. Work with touch, a dial or a stylus, without a mouse or keyboard.",
        "Illustration" => "The Illustration workspace is ideal for an intuitive and efficient workflow when you create book covers, magazine ads, storyboards and other illustrations.",
        "Page Layout" => "The Page Layout workspace is optimized for arranging graphics and text into layouts for business cards, branding, product packaging and multipage documents such as brochures and newsletters.",
        "Adobe Illustrator" => "This workspace has the look and feel of Adobe® Illustrator®, helping Illustrator users to get started quickly with AnyVector.",
        _ => "",
    }
}

/// Every workspace: the built-in ones (alphabetical, as in the lists) and then the user's.
pub fn names(s: &Settings) -> Vec<String> {
    let mut v: Vec<&str> = WORKSPACES.iter().map(|(n, _)| *n).collect();
    v.sort_by_key(|n| display(n).to_lowercase());
    let mut out: Vec<String> = v.into_iter().map(String::from).collect();
    out.extend(s.custom_workspaces.iter().map(|c| c.name.clone()));
    out
}

pub fn is_custom(s: &Settings, name: &str) -> bool {
    s.custom_workspaces.iter().any(|c| c.name == name)
}

pub fn exists(s: &Settings, name: &str) -> bool {
    let n = name.trim().to_lowercase();
    names(s).iter().any(|w| w.to_lowercase() == n || display(w).to_lowercase() == n)
}

pub fn description(s: &Settings, name: &str) -> String {
    match s.custom_workspaces.iter().find(|c| c.name == name) {
        Some(c) => c.description.clone(),
        None => builtin_description(name).to_string(),
    }
}

/// The workspace `Cmd::Workspace(i)` stands for: the built-in ones in menu order, then the user's.
pub fn by_index(s: &Settings, i: usize) -> Option<String> {
    match WORKSPACES.get(i) {
        Some((n, _)) => Some(n.to_string()),
        None => s.custom_workspaces.get(i - WORKSPACES.len()).map(|c| c.name.clone()),
    }
}

pub fn index_of(s: &Settings, name: &str) -> Option<u8> {
    if let Some(i) = WORKSPACES.iter().position(|(n, _)| *n == name) {
        return Some(i as u8);
    }
    s.custom_workspaces.iter().position(|c| c.name == name).map(|k| (WORKSPACES.len() + k) as u8)
}

/// The layout a built-in workspace starts with.
pub fn preset(name: &str) -> Layout {
    let mut l = Layout::default();
    let dk = |d: &[DockerId]| d.iter().map(|d| format!("{d:?}")).collect::<Vec<_>>();
    match name {
        "Lite" => l.open_dockers = dk(&[DockerId::Properties]),
        "Touch" => l.button_size = ButtonSize::Large,
        "Illustration" | "Adobe Illustrator" => l.open_dockers = dk(&[DockerId::Objects, DockerId::Properties]),
        "Page Layout" => l.open_dockers = dk(&[DockerId::Pages, DockerId::Properties]),
        _ => {}
    }
    l
}

/// The layout on screen now.
pub fn capture(app: &mut AnyVectorApp) -> Layout {
    app.dockers.save(&mut app.settings);
    Layout::of(&app.settings)
}

/// The layout a workspace has: the screen for the current one, else the one it had last.
pub fn layout_of(app: &mut AnyVectorApp, name: &str) -> Layout {
    if app.settings.workspace == name {
        return capture(app);
    }
    if let Some(l) = app.settings.workspace_layouts.get(name) {
        return l.clone();
    }
    match app.settings.custom_workspaces.iter().find(|c| c.name == name) {
        Some(c) => preset(&c.base),
        None => preset(name),
    }
}

/// Shows a layout: the toolbars, the dockers and the shortcut keys.
pub fn apply(app: &mut AnyVectorApp, l: &Layout) {
    l.put(&mut app.settings);
    app.dockers.load(&app.settings);
}

/// Makes `name` the current workspace. The workspace left keeps its layout for later, unless
/// it is gone (deleted).
pub fn switch(app: &mut AnyVectorApp, name: &str) {
    let cur = app.settings.workspace.clone();
    if cur != name && names(&app.settings).contains(&cur) {
        let now = capture(app);
        app.settings.workspace_layouts.insert(cur, now);
    }
    let l = layout_of(app, name);
    app.settings.workspace = name.to_string();
    apply(app, &l);
    app.flash(format!("Workspace: {}", display(name)));
}

/// Window ▸ Workspace ▸ New / Options ▸ Workspaces ▸ Duplicate: a workspace of the user's,
/// starting with the layout of `base`.
pub fn create(app: &mut AnyVectorApp, name: &str, base: &str, description: &str, set_current: bool) {
    let name = name.trim().to_string();
    if name.is_empty() || exists(&app.settings, &name) {
        return;
    }
    let l = layout_of(app, base);
    app.settings.custom_workspaces.push(Custom { name: name.clone(), base: base.to_string(), description: description.trim().to_string() });
    app.settings.workspace_layouts.insert(name.clone(), l);
    if set_current {
        switch(app, &name);
    }
    app.settings.save();
}

/// Window ▸ Workspace ▸ Delete: removes one of the user's workspaces. Deleting the current one
/// makes Default the current workspace.
pub fn delete(app: &mut AnyVectorApp, name: &str) {
    if !is_custom(&app.settings, name) {
        return;
    }
    app.settings.custom_workspaces.retain(|c| c.name != name);
    app.settings.workspace_layouts.remove(name);
    if app.settings.workspace == name {
        switch(app, "Default");
    }
    app.settings.save();
}

/// Options ▸ Cancel: workspace changes made in the dialog are kept (they took effect at once).
pub fn keep_on_cancel(backup: &mut Settings, live: &Settings) {
    if backup.workspace == live.workspace && backup.custom_workspaces == live.custom_workspaces {
        return;
    }
    backup.workspace = live.workspace.clone();
    backup.custom_workspaces = live.custom_workspaces.clone();
    backup.workspace_layouts = live.workspace_layouts.clone();
    Layout::of(live).put(backup);
}

// ------------------------------------------------------------------------------------------
// Elements (Export and Import Workspace)
// ------------------------------------------------------------------------------------------

/// A group of elements in the Export and Import trees; a group without items is one element.
#[derive(Clone, Debug)]
pub struct Group {
    pub key: String,
    pub label: String,
    pub items: Vec<(String, String)>,
}

/// The elements of a layout: dockers, toolbars, menus and shortcut keys.
pub fn elements(l: &Layout) -> Vec<Group> {
    let dockers = l.dockers().dockers().map(|d| (format!("docker:{d:?}"), crate::dockers::title(d))).collect();
    let mut bars = vec![
        ("bar:standard".to_string(), "Standard".to_string()),
        ("bar:property".to_string(), "Property Bar".to_string()),
        ("bar:toolbox".to_string(), "Toolbox".to_string()),
        ("bar:status".to_string(), "Status Bar".to_string()),
    ];
    bars.extend(l.extra_toolbars.iter().map(|t| (format!("bar:x:{t}"), t.clone())));
    bars.extend(crate::customize::custom_bars_of(&l.bar_layouts).map(|b| (format!("bar:c:{}", b.bar), b.name.clone())));
    vec![
        Group { key: "dockers".into(), label: "Dockers".into(), items: dockers },
        Group { key: "toolbars".into(), label: "Toolbars".into(), items: bars },
        Group { key: "menus".into(), label: "Menus".into(), items: vec![("menu:bar".into(), "Menu Bar".into())] },
        Group { key: "keys".into(), label: "Shortcut Keys".into(), items: vec![] },
    ]
}

/// The element keys of every group (the group key for a group without items).
pub fn all_keys(groups: &[Group]) -> BTreeSet<String> {
    let mut k = BTreeSet::new();
    for g in groups {
        k.insert(g.key.clone());
        k.extend(g.items.iter().map(|(i, _)| i.clone()));
    }
    k
}

/// Copies the chosen elements of `from` into `into`.
pub fn merge(into: &mut Layout, from: &Layout, keys: &BTreeSet<String>) {
    // the chosen dockers come as they were arranged (where they sat, their groups and order)
    if keys.contains("dockers") {
        let mut docks = from.dockers();
        docks.retain(|d| keys.contains(&format!("docker:{d:?}")));
        into.open_dockers = crate::dockers::layout::names_of(docks.dockers());
        into.docker_width = docks.right_width;
        into.docker_layout = docks;
    }
    let mut any_bar = false;
    for (k, on, to) in [
        ("bar:standard", from.show_standard, &mut into.show_standard),
        ("bar:property", from.show_property_bar, &mut into.show_property_bar),
        ("bar:toolbox", from.show_toolbox, &mut into.show_toolbox),
        ("bar:status", from.show_status_bar, &mut into.show_status_bar),
    ] {
        if keys.contains(k) {
            *to = on;
            any_bar = true;
        }
    }
    for t in &from.extra_toolbars {
        if keys.contains(&format!("bar:x:{t}")) {
            any_bar = true;
            if !into.extra_toolbars.contains(t) {
                into.extra_toolbars.push(t.clone());
            }
        }
    }
    // the chosen bars come as they were arranged; the bars the user made come along
    let chosen = |b: &crate::customize::BarLayout| crate::customize::element_of(b).is_some_and(|k| keys.contains(&k));
    for b in from.bar_layouts.iter().filter(|b| chosen(b)) {
        any_bar = true;
        into.bar_layouts.retain(|x| x.bar != b.bar);
        into.bar_layouts.push(b.clone());
    }
    if keys.contains("bar:toolbox") {
        into.toolbox_items = from.toolbox_items.clone();
    }
    if any_bar {
        into.button_size = from.button_size;
        into.lock_toolbars = from.lock_toolbars;
    }
    if keys.contains("menu:bar") {
        into.show_menu_bar = from.show_menu_bar;
        into.menu_bar_mode = from.menu_bar_mode;
    }
    if keys.contains("keys") {
        into.shortcuts = from.shortcuts.clone();
    }
}

// ------------------------------------------------------------------------------------------
// Workspace files
// ------------------------------------------------------------------------------------------

/// The content of a workspace file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceFile {
    pub name: String,
    pub description: String,
    /// The element keys the file holds.
    pub elements: Vec<String>,
    pub layout: Layout,
}

const CONTENT: &str = "content/workspace.json";

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Writes a workspace file: a package with the title and description, and the layout.
pub fn write_file(path: &std::path::Path, f: &WorkspaceFile) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(file);
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n   <dc:title>{}</dc:title>\n   <dc:description>{}</dc:description>\n   <dc:creator>AnyVector {}</dc:creator>\n  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n",
        xml_escape(&f.name),
        xml_escape(&f.description),
        vector_core::APP_VERSION
    );
    let body = serde_json::to_vec_pretty(f).map_err(|e| e.to_string())?;
    let parts: [(&str, &[u8], zip::write::SimpleFileOptions); 3] = [("mimetype", b"application/x-vector-workspace", stored), ("META-INF/metadata.xml", meta.as_bytes(), deflated), (CONTENT, &body, deflated)];
    for (name, data, opts) in parts {
        z.start_file(name, opts).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Reads a workspace file written by AnyVector.
pub fn read_file(path: &std::path::Path) -> Result<WorkspaceFile, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|_| "The file is not a workspace file.".to_string())?;
    let mut s = String::new();
    match z.by_name(CONTENT) {
        Ok(mut e) => {
            e.read_to_string(&mut s).map_err(|e| e.to_string())?;
        }
        Err(_) => return Err("This workspace was not made with AnyVector, so its elements cannot be read.".into()),
    }
    serde_json::from_str(&s).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_round_trip() {
        let dir = std::env::temp_dir().join(format!("vector_ws_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("Mine.cdws");
        let mut l = preset("Page Layout");
        l.shortcuts = vec![("Cmd".into(), "Ctrl+K".into())];
        let f = WorkspaceFile { name: "Mine & yours".into(), description: "A <test>".into(), elements: all_keys(&elements(&l)).into_iter().collect(), layout: l.clone() };
        write_file(&p, &f).unwrap();
        let g = read_file(&p).unwrap();
        assert_eq!(g.name, f.name);
        assert_eq!(g.layout, l);
        assert_eq!(g.elements, f.elements);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_chosen_elements() {
        let mut into = preset("Default");
        let mut from = preset("Page Layout");
        from.show_toolbox = false;
        from.extra_toolbars = vec!["Text".into()];
        from.shortcuts = vec![("A".into(), "B".into())];
        let keys: BTreeSet<String> = ["dockers", "docker:Pages", "toolbars", "bar:toolbox", "bar:x:Text"].iter().map(|s| s.to_string()).collect();
        merge(&mut into, &from, &keys);
        assert_eq!(into.open_dockers, vec!["Pages".to_string()]);
        assert!(!into.show_toolbox);
        assert_eq!(into.extra_toolbars, vec!["Text".to_string()]);
        assert!(into.shortcuts.is_empty());
    }

    #[test]
    fn arranged_bars_belong_to_the_workspace_and_travel_with_it() {
        use crate::customize as cz;
        let mut from = preset("Default");
        let mut s = Settings::default();
        let std_key = crate::ui::bar_named("Standard").unwrap().1.id;
        cz::insert(&mut s, std_key, 0, "");
        let mine = cz::new_bar(&mut s, "Mine");
        s.toolbox_items = vec![("12345678".into(), false)];
        from.bar_layouts = s.bar_layouts.clone();
        from.toolbox_items = s.toolbox_items.clone();
        // Layout::of / put carry them
        let mut t = Settings::default();
        Layout::of(&s).put(&mut t);
        assert_eq!(t.bar_layouts, s.bar_layouts);
        assert_eq!(t.toolbox_items, s.toolbox_items);
        // exported and imported: each bar is an element of its own
        let keys = all_keys(&elements(&from));
        assert!(keys.contains(&format!("bar:c:{mine}")), "{keys:?}");
        let mut into = preset("Default");
        let chosen: BTreeSet<String> = ["toolbars", "bar:standard", "bar:toolbox"].iter().map(|s| s.to_string()).collect();
        merge(&mut into, &from, &chosen);
        assert!(into.bar_layouts.iter().any(|b| b.bar == std_key));
        assert!(!into.bar_layouts.iter().any(|b| b.bar == mine), "a bar that was not chosen came along");
        assert_eq!(into.toolbox_items, from.toolbox_items);
        let chosen: BTreeSet<String> = [format!("bar:c:{mine}")].into_iter().collect();
        merge(&mut into, &from, &chosen);
        assert!(into.bar_layouts.iter().any(|b| b.bar == mine));
    }

    /// The command bars, the toolbox items, the shortcuts and the scripts that AnyVector 0.8.2 (0.2.1 on Linux) and
    /// older saved have the item ids of that time: read here, they name the same items.
    #[test]
    fn what_older_versions_saved_keeps_its_items() {
        use crate::commands::Cmd;
        // File ▸ New and the Bold button, by the first 8 characters of their old ids
        let old = r#"{"bar_layouts": [{"bar": "custom:1", "name": "Mine", "items": ["fa65d0c1-0000-0000-0000-000000000000", "", "vector:send-to-cutter", "any_grp_begin"]}],
            "toolbox_items": [["fa65d0c1", false], ["12345678", true]],
            "shortcuts": [["{\"BarOption\":3153639645}", "Ctrl+B"], ["New", "Ctrl+N"]]}"#;
        let new = crate::ui::bar_named("File").unwrap().1.items[0].id;
        let bold = crate::commands::context_shortcuts(crate::commands::KeyContext::Text).iter().find(|(k, _)| *k == "Ctrl+B").unwrap().1.unwrap();
        assert!(matches!(bold, Cmd::BarOption(k) if k != 3153639645));
        assert_eq!(crate::scripting::text_to_cmd(r#"{"BarOption":3153639645}"#), Some(bold));
        let layout: Layout = serde_json::from_str(old).unwrap();
        let settings: Settings = serde_json::from_str(old).unwrap();
        for (bars, toolbox, shortcuts) in [(&layout.bar_layouts, &layout.toolbox_items, &layout.shortcuts), (&settings.bar_layouts, &settings.toolbox_items, &settings.shortcuts)] {
            assert_eq!(bars[0].bar, "custom:1");
            assert_eq!(bars[0].items.as_deref().unwrap(), [new, "", "vector:send-to-cutter", "group-begin"]);
            assert_eq!(toolbox[..], [(new.to_string(), false), ("12345678".to_string(), true)]);
            assert_eq!(shortcuts[..], [(crate::scripting::cmd_to_text(&bold), "Ctrl+B".to_string()), ("New".to_string(), "Ctrl+N".to_string())]);
        }
        // saved again and read again, nothing changes any more
        let again: Layout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
        assert_eq!(again, layout);
    }

    /// #144: a workspace keeps where its dockers sit (sides, stacked groups, floating windows),
    /// in its file too; a 0.6.0 workspace (only the open dockers) puts them in one group on the
    /// right.
    #[test]
    fn docker_layout_travels_with_the_workspace() {
        use crate::dockers::layout::Target;
        use crate::dockers::{DockerLayout, DockerSide};
        use DockerId::*;
        let mut d = DockerLayout::one_group(vec![Properties, Objects, Pages, Color], 310.0);
        d.dock(Objects, DockerSide::Left);
        let g = d.group_of(Properties).unwrap();
        d.place(&[Pages], Target::Stack { group: g, after: true });
        d.place(&[Color], Target::Float([300.0, 200.0, 280.0, 360.0]));
        d.left_width = 240.0;
        let mut l = preset("Default");
        l.open_dockers = crate::dockers::layout::names_of(d.dockers());
        l.docker_layout = d.clone();
        // Layout::of / put carry it
        let mut s = Settings::default();
        l.put(&mut s);
        assert_eq!(Layout::of(&s).docker_layout, d);
        // written to a file and read back
        let dir = std::env::temp_dir().join(format!("vector_ws_dock_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("Docks.cdws");
        let f = WorkspaceFile { name: "Docks".into(), description: String::new(), elements: all_keys(&elements(&l)).into_iter().collect(), layout: l.clone() };
        write_file(&p, &f).unwrap();
        let g = read_file(&p).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(g.layout.docker_layout, d);
        assert_eq!(g.layout, l);
        // every docker is an element of its own, wherever it sits
        assert!(f.elements.contains(&"docker:Color".to_string()) && f.elements.contains(&"docker:Objects".to_string()));
        // importing some of the dockers brings them as they were arranged
        let mut into = preset("Lite");
        let keys: BTreeSet<String> = ["dockers", "docker:Objects", "docker:Color", "docker:Properties"].iter().map(|s| s.to_string()).collect();
        merge(&mut into, &g.layout, &keys);
        let m = into.docker_layout.clone();
        assert!(!m.contains(Pages));
        assert_eq!(m.side_groups(DockerSide::Left).len(), 1);
        assert!(m.groups[m.group_of(Color).unwrap()].floating);
        assert_eq!(m.groups[m.group_of(Color).unwrap()].rect, [300.0, 200.0, 280.0, 360.0]);
        assert_eq!(into.open_dockers, crate::dockers::layout::names_of(m.dockers()));
        // no docker chosen: the dockers stay as they are
        let before = into.clone();
        merge(&mut into, &g.layout, &["menu:bar".to_string()].into_iter().collect());
        assert_eq!(into.docker_layout, before.docker_layout);
        // a workspace saved by 0.6.0
        let old: Layout = serde_json::from_str(r#"{"open_dockers":["Pages","Properties"],"docker_width":300.0}"#).unwrap();
        let d = old.dockers();
        assert_eq!(d.groups.len(), 1);
        assert_eq!(d.groups[0].dockers, vec![Pages, Properties]);
        assert!(d.groups[0].on(DockerSide::Right));
        assert_eq!(d.right_width, 300.0);
        assert_eq!(all_keys(&elements(&old)).iter().filter(|k| k.starts_with("docker:")).count(), 2);
    }

    #[test]
    fn names_are_alphabetical_then_custom() {
        let mut s = Settings::default();
        s.custom_workspaces.push(Custom { name: "Mine".into(), base: "Default".into(), description: String::new() });
        let n = names(&s);
        assert_eq!(n, vec!["Adobe Illustrator", "Default", "Illustration", "Lite", "Page Layout", "Touch", "Mine"]);
        assert_eq!(by_index(&s, 6).as_deref(), Some("Mine"));
        assert_eq!(index_of(&s, "Mine"), Some(6));
        assert!(exists(&s, "adobe® illustrator®"));
    }
}
