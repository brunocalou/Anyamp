//! The skin's windows and widgets: built from the XML definitions, laid
//! out, animated, and driven by input and the player.


use super::{Command, Engine, Kind, PlayerState};
use crate::wal::{
    maki::{ObjId, Value, registry},
    xml::Node,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Layout,
    Group,
    Layer,
    Button,
    Toggle,
    NStates,
    Text,
    Slider,
    Vis,
    Status,
    AnimLayer,
    Grid,
    ProgressGrid,
    Rect,
    Gradient,
    Holder,
    EqVis,
    Edit,
    Other,
}

pub struct Container {
    pub id: String,
    pub name: String,
    pub layouts: Vec<ObjId>,
    pub current: usize,
    pub visible: bool,
    pub component: String,
    pub node: Node,
    pub built: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub from: [i32; 5],
    pub to: [i32; 5],
    pub t0: f64,
    pub dur: f64,
}

pub struct Gui {
    pub tag: Tag,
    pub id: String,
    pub parent: Option<ObjId>,
    pub layout: Option<ObjId>,
    pub container: Option<ObjId>,
    pub children: Vec<ObjId>,
    pub params: Vec<(String, String)>,
    /// Position in the parent, and size.
    pub rect: [i32; 4],
    pub visible: bool,
    pub targets: [Option<i32>; 5],
    pub speed_ms: f64,
    pub anim: Option<Anim>,
    pub pressed: bool,
    pub hover: bool,
    pub activated: bool,
    pub text: Option<String>,
    pub alt_text: Option<String>,
    pub pos: i32,
    pub frame: i32,
    /// Animated layer playing: when the next frame is due.
    pub playing: Option<f64>,
    pub state: i32,
    pub vis_mode: i32,
    pub scale: f64,
    /// Bumped when the whole object must be drawn again (images changed).
    pub rev: u64,
}

impl Gui {
    fn new(tag: Tag, params: Vec<(String, String)>) -> Self {
        let id = params.iter().find(|(k, _)| k == "id").map(|(_, v)| v.clone()).unwrap_or_default();
        let mut g = Gui {
            tag,
            id,
            parent: None,
            layout: None,
            container: None,
            children: Vec::new(),
            params,
            rect: [0; 4],
            visible: true,
            targets: [None; 5],
            speed_ms: 1000.0,
            anim: None,
            pressed: false,
            hover: false,
            activated: false,
            text: None,
            alt_text: None,
            pos: 0,
            frame: 0,
            playing: None,
            state: 0,
            vis_mode: 1,
            scale: 1.0,
            rev: 0,
        };
        g.visible = g.param("visible").is_none_or(|v| flag(v, true));
        g.vis_mode = g.param("mode").map_or(1, |m| m.trim().parse().unwrap_or(1));
        if tag == Tag::Slider {
            g.pos = g.int("low", 0);
        }
        g
    }

    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn get(&self, key: &str) -> &str {
        self.param(key).unwrap_or("")
    }

    pub fn int(&self, key: &str, default: i32) -> i32 {
        self.param(key).and_then(|v| parse_int(v)).unwrap_or(default)
    }

    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.param(key).map_or(default, |v| flag(v, default))
    }

    pub fn set(&mut self, key: &str, value: &str) {
        match self.params.iter_mut().rev().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value.to_owned(),
            None => self.params.push((key.to_owned(), value.to_owned())),
        }
    }

    pub fn alpha(&self) -> i32 {
        let a = self.get("alpha");
        if a.contains(',') { 255 } else { parse_int(a).unwrap_or(255).clamp(0, 255) }
    }

    /// The slider's range.
    pub fn range(&self) -> (i32, i32) {
        match self.get("action").to_ascii_lowercase().as_str() {
            "seek" => (0, 65535),
            "volume" => (0, 255),
            "pan" | "eq_band" | "eq_preamp" => (-127, 127),
            _ => (self.int("low", 0), self.int("high", 255)),
        }
    }

    pub fn is_vertical(&self) -> bool {
        self.get("orientation").to_ascii_lowercase().starts_with('v')
    }
}

pub fn flag(v: &str, default: bool) -> bool {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        "" => default,
        other => other.parse::<i32>().map(|n| n != 0).unwrap_or(default),
    }
}

pub fn parse_int(v: &str) -> Option<i32> {
    let t = v.trim();
    t.parse::<i32>().ok().or_else(|| t.parse::<f64>().ok().map(|f| f as i32))
}

fn tag_of(name: &str) -> Option<(Tag, &'static str)> {
    Some(match name {
        "layer" => (Tag::Layer, "Layer"),
        "button" => (Tag::Button, "Button"),
        "togglebutton" => (Tag::Toggle, "ToggleButton"),
        "nstatesbutton" => (Tag::NStates, "ToggleButton"),
        "text" | "songticker" | "titlebar" => (Tag::Text, "Text"),
        "slider" => (Tag::Slider, "Slider"),
        "vis" => (Tag::Vis, "Vis"),
        "status" => (Tag::Status, "Status"),
        "animatedlayer" => (Tag::AnimLayer, "AnimatedLayer"),
        "grid" => (Tag::Grid, "GuiObject"),
        "progressgrid" => (Tag::ProgressGrid, "GuiObject"),
        "rect" => (Tag::Rect, "GuiObject"),
        "gradient" => (Tag::Gradient, "GuiObject"),
        "windowholder" | "component" | "playlisteditor" | "playlistdirectory" => (Tag::Holder, "WindowHolder"),
        "eqvis" => (Tag::EqVis, "EqVis"),
        "edit" | "wasabi:editbox" | "wasabi:historyeditbox" => (Tag::Edit, "Edit"),
        "albumart" => (Tag::Layer, "AlbumArtLayer"),
        "guiobject" | "list" | "tree" | "browser" | "menu" | "wasabi:titlebox" | "wasabi:dropdownlist" | "wasabi:combobox"
        | "wasabi:tabsheet" | "wasabi:radiogroup" | "colorthemes:list" | "colorthemes:mgr" | "componentbucket"
        | "wasabi:pathpicker" | "mouseredir" => (Tag::Other, "GuiObject"),
        _ => return None,
    })
}

/// Substitutes `@VAR@` tokens and decodes `%XX` escapes in a value.
fn value_of(e: &Engine, container: Option<ObjId>, v: &str) -> String {
    let mut s = if v.contains('%') {
        urlencoding::decode(v).map(|c| c.into_owned()).unwrap_or_else(|_| v.to_owned())
    } else {
        v.to_owned()
    };
    if s.contains('@') || s.contains(':') {
        let (cid, cname) = container
            .and_then(|c| e.container(c))
            .map(|c| (c.id.clone(), c.name.clone()))
            .unwrap_or_default();
        for (token, with) in [
            ("@HAVE_LIBRARY@", "0"),
            ("@HAVE_ML@", "0"),
            ("@HAVE_VIDEO@", "0"),
            ("@HAVE_AVS@", "0"),
            ("@COMPONENTNAME@", cname.as_str()),
            (":componentname", cname.as_str()),
            ("@CONTAINERID@", cid.as_str()),
            (":containerid", cid.as_str()),
            ("@SKINPATH@", ""),
            ("@WINAMPPATH@", ""),
        ] {
            if s.contains(token) {
                s = s.replace(token, with);
            }
        }
    }
    s
}

fn attrs(e: &Engine, container: Option<ObjId>, node: &Node) -> Vec<(String, String)> {
    node.attrs.iter().filter(|(k, _)| k != "_dir").map(|(k, v)| (k.clone(), value_of(e, container, v))).collect()
}

// --- Building -----------------------------------------------------------------------

/// Builds the skin: its containers, the visible ones' layouts, the
/// top-level scripts.
pub fn build(e: &mut Engine) {
    let model = e.model.clone();
    for node in &model.containers {
        let name = value_of(e, None, node.get("name"));
        let c = Container {
            id: node.get("id").to_owned(),
            name,
            layouts: Vec::new(),
            current: 0,
            visible: false,
            component: format!("{};{}", node.get("component"), node.get("hold")).to_ascii_lowercase(),
            node: node.clone(),
            built: false,
        };
        let dynamic = flag(node.get("dynamic"), false);
        let id = e.create(registry().class("Container"), Kind::Container(Box::new(c)));
        e.containers.push(id);
        if !dynamic {
            build_container(e, id);
            let shown = node.attr("default_visible").map_or(true, |v| flag(&value_of(e, Some(id), v), true));
            if let Some(c) = e.container_mut(id) {
                c.visible = shown;
            }
        }
    }
    for (file, param) in model.root_scripts.clone() {
        if let Some(bytes) = model.file(&file) {
            e.load_script(&file, &bytes, None, &param);
        }
    }
    // Containers no script asked for stay as the skin said.
    e.windows_dirty = true;
}

/// Builds a container's layouts (once).
pub fn build_container(e: &mut Engine, cid: ObjId) {
    let Some(c) = e.container(cid) else { return };
    if c.built {
        return;
    }
    let node = c.node.clone();
    if let Some(c) = e.container_mut(cid) {
        c.built = true;
    }
    let mut container_scripts = Vec::new();
    for child in &node.children {
        match child.name.as_str() {
            "layout" => {
                build_layout(e, cid, child);
            }
            "script" => container_scripts.push(child.clone()),
            _ => {}
        }
    }
    for s in container_scripts {
        let file = s.get("file").to_owned();
        if let Some(bytes) = e.model.file(&file) {
            e.load_script(&file, &bytes, None, s.get("param"));
        }
    }
    // The layout shown first: the one remembered, else the first.
    let remembered = e.store.get(&format!("layout_{}", node.get("id").to_ascii_lowercase())).cloned();
    if let Some(r) = remembered {
        let found = e.container(cid).and_then(|c| c.layouts.iter().position(|l| e.gui(*l).is_some_and(|g| g.id.eq_ignore_ascii_case(&r))));
        if let Some(i) = found
            && let Some(c) = e.container_mut(cid)
        {
            c.current = i;
        }
    }
}

fn build_layout(e: &mut Engine, cid: ObjId, node: &Node) -> ObjId {
    let params = attrs(e, Some(cid), node);
    let mut g = Gui::new(Tag::Layout, params);
    g.container = Some(cid);
    let id = e.create(registry().class("Layout"), Kind::Gui(Box::new(g)));
    if let Some(g) = e.gui_mut(id) {
        g.layout = Some(id);
    }
    // Known to its container before its scripts run (they look it up).
    if let Some(c) = e.container_mut(cid) {
        c.layouts.push(id);
    }
    size_layout(e, id);
    let scripts = build_children(e, id, &node.children, 0);
    finish_group(e, id, scripts, Vec::new());
    id
}

fn size_layout(e: &mut Engine, id: ObjId) {
    let model = e.model.clone();
    let Some(g) = e.gui(id) else { return };
    let bg = model.bitmap_size(g.get("background"));
    let w = g.param("w").and_then(parse_int).or(bg.map(|b| b.0)).unwrap_or(320);
    let h = g.param("h").and_then(parse_int).or(bg.map(|b| b.1)).unwrap_or(200);
    if let Some(g) = e.gui_mut(id) {
        g.rect = [0, 0, w.max(1), h.max(1)];
    }
}

/// Builds `nodes` into `parent`; returns the `<script>` elements met.
fn build_children(e: &mut Engine, parent: ObjId, nodes: &[Node], depth: usize) -> Vec<Node> {
    let mut scripts = Vec::new();
    let mut post = Vec::new();
    for node in nodes {
        match node.name.as_str() {
            "script" => scripts.push(node.clone()),
            "sendparams" | "hideobject" | "addparams" => post.push(node.clone()),
            "groupdef" | "include" => {}
            _ => {
                build_node(e, parent, node, depth);
            }
        }
    }
    for p in post {
        apply_post(e, parent, &p);
    }
    scripts
}

fn apply_post(e: &mut Engine, parent: ObjId, node: &Node) {
    let scope = match node.attr("group") {
        Some(g) if !g.is_empty() => find_object(e, parent, g).unwrap_or(parent),
        _ => parent,
    };
    for target in node.get("target").split(';').map(str::trim).filter(|t| !t.is_empty()) {
        let Some(t) = find_in(e, scope, target) else { continue };
        if node.name == "hideobject" {
            set_visible(e, t, false);
            continue;
        }
        let container = e.gui(parent).and_then(|g| g.container);
        for (k, v) in &node.attrs {
            if matches!(k.as_str(), "target" | "group" | "_dir" | "id") {
                continue;
            }
            let v = value_of(e, container, v);
            set_xml_param(e, t, k, &v);
        }
    }
}

fn new_child(e: &mut Engine, parent: ObjId, tag: Tag, class: &str, params: Vec<(String, String)>) -> ObjId {
    let (layout, container) = e.gui(parent).map(|p| (p.layout, p.container)).unwrap_or((None, None));
    let mut g = Gui::new(tag, params);
    g.parent = Some(parent);
    g.layout = layout;
    g.container = container;
    if tag == Tag::AnimLayer {
        g.frame = g.int("start", 0);
        if g.flag("autoplay", false) {
            g.playing = Some(0.0);
        }
    }
    let id = e.create(registry().class(class), Kind::Gui(Box::new(g)));
    if let Some(p) = e.gui_mut(parent) {
        p.children.push(id);
    }
    e.touch(parent);
    id
}

fn build_node(e: &mut Engine, parent: ObjId, node: &Node, depth: usize) -> Option<ObjId> {
    if depth > 24 {
        return None;
    }
    let container = e.gui(parent).and_then(|g| g.container);
    let name = node.name.as_str();
    if name == "group" {
        let def = node.attr("groupid").filter(|s| !s.is_empty()).unwrap_or(node.get("id")).to_owned();
        return instance_group(e, parent, &def, attrs(e, container, node), false, depth);
    }
    if name == "layoutstatus" {
        return instance_group(e, parent, "wasabi.statusbar", attrs(e, container, node), false, depth);
    }
    if name == "groupxfade" {
        let params = attrs(e, container, node);
        let g = new_child(e, parent, Tag::Group, "Group", params);
        relayout(e, g);
        let inner = node.attr("groupid").or(node.attr("group")).unwrap_or("").to_owned();
        if !inner.is_empty() {
            let fill = vec![("fitparent".to_owned(), "1".to_owned())];
            instance_group(e, g, &inner, fill, false, depth + 1);
        }
        let scripts = build_children(e, g, &node.children, depth + 1);
        finish_group(e, g, scripts, Vec::new());
        return Some(g);
    }
    if name == "wasabi:frame" {
        return Some(split_frame(e, parent, node, depth));
    }
    if let Some(def) = e.model.xuitags.get(name).cloned()
        && !matches!(name, "text" | "button" | "layer")
    {
        return instance_group(e, parent, &def, attrs(e, container, node), true, depth);
    }
    let Some((tag, class)) = tag_of(name) else {
        log::debug!("wal: no object for <{name}>");
        return None;
    };
    let params = attrs(e, container, node);
    let id = new_child(e, parent, tag, class, params);
    relayout(e, id);
    Some(id)
}

/// `<wasabi:frame>`: two groups side by side (or stacked), one of fixed size.
fn split_frame(e: &mut Engine, parent: ObjId, node: &Node, depth: usize) -> ObjId {
    let container = e.gui(parent).and_then(|g| g.container);
    let params = attrs(e, container, node);
    let g = new_child(e, parent, Tag::Group, "Group", params);
    relayout(e, g);
    let vertical = !node.get("orientation").to_ascii_lowercase().starts_with('h');
    let fixed_first = !matches!(node.get("from").to_ascii_lowercase().as_str(), "r" | "right" | "b" | "bottom");
    let size = parse_int(node.get(if vertical { "width" } else { "height" })).unwrap_or(128);
    let (first, second) = if vertical { (node.get("left"), node.get("right")) } else { (node.get("top"), node.get("bottom")) };
    let p = |v: &[(&str, String)]| v.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect::<Vec<_>>();
    let (a, b) = if vertical {
        if fixed_first {
            (
                p(&[("x", "0".into()), ("y", "0".into()), ("w", size.to_string()), ("h", "0".into()), ("relath", "1".into())]),
                p(&[("x", (size + 4).to_string()), ("y", "0".into()), ("w", (-size - 4).to_string()), ("h", "0".into()), ("relatw", "1".into()), ("relath", "1".into())]),
            )
        } else {
            (
                p(&[("x", "0".into()), ("y", "0".into()), ("w", (-size - 4).to_string()), ("h", "0".into()), ("relatw", "1".into()), ("relath", "1".into())]),
                p(&[("x", (-size).to_string()), ("relatx", "1".into()), ("y", "0".into()), ("w", size.to_string()), ("h", "0".into()), ("relath", "1".into())]),
            )
        }
    } else if fixed_first {
        (
            p(&[("x", "0".into()), ("y", "0".into()), ("h", size.to_string()), ("w", "0".into()), ("relatw", "1".into())]),
            p(&[("y", (size + 4).to_string()), ("x", "0".into()), ("h", (-size - 4).to_string()), ("w", "0".into()), ("relatw", "1".into()), ("relath", "1".into())]),
        )
    } else {
        (
            p(&[("x", "0".into()), ("y", "0".into()), ("h", (-size - 4).to_string()), ("w", "0".into()), ("relatw", "1".into()), ("relath", "1".into())]),
            p(&[("y", (-size).to_string()), ("relaty", "1".into()), ("x", "0".into()), ("h", size.to_string()), ("w", "0".into()), ("relatw", "1".into())]),
        )
    };
    if !first.is_empty() {
        let def = first.to_owned();
        instance_group(e, g, &def, a, false, depth + 1);
    }
    if !second.is_empty() {
        let def = second.to_owned();
        instance_group(e, g, &def, b, false, depth + 1);
    }
    g
}

/// The groupdefs a groupdef's content comes from, ancestors first.
fn def_chain(e: &Engine, id: &str, index: Option<usize>, out: &mut Vec<Node>, depth: usize) {
    if depth > 8 {
        return;
    }
    let lower = id.to_ascii_lowercase();
    let Some(defs) = e.model.groupdefs.get(&lower) else { return };
    let i = index.unwrap_or(defs.len().saturating_sub(1)).min(defs.len().saturating_sub(1));
    let Some(def) = defs.get(i) else { return };
    let node = &def.node;
    if let Some(parent) = node.attr("inherit_group").filter(|p| !p.is_empty()) {
        let content = node.get("inherit_content");
        if content != "0" {
            if parent.eq_ignore_ascii_case(&lower) {
                if i > 0 {
                    def_chain(e, &lower, Some(i - 1), out, depth + 1);
                }
            } else {
                def_chain(e, parent, None, out, depth + 1);
            }
        }
    }
    out.push(node.clone());
}

fn instance_group(
    e: &mut Engine,
    parent: ObjId,
    def: &str,
    instance: Vec<(String, String)>,
    xui: bool,
    depth: usize,
) -> Option<ObjId> {
    let mut chain = Vec::new();
    def_chain(e, def, None, &mut chain, 0);
    if chain.is_empty() {
        log::debug!("wal: no groupdef {def}");
    }
    let container = e.gui(parent).and_then(|g| g.container);
    // Attributes: every definition's (earlier first), then the instance's.
    let mut params: Vec<(String, String)> = Vec::new();
    if let Some(defs) = e.model.groupdefs.get(&def.to_ascii_lowercase()) {
        for d in defs {
            for (k, v) in &d.node.attrs {
                if matches!(k.as_str(), "_dir" | "xuitag" | "inherit_group" | "inherit_content" | "inherit_params") {
                    continue;
                }
                params.push((k.clone(), value_of(e, container, v)));
            }
        }
    }
    let def_keys: Vec<String> = params.iter().map(|(k, _)| k.clone()).collect();
    if let Some(iid) = params.iter().rev().find(|(k, _)| k == "instanceid").map(|(_, v)| v.clone()) {
        params.push(("id".into(), iid));
    }
    let def_id = def.to_owned();
    params.extend(instance.iter().cloned());
    if !params.iter().any(|(k, _)| k == "id") {
        params.push(("id".into(), def_id.clone()));
    }
    params.push(("_groupdef".into(), def_id));
    let class = if xui { "Group" } else { "Group" };
    let g = new_child(e, parent, Tag::Group, class, params);
    relayout(e, g);
    let mut scripts = Vec::new();
    for d in &chain {
        scripts.extend(build_children(e, g, &d.children, depth + 1));
    }
    // XUI attributes the group doesn't know: to the embedded object and
    // the scripts.
    let mut xui_params = Vec::new();
    if xui {
        let embed = e.gui(g).map(|x| x.get("embed_xui").to_owned()).unwrap_or_default();
        let target = if embed.is_empty() { None } else { find_in(e, g, &embed) };
        for (k, v) in &instance {
            if matches!(k.as_str(), "id" | "x" | "y" | "w" | "h" | "relatx" | "relaty" | "relatw" | "relath" | "visible" | "fitparent")
                || def_keys.contains(k)
            {
                continue;
            }
            if let Some(t) = target {
                set_xml_param(e, t, k, v);
            }
            xui_params.push((k.clone(), v.clone()));
        }
    }
    // The standard frame's content, placed natively when no script does it.
    let content = e.gui(g).map(|x| x.get("content").to_owned()).unwrap_or_default();
    let rect = e.gui(g).map(|x| x.get("contentrect").to_owned()).unwrap_or_default();
    if !content.is_empty() && !rect.is_empty() && scripts.is_empty() {
        let v: Vec<&str> = rect.split(',').map(str::trim).collect();
        if v.len() == 8 {
            let keys = ["x", "y", "w", "h", "relatx", "relaty", "relatw", "relath"];
            let p: Vec<(String, String)> = keys.iter().zip(v).map(|(k, v)| ((*k).to_owned(), v.to_owned())).collect();
            instance_group(e, g, &content, p, false, depth + 1);
        }
    }
    finish_group(e, g, scripts, xui_params);
    Some(g)
}

/// After a group's children exist: lay it out, then start its scripts.
fn finish_group(e: &mut Engine, g: ObjId, scripts: Vec<Node>, xui_params: Vec<(String, String)>) {
    relayout(e, g);
    for s in scripts {
        let file = s.get("file").to_owned();
        let Some(bytes) = e.model.file(&file) else {
            log::debug!("wal: missing script {file}");
            continue;
        };
        let container = e.gui(g).and_then(|x| x.container);
        let param = value_of(e, container, s.get("param"));
        if let Some(sc) = e.load_script(&file, &bytes, Some(g), &param) {
            let system = e.scripts[sc as usize].system;
            for (k, v) in &xui_params {
                e.fire_named(system, "onSetXuiParam", &[Value::str(k), Value::str(v)]);
            }
        }
    }
}

// --- Lookup -----------------------------------------------------------------------------

/// `findObject`: this object, its subtree, then up through its parents.
pub fn find_object(e: &Engine, from: ObjId, id: &str) -> Option<ObjId> {
    let mut at = Some(from);
    let mut skip: Option<ObjId> = None;
    while let Some(o) = at {
        if let Some(found) = find_in_skipping(e, o, id, skip) {
            return Some(found);
        }
        skip = Some(o);
        at = e.gui(o).and_then(|g| g.parent);
    }
    None
}

/// Searches `root` and its subtree (breadth first among children).
pub fn find_in(e: &Engine, root: ObjId, id: &str) -> Option<ObjId> {
    find_in_skipping(e, root, id, None)
}

fn find_in_skipping(e: &Engine, root: ObjId, id: &str, skip: Option<ObjId>) -> Option<ObjId> {
    let g = e.gui(root)?;
    if g.id.eq_ignore_ascii_case(id) {
        return Some(root);
    }
    for c in &g.children {
        if Some(*c) != skip && e.gui(*c).is_some_and(|x| x.id.eq_ignore_ascii_case(id)) {
            return Some(*c);
        }
    }
    for c in &g.children {
        if Some(*c) == skip {
            continue;
        }
        if let Some(f) = find_in_skipping(e, *c, id, None) {
            return Some(f);
        }
    }
    None
}

// --- Layout ------------------------------------------------------------------------------

fn relat(v: Option<&str>) -> u8 {
    match v.map(str::trim) {
        Some(s) if s.starts_with('%') => 2,
        Some(s) => match parse_int(s) {
            Some(1) => 1,
            Some(2) => 2,
            _ => 0,
        },
        None => 0,
    }
}

/// The natural size of an object (images, text, groups).
pub fn natural_size(e: &Engine, id: ObjId) -> (i32, i32) {
    let Some(g) = e.gui(id) else { return (0, 0) };
    let m = &e.model;
    let image = |k: &str| -> Option<(i32, i32)> {
        let v = g.get(k);
        if v.is_empty() { None } else { Some(m.bitmap_size(v).unwrap_or((64, 64))) }
    };
    match g.tag {
        Tag::Layer | Tag::Button | Tag::Toggle => image("image").unwrap_or((0, 0)),
        Tag::NStates => {
            let base = g.get("image");
            m.bitmap_size(&format!("{base}0")).or_else(|| image("image")).unwrap_or((0, 0))
        }
        Tag::Status => image("playbitmap").or_else(|| image("stopbitmap")).unwrap_or((0, 0)),
        Tag::AnimLayer => {
            let (iw, ih) = image("image").unwrap_or((0, 0));
            let fw = g.int("framewidth", 0);
            let fh = g.int("frameheight", 0);
            if fh > 0 {
                (iw, fh)
            } else if fw > 0 {
                (fw, ih)
            } else {
                (iw, ih)
            }
        }
        Tag::Text => {
            let text = super::natives::display_text(e, id);
            let size = g.int("fontsize", 14);
            match m.fonts.get(&g.get("font").to_ascii_lowercase()) {
                Some(crate::wal::model::Font::Bitmap { cw, ch, hs, .. }) => (text.chars().count() as i32 * (cw + hs), *ch),
                _ => ((text.chars().count() as f32 * size as f32 * 0.55) as i32, size + 2),
            }
        }
        Tag::Group | Tag::Layout => {
            let bg = image("background");
            let w = g.param("default_w").and_then(parse_int).or(bg.map(|b| b.0)).unwrap_or(320);
            let h = g.param("default_h").and_then(parse_int).or(bg.map(|b| b.1)).unwrap_or(200);
            (w, h)
        }
        _ => (0, 0),
    }
}

/// Computes `id`'s rectangle in its parent, then its children's.
pub fn relayout(e: &mut Engine, id: ObjId) {
    let Some(g) = e.gui(id) else { return };
    if g.tag == Tag::Layout {
        let (w, h) = (g.rect[2], g.rect[3]);
        lay_children(e, id, w, h);
        return;
    }
    let Some(parent) = g.parent else { return };
    let (pw, ph) = e.gui(parent).map(|p| (p.rect[2], p.rect[3])).unwrap_or((0, 0));
    let mut x = g.param("x").and_then(parse_int).unwrap_or(0);
    let mut y = g.param("y").and_then(parse_int).unwrap_or(0);
    let mut w = g.param("w").and_then(parse_int);
    let mut h = g.param("h").and_then(parse_int);
    let mut rx = relat(g.param("relatx"));
    let mut ry = relat(g.param("relaty"));
    let mut rw = relat(g.param("relatw"));
    let mut rh = relat(g.param("relath"));
    if let Some(fit) = g.param("fitparent").and_then(parse_int)
        && fit != 0
    {
        let inset = if fit < 0 { -fit } else { 0 };
        x = inset;
        y = inset;
        w = Some(-2 * inset);
        h = Some(-2 * inset);
        rx = 0;
        ry = 0;
        rw = 1;
        rh = 1;
    }
    let natural = if w.is_none() || h.is_none() { Some(natural_size(e, id)) } else { None };
    let (nw, nh) = natural.unwrap_or((0, 0));
    let g = e.gui(id).unwrap();
    let autow = w.is_none() && g.param("autowidthsource").is_some();
    let calc = |v: i32, r: u8, p: i32| match r {
        1 => p + v,
        2 => p * v / 100,
        _ => v,
    };
    let width = match w {
        Some(w) => calc(w, rw, pw),
        None => nw,
    };
    let height = match h {
        Some(h) => calc(h, rh, ph),
        None => nh,
    };
    let rect = [calc(x, rx, pw), calc(y, ry, ph), width.max(0), height.max(0)];
    let changed = g.rect != rect;
    if let Some(g) = e.gui_mut(id) {
        g.rect = rect;
    }
    if changed {
        e.touch(id);
    }
    lay_children(e, id, rect[2], rect[3]);
    if autow {
        // The width of the child named by autowidthsource.
        let src = e.gui(id).map(|g| g.get("autowidthsource").to_owned()).unwrap_or_default();
        if let Some(c) = find_in(e, id, &src)
            && c != id
            && let Some(cg) = e.gui(c)
        {
            let w = cg.rect[0] + cg.rect[2];
            if let Some(g) = e.gui_mut(id) {
                g.rect[2] = w;
            }
        }
    }
}

fn lay_children(e: &mut Engine, id: ObjId, _w: i32, _h: i32) {
    let children = e.gui(id).map(|g| g.children.clone()).unwrap_or_default();
    for c in children {
        relayout(e, c);
    }
}

/// Resizes a layout (the window), laying everything out again.
pub fn resize_layout(e: &mut Engine, layout: ObjId, w: i32, h: i32) {
    let Some(g) = e.gui(layout) else { return };
    let min_w = g.int("minimum_w", 1);
    let min_h = g.int("minimum_h", 1);
    let max_w = g.int("maximum_w", 8192);
    let max_h = g.int("maximum_h", 8192);
    let w = w.clamp(min_w, max_w.max(min_w));
    let h = h.clamp(min_h, max_h.max(min_h));
    if g.rect[2] == w && g.rect[3] == h {
        return;
    }
    if let Some(g) = e.gui_mut(layout) {
        g.rect[2] = w;
        g.rect[3] = h;
        g.set("w", &w.to_string());
        g.set("h", &h.to_string());
    }
    relayout(e, layout);
    e.touch(layout);
    e.windows_dirty = true;
    e.fire_named(layout, "onResize", &[Value::Int(0), Value::Int(0), Value::Int(w), Value::Int(h)]);
}

// --- Changing objects -------------------------------------------------------------------

pub fn set_visible(e: &mut Engine, id: ObjId, visible: bool) {
    let Some(g) = e.gui_mut(id) else { return };
    if g.visible == visible {
        return;
    }
    g.visible = visible;
    g.set("visible", if visible { "1" } else { "0" });
    e.touch(id);
    if let Some(p) = e.gui(id).and_then(|g| g.parent) {
        e.touch(p);
    }
    if e.listened(id) {
        e.fire_named(id, "onSetVisible", &[Value::bool(visible)]);
    }
}

/// `setXmlParam`: as if the attribute were written so in the XML.
pub fn set_xml_param(e: &mut Engine, id: ObjId, name: &str, value: &str) {
    let key = name.to_ascii_lowercase();
    if key == "visible" {
        if let Some(g) = e.gui_mut(id) {
            g.set("visible", value);
        }
        set_visible(e, id, flag(value, true));
        return;
    }
    let Some(g) = e.gui_mut(id) else { return };
    g.set(&key, value);
    match key.as_str() {
        "x" | "y" | "w" | "h" | "relatx" | "relaty" | "relatw" | "relath" | "fitparent" => {
            if g.tag == Tag::Layout && (key == "w" || key == "h") {
                let w = if key == "w" { parse_int(value).unwrap_or(g.rect[2]) } else { g.rect[2] };
                let h = if key == "h" { parse_int(value).unwrap_or(g.rect[3]) } else { g.rect[3] };
                resize_layout(e, id, w, h);
            } else {
                relayout(e, id);
            }
        }
        "text" | "default" => {
            g.text = None;
            e.touch(id);
        }
        "low" | "high" => {
            let (lo, hi) = g.range();
            g.pos = g.pos.clamp(lo.min(hi), hi.max(lo));
            e.touch(id);
        }
        "mode" => {
            g.vis_mode = parse_int(value).unwrap_or(1);
            e.touch(id);
        }
        "image" | "background" => {
            g.rev += 1;
            e.touch(id);
            relayout(e, id);
        }
        _ => {
            g.rev += 1;
            e.touch(id);
        }
    }
}

pub fn set_rect(e: &mut Engine, id: ObjId, x: i32, y: i32, w: i32, h: i32) {
    let Some(g) = e.gui_mut(id) else { return };
    if g.tag == Tag::Layout {
        resize_layout(e, id, w, h);
        return;
    }
    for (k, v) in [("x", x), ("y", y), ("w", w), ("h", h)] {
        g.set(k, &v.to_string());
    }
    for k in ["relatx", "relaty", "relatw", "relath", "fitparent"] {
        g.set(k, "0");
    }
    relayout(e, id);
}

// --- Animation --------------------------------------------------------------------------

pub fn goto_target(e: &mut Engine, id: ObjId) {
    let now = e.now;
    let Some(g) = e.gui_mut(id) else { return };
    let from = [g.rect[0], g.rect[1], g.rect[2], g.rect[3], g.alpha()];
    let mut to = from;
    for (i, t) in g.targets.iter().enumerate() {
        if let Some(t) = t {
            to[i] = *t;
        }
    }
    g.anim = Some(Anim { from, to, t0: now, dur: g.speed_ms });
}

pub(super) fn step_animations(e: &mut Engine, now: f64) {
    let animating: Vec<ObjId> = e
        .objs
        .iter()
        .enumerate()
        .filter_map(|(i, o)| match o {
            Some(super::Obj { kind: Kind::Gui(g), .. }) if g.anim.is_some() || g.playing.is_some() => Some(ObjId(i as u32)),
            _ => None,
        })
        .collect();
    for id in animating {
        let Some(g) = e.gui(id) else { continue };
        if let Some(due) = g.playing
            && due <= now
        {
            let speed = g.int("speed", 200).max(10) as f64;
            let start = g.int("start", 0);
            let end = g.param("end").and_then(parse_int).unwrap_or_else(|| anim_frames(e, id) - 1);
            let replay = g.flag("autoreplay", true);
            let next = g.frame + if end >= start { 1 } else { -1 };
            let finished = if end >= start { next > end } else { next < end };
            let (frame, playing) = if finished {
                if replay { (start, Some(now + speed)) } else { (g.frame, None) }
            } else {
                (next, Some(now + speed))
            };
            if let Some(g) = e.gui_mut(id) {
                g.frame = frame;
                g.playing = playing;
            }
            e.touch(id);
            if e.listened(id) {
                e.fire_named(id, "onFrame", &[Value::Int(frame)]);
                if playing.is_none() {
                    e.fire_named(id, "onStop", &[]);
                }
            }
        }
        let Some(a) = e.gui(id).and_then(|g| g.anim) else { continue };
        let t = if a.dur <= 0.0 { 1.0 } else { ((now - a.t0) / a.dur).clamp(0.0, 1.0) };
        let s = ((t * std::f64::consts::PI - std::f64::consts::FRAC_PI_2).sin() + 1.0) / 2.0;
        let v: Vec<i32> = (0..5).map(|i| a.from[i] + ((a.to[i] - a.from[i]) as f64 * s) as i32).collect();
        set_rect(e, id, v[0], v[1], v[2], v[3]);
        if a.from[4] != a.to[4] {
            if let Some(g) = e.gui_mut(id) {
                g.set("alpha", &v[4].to_string());
            }
            e.touch(id);
        }
        if t >= 1.0 {
            if let Some(g) = e.gui_mut(id) {
                g.anim = None;
            }
            e.fire_named(id, "onTargetReached", &[]);
        }
    }
}

pub fn anim_frames(e: &Engine, id: ObjId) -> i32 {
    let Some(g) = e.gui(id) else { return 1 };
    let (iw, ih) = e.model.bitmap_size(g.get("image")).unwrap_or((0, 0));
    let fw = g.int("framewidth", 0);
    let fh = g.int("frameheight", 0);
    let n = if fh > 0 {
        ih / fh
    } else if fw > 0 {
        iw / fw
    } else if g.rect[2] > 0 && g.rect[2] < iw {
        iw / g.rect[2]
    } else if g.rect[3] > 0 && g.rect[3] < ih {
        ih / g.rect[3]
    } else {
        1
    };
    n.max(1)
}

// --- Windows -------------------------------------------------------------------------------

/// The container with `id` (case-insensitive), or the one hosting
/// component `id` (a GUID or `guid:…`).
pub fn find_container(e: &Engine, id: &str) -> Option<ObjId> {
    let lower = id.trim().to_ascii_lowercase();
    e.containers
        .iter()
        .copied()
        .find(|c| e.container(*c).is_some_and(|x| x.id.eq_ignore_ascii_case(&lower)))
        .or_else(|| {
            let guid = symbolic_guid(&lower);
            if guid.is_empty() {
                return None;
            }
            e.containers.iter().rev().copied().find(|c| {
                e.container(*c).is_some_and(|x| x.component.split(';').any(|p| symbolic_guid(p.trim()) == guid))
            })
        })
}

pub fn symbolic_guid(v: &str) -> String {
    let v = v.trim().to_ascii_lowercase();
    let v = v.strip_prefix("guid:").unwrap_or(&v).to_owned();
    match v.as_str() {
        "pl" | "playlist" => "{45f3f7c1-a6f3-4ee6-a15e-125e92fc3f8d}".into(),
        "ml" | "library" | "musiclibrary" => "{6b0edf80-c9a5-11d3-9f26-00c04f39ffc6}".into(),
        "avs" => "{0000000a-000c-0010-ff7b-01014263450c}".into(),
        "player" => "{e6323f86-1724-4cd3-9d87-70591fc16e5e}".into(),
        "video" => "{f0816d7b-fffc-4343-80f2-e8199aa15cc3}".into(),
        v if v.starts_with('{') => v.to_owned(),
        _ => String::new(),
    }
}

pub fn show_container(e: &mut Engine, cid: ObjId, show: bool) {
    if show {
        build_container(e, cid);
    }
    let Some(c) = e.container_mut(cid) else { return };
    if c.visible == show {
        return;
    }
    c.visible = show;
    let layout = c.layouts.get(c.current).copied();
    e.windows_dirty = true;
    if let Some(l) = layout {
        let name = if show { "onShowLayout" } else { "onHideLayout" };
        e.fire_named(cid, name, &[Value::obj(l)]);
        e.broadcast(name, &[Value::obj(l)], true);
    }
}

pub fn switch_layout(e: &mut Engine, cid: ObjId, layout_id: &str) {
    let Some(c) = e.container(cid) else { return };
    let Some(i) = c.layouts.iter().position(|l| e.gui(*l).is_some_and(|g| g.id.eq_ignore_ascii_case(layout_id))) else {
        return;
    };
    let old = c.layouts.get(c.current).copied();
    let new = c.layouts[i];
    if old == Some(new) {
        return;
    }
    let key = format!("layout_{}", c.id.to_ascii_lowercase());
    e.fire_named(cid, "onBeforeSwitchToLayout", &[Value::Obj(old), Value::obj(new)]);
    if let Some(c) = e.container_mut(cid) {
        c.current = i;
    }
    e.store.insert(key, layout_id.to_owned());
    e.store_dirty = true;
    e.windows_dirty = true;
    e.fire_named(cid, "onSwitchToLayout", &[Value::obj(new)]);
    if let Some(o) = old {
        e.broadcast("onHideLayout", &[Value::obj(o)], true);
    }
    e.broadcast("onShowLayout", &[Value::obj(new)], true);
}

/// The containers shown, with their current layouts.
pub fn windows(e: &Engine) -> Vec<(ObjId, ObjId)> {
    e.containers
        .iter()
        .filter_map(|c| {
            let x = e.container(*c)?;
            if !x.visible {
                return None;
            }
            Some((*c, *x.layouts.get(x.current)?))
        })
        .collect()
}

// --- Input ----------------------------------------------------------------------------------

/// The pointer went down on `id` at (`x`, `y`) in its window. Returns
/// whether a script took it (`complete;`: no window drag).
pub fn mouse_down(e: &mut Engine, id: ObjId, right: bool, x: i32, y: i32) -> bool {
    e.mouse = (x, y);
    // A press says where the pointer is too (moves may not come while the
    // window is in the background).
    if let Some(layout) = e.gui(id).and_then(|g| g.layout) {
        e.mouse_layout = Some(layout);
    }
    if let Some(g) = e.gui_mut(id) {
        if !right {
            g.pressed = true;
        }
    }
    e.touch(id);
    let name = if right { "onRightButtonDown" } else { "onLeftButtonDown" };
    e.fire_named(id, name, &[Value::Int(x), Value::Int(y)]);
    e.last_complete
}

/// The pointer was released; `inside` when over the object it went down on.
pub fn mouse_up(e: &mut Engine, id: ObjId, right: bool, x: i32, y: i32, inside: bool) {
    e.mouse = (x, y);
    let was = e.gui(id).is_some_and(|g| g.pressed);
    if let Some(g) = e.gui_mut(id) {
        g.pressed = false;
    }
    e.touch(id);
    let name = if right { "onRightButtonUp" } else { "onLeftButtonUp" };
    e.fire_named(id, name, &[Value::Int(x), Value::Int(y)]);
    if inside && (was || right) {
        click(e, id, right);
    }
}

/// The pointer moved to (`x`, `y`) in `layout`'s window, or left it (`None`).
pub fn pointer_moved(e: &mut Engine, at: Option<(ObjId, i32, i32)>) {
    match at {
        Some((layout, x, y)) => {
            e.mouse = (x, y);
            e.mouse_layout = Some(layout);
        }
        None => e.mouse_layout = None,
    }
}

/// Whether the pointer is over `id`'s box (shown, in a window it is over).
pub fn pointer_over(e: &Engine, id: ObjId) -> bool {
    let Some(layout) = e.mouse_layout else { return false };
    let (mut x, mut y) = (0, 0);
    let Some(g) = e.gui(id) else { return false };
    let [_, _, w, h] = g.rect;
    let mut at = Some(id);
    while let Some(o) = at {
        let Some(g) = e.gui(o) else { return false };
        if !g.visible {
            return false;
        }
        if o == layout {
            let (mx, my) = e.mouse;
            return mx >= x && my >= y && mx < x + w && my < y + h;
        }
        x += g.rect[0];
        y += g.rect[1];
        at = g.parent;
    }
    false
}

pub fn hover(e: &mut Engine, id: ObjId, over: bool) {
    let Some(g) = e.gui_mut(id) else { return };
    if g.hover == over {
        return;
    }
    g.hover = over;
    if !over {
        g.pressed = false;
    }
    e.touch(id);
    e.fire_named(id, if over { "onEnterArea" } else { "onLeaveArea" }, &[]);
}

pub fn double_click(e: &mut Engine, id: ObjId, x: i32, y: i32) {
    e.fire_named(id, "onLeftButtonDblClk", &[Value::Int(x), Value::Int(y)]);
    let Some(g) = e.gui(id) else { return };
    let action = g.get("dblclickaction").to_owned();
    if action.is_empty() {
        return;
    }
    let param = g.get("dblclickparam").to_owned();
    let (action, param) = match action.split_once(';') {
        Some((a, p)) => (a.to_owned(), p.to_owned()),
        None => (action, param),
    };
    run_action(e, id, &action, &param);
}

/// A completed click on a button.
pub fn click(e: &mut Engine, id: ObjId, right: bool) {
    let Some(g) = e.gui(id) else { return };
    match g.tag {
        Tag::Button | Tag::Toggle | Tag::NStates => {}
        Tag::Vis if !right => {
            let mode = (g.vis_mode + 1) % 3;
            if let Some(g) = e.gui_mut(id) {
                g.vis_mode = mode;
            }
            e.touch(id);
            return;
        }
        Tag::Text if !right => {
            let display = g.get("display").to_ascii_lowercase();
            if display == "time" && !g.flag("nograb", false) {
                let remaining = e.store.get("time_remaining").is_some_and(|v| v == "1");
                e.store.insert("time_remaining".into(), if remaining { "0" } else { "1" }.into());
                e.store_dirty = true;
                touch_texts(e);
            }
            return;
        }
        _ => return,
    }
    if right {
        e.fire_named(id, "onRightClick", &[]);
    } else {
        e.fire_named(id, "onLeftClick", &[]);
    }
    let Some(g) = e.gui(id) else { return };
    let tag = g.tag;
    let autotoggle = g.flag("autotoggle", true);
    let activated = g.activated;
    let nstates = g.int("nstates", 2).max(1);
    let cur_state = g.state;
    if tag == Tag::Toggle && !right && autotoggle {
        let on = !activated;
        if let Some(g) = e.gui_mut(id) {
            g.activated = on;
        }
        e.touch(id);
        e.fire_named(id, "onToggle", &[Value::bool(on)]);
        // As `setActivated` (scripts of 5.0 skins listen to this one).
        e.fire_named(id, "onActivate", &[Value::bool(on)]);
    }
    if tag == Tag::NStates && !right {
        let state = (cur_state + 1) % nstates;
        if let Some(g) = e.gui_mut(id) {
            g.state = state;
            g.activated = state != 0;
            g.rev += 1;
        }
        e.touch(id);
    }
    let Some(g) = e.gui(id) else { return };
    let action = g.get("action").to_owned();
    let mut param = g.get("param").to_owned();
    if right && param.is_empty() {
        param = "1".into();
    }
    let target = g.get("action_target").to_owned();
    if !target.is_empty() {
        if let Some(t) = find_object(e, id, &target) {
            e.fire_named(
                t,
                "onAction",
                &[Value::str(&action), Value::str(&param), Value::Int(0), Value::Int(0), Value::Int(0), Value::Int(0), Value::obj(id)],
            );
        }
        return;
    }
    if !action.is_empty() && !(right && action.eq_ignore_ascii_case("switch")) {
        run_action(e, id, &action, &param);
    }
}

/// A button's (or script's) action.
pub fn run_action(e: &mut Engine, from: ObjId, action: &str, param: &str) {
    let container = e.gui(from).and_then(|g| g.container);
    let state_toggle = |e: &Engine| e.gui(from).map(|g| (g.tag, g.activated, g.state, g.get("cfgvals").to_owned()));
    match action.to_ascii_lowercase().as_str() {
        "play" => e.commands.push(Command::Play),
        "pause" => e.commands.push(Command::Pause),
        "stop" => e.commands.push(Command::Stop),
        "prev" => e.commands.push(Command::Prev),
        "next" => e.commands.push(Command::Next),
        "eject" | "eject_url" | "eject_dir" => e.commands.push(Command::Eject),
        "rewind_5s" => e.commands.push(Command::Seek((e.player.position_ms - 5000).max(0))),
        "ffwd_5s" => e.commands.push(Command::Seek(e.player.position_ms + 5000)),
        "volume_up" => e.commands.push(Command::Volume((e.player.volume + 12).min(255))),
        "volume_down" => e.commands.push(Command::Volume((e.player.volume - 12).max(0))),
        "mute" => e.commands.push(Command::Volume(0)),
        "toggle_repeat" => {
            let repeat = match state_toggle(e) {
                Some((Tag::NStates, _, s, vals)) => vals.split(';').nth(s as usize).and_then(parse_int).unwrap_or(s),
                _ => if e.player.repeat == 0 { 1 } else { 0 },
            };
            e.commands.push(Command::Repeat(repeat));
        }
        "toggle_shuffle" => {
            let on = match state_toggle(e) {
                Some((Tag::NStates, _, s, _)) => s != 0,
                Some((Tag::Toggle, a, _, _)) => a,
                _ => !e.player.shuffle,
            };
            e.commands.push(Command::Shuffle(on));
        }
        "eq_toggle" => e.commands.push(Command::EqOn(!e.player.eq_on)),
        "eq_reset" => {
            for b in 0..10 {
                e.commands.push(Command::EqBand(b, 0));
            }
        }
        "switch" => {
            if let Some(c) = container {
                switch_layout(e, c, param);
            }
        }
        "toggle" => {
            match find_container(e, param) {
                Some(c) => {
                    let shown = e.container(c).is_some_and(|x| x.visible);
                    show_container(e, c, !shown);
                }
                // The media library is the app's own.
                None if symbolic_guid(param) == symbolic_guid("ml") => e.commands.push(Command::OpenLibrary),
                None => e.commands.push(Command::OpenMain),
            }
            refresh_toggles(e);
        }
        "close" | "close_window" => {
            if let Some(c) = container {
                let main = e.container(c).is_some_and(|x| x.id.eq_ignore_ascii_case("main"));
                if main {
                    e.commands.push(Command::ClosePlayer);
                } else {
                    show_container(e, c, false);
                    refresh_toggles(e);
                }
            }
        }
        "minimize" => e.commands.push(Command::Minimize),
        "about" | "prefs" | "preferences" | "wa5:prefs" | "ml_sendto" | "trackinfo" => e.commands.push(Command::OpenMain),
        a if a.starts_with("menu") || a.starts_with("pe_") || a == "sysmenu" || a == "controlmenu" || a == "trackmenu" => {
            e.commands.push(Command::Menu(action.to_owned()));
        }
        _ => {}
    }
}

/// TOGGLE buttons show active while their container is visible.
pub fn refresh_toggles(e: &mut Engine) {
    let all: Vec<ObjId> = (0..e.objs.len() as u32).map(ObjId).filter(|o| e.gui(*o).is_some()).collect();
    for id in all {
        let Some(g) = e.gui(id) else { continue };
        if !matches!(g.tag, Tag::Button | Tag::Toggle) {
            continue;
        }
        let action = g.get("action").to_ascii_lowercase();
        let on = match action.as_str() {
            "toggle" => {
                let p = g.get("param").to_owned();
                find_container(e, &p).and_then(|c| e.container(c)).is_some_and(|c| c.visible)
            }
            "eq_toggle" => e.player.eq_on,
            "toggle_shuffle" => e.player.shuffle,
            "toggle_repeat" => e.player.repeat != 0,
            _ => continue,
        };
        if g.activated != on {
            if let Some(g) = e.gui_mut(id) {
                g.activated = on;
            }
            e.touch(id);
        }
    }
}

/// The user moved a slider to `pos`; `done` when they let go.
pub fn slider_moved(e: &mut Engine, id: ObjId, pos: i32, done: bool) {
    let Some(g) = e.gui(id) else { return };
    let (lo, hi) = g.range();
    let pos = pos.clamp(lo.min(hi), hi.max(lo));
    let action = g.get("action").to_ascii_lowercase();
    let param = g.get("param").to_ascii_lowercase();
    if let Some(g) = e.gui_mut(id) {
        g.pos = pos;
    }
    e.touch(id);
    e.fire_named(id, "onSetPosition", &[Value::Int(pos)]);
    match action.as_str() {
        "volume" => {
            e.player.volume = pos;
            e.commands.push(Command::Volume(pos));
        }
        "pan" => {
            e.player.pan = pos;
            e.commands.push(Command::Pan(pos));
        }
        "eq_band" if param == "preamp" => e.commands.push(Command::Preamp(pos)),
        "eq_preamp" => e.commands.push(Command::Preamp(pos)),
        "eq_band" => {
            if let Some(b) = parse_int(&param).filter(|b| (1..=10).contains(b)) {
                e.player.eq_bands[(b - 1) as usize] = pos;
                e.commands.push(Command::EqBand((b - 1) as usize, pos));
            }
        }
        "seek" if done => {
            let ms = (pos as i64 * e.player.length_ms.max(0) as i64 / 65535) as i32;
            e.commands.push(Command::Seek(ms));
        }
        _ => {}
    }
    if done {
        e.fire_named(id, "onSetFinalPosition", &[Value::Int(pos)]);
    }
}

pub fn touch_texts(e: &mut Engine) {
    let ids: Vec<ObjId> = (0..e.objs.len() as u32)
        .map(ObjId)
        .filter(|o| e.gui(*o).is_some_and(|g| g.tag == Tag::Text))
        .collect();
    for id in ids {
        e.touch(id);
    }
}

/// The player changed: scripts hear of it, bound widgets follow.
pub fn set_player(e: &mut Engine, new: PlayerState) {
    let old = std::mem::replace(&mut e.player, new.clone());
    if old.status != new.status {
        let event = match (old.status, new.status) {
            (-1, 1) => "onResume",
            (_, 1) => "onPlay",
            (_, -1) => "onPause",
            _ => "onStop",
        };
        e.broadcast(event, &[], false);
    }
    if old.title != new.title || old.file != new.file {
        e.broadcast("onTitleChange", &[Value::str(&new.title)], false);
    }
    if old.info != new.info {
        e.broadcast("onInfoChange", &[Value::str(&new.info)], false);
    }
    if old.volume != new.volume {
        e.broadcast("onVolumeChanged", &[Value::Int(new.volume)], false);
    }
    if old.pan != new.pan {
        e.broadcast("onPanChanged", &[Value::Int(new.pan)], false);
    }
    for b in 0..10 {
        if old.eq_bands[b] != new.eq_bands[b] {
            e.broadcast("onEqBandChanged", &[Value::Int(b as i32), Value::Int(new.eq_bands[b])], false);
        }
    }
    if old.preamp != new.preamp {
        e.broadcast("onEqPreampChanged", &[Value::Int(new.preamp)], false);
    }
    if old.eq_on != new.eq_on {
        e.broadcast("onEqChanged", &[Value::bool(new.eq_on)], false);
    }
    // Bound widgets.
    let ids: Vec<ObjId> = (0..e.objs.len() as u32).map(ObjId).filter(|o| e.gui(*o).is_some()).collect();
    for id in ids {
        let Some(g) = e.gui(id) else { continue };
        match g.tag {
            Tag::Slider if !g.pressed => {
                let action = g.get("action").to_ascii_lowercase();
                let param = g.get("param").to_ascii_lowercase();
                let pos = match action.as_str() {
                    "volume" => Some(new.volume),
                    "pan" => Some(new.pan),
                    "seek" => Some(if new.length_ms > 0 { (new.position_ms as i64 * 65535 / new.length_ms as i64) as i32 } else { 0 }),
                    "eq_preamp" => Some(new.preamp),
                    "eq_band" if param == "preamp" => Some(new.preamp),
                    "eq_band" => parse_int(&param).filter(|b| (1..=10).contains(b)).map(|b| new.eq_bands[(b - 1) as usize]),
                    _ => None,
                };
                if let Some(p) = pos
                    && p != g.pos
                {
                    if let Some(g) = e.gui_mut(id) {
                        g.pos = p;
                    }
                    e.touch(id);
                    if e.listened(id) && action != "seek" {
                        e.fire_named(id, "onPostedPosition", &[Value::Int(p)]);
                    }
                }
            }
            Tag::Status | Tag::ProgressGrid if old.status != new.status || old.position_ms != new.position_ms => e.touch(id),
            Tag::Text if !g.get("display").is_empty() => e.touch(id),
            Tag::NStates => {
                let action = g.get("action").to_ascii_lowercase();
                let vals = g.get("cfgvals").to_owned();
                let n = g.int("nstates", 2);
                let value = match action.as_str() {
                    "toggle_repeat" => Some(new.repeat),
                    "toggle_shuffle" => Some(new.shuffle as i32),
                    _ => None,
                };
                if let Some(v) = value {
                    let state = (0..n)
                        .find(|i| vals.split(';').nth(*i as usize).and_then(parse_int).unwrap_or(*i) == v)
                        .unwrap_or(0);
                    if state != g.state {
                        if let Some(g) = e.gui_mut(id) {
                            g.state = state;
                            g.activated = state != 0;
                            g.rev += 1;
                        }
                        e.touch(id);
                    }
                }
            }
            _ => {}
        }
    }
    refresh_toggles(e);
}

/// A group made by a script, held aside until `init` gives it a parent.
pub fn new_detached(e: &mut Engine, def: &str) -> Option<ObjId> {
    e.model.groupdef_node(def)?;
    let limbo = match e.limbo {
        Some(l) if e.alive(l) => l,
        _ => {
            let mut g = Gui::new(Tag::Group, vec![("id".into(), "_limbo".into())]);
            g.rect = [0, 0, 320, 200];
            g.visible = false;
            let l = e.create(registry().class("Group"), Kind::Gui(Box::new(g)));
            e.limbo = Some(l);
            l
        }
    };
    instance_group(e, limbo, def, Vec::new(), false, 0)
}

/// Moves `g` (and its subtree) under `parent`.
pub fn reparent(e: &mut Engine, g: ObjId, parent: ObjId) {
    if let Some(old) = e.gui(g).and_then(|x| x.parent)
        && let Some(o) = e.gui_mut(old)
    {
        o.children.retain(|c| *c != g);
    }
    let (layout, container) = e.gui(parent).map(|p| (p.layout, p.container)).unwrap_or((None, None));
    if let Some(p) = e.gui_mut(parent) {
        p.children.push(g);
    }
    if let Some(x) = e.gui_mut(g) {
        x.parent = Some(parent);
    }
    for d in descendants(e, g) {
        if let Some(x) = e.gui_mut(d) {
            x.layout = layout;
            x.container = container;
        }
        e.touch(d);
    }
    relayout(e, g);
    e.touch(parent);
}

/// The objects shown inside a layout, for tests and lookups.
pub fn descendants(e: &Engine, root: ObjId) -> Vec<ObjId> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(o) = stack.pop() {
        out.push(o);
        if let Some(g) = e.gui(o) {
            stack.extend(g.children.iter().rev());
        }
    }
    out
}
