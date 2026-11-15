//! A modern skin running: its objects (windows, widgets, timers, lists),
//! its scripts and the bytecode interpreter that runs them, and the events
//! between the two. The engine knows nothing of the UI toolkit: the UI
//! reads what changed (`take_dirty`) and reports input; the player is
//! reached through `PlayerState` and the `Command`s the engine queues.

pub mod gui;
mod natives;

use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

pub use gui::{Container, Gui};

/// The text a text object shows now.
pub fn natives_display_text(e: &Engine, id: ObjId) -> String {
    natives::display_text(e, id)
}

use super::{
    maki::{self, Loaded, ObjId, Ty, Value, members, registry},
    model::Model,
};

/// What the player is doing, as scripts and widgets read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerState {
    /// 1 playing, 0 stopped, -1 paused.
    pub status: i32,
    pub position_ms: i32,
    pub length_ms: i32,
    /// 0..255.
    pub volume: i32,
    /// -127..127.
    pub pan: i32,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub file: String,
    pub info: String,
    pub bitrate: i32,
    pub samplerate: i32,
    /// -127..127.
    pub eq_bands: [i32; 10],
    pub preamp: i32,
    pub eq_on: bool,
    pub shuffle: bool,
    /// 0 off, 1 all, -1 track.
    pub repeat: i32,
    pub vu: (i32, i32),
}

/// What the skin asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Eject,
    Seek(i32),
    Volume(i32),
    Pan(i32),
    EqBand(usize, i32),
    Preamp(i32),
    EqOn(bool),
    Shuffle(bool),
    Repeat(i32),
    /// Closes the player (the main container closed).
    ClosePlayer,
    Minimize,
    /// Opens the app's own window for a component (playlist, library...).
    OpenMain,
    /// Opens the app's library (a media library button).
    OpenLibrary,
    Menu(String),
    Message(String),
    OpenUrl(String),
}

/// A value on the operand stack, with where it was read from.
#[derive(Clone, Debug)]
struct Entry {
    v: Value,
    lv: LRef,
}

#[derive(Clone, Debug)]
enum LRef {
    None,
    Var(u16, u32),
    Member(ObjId, u16, Rc<str>, Ty),
}

pub struct Timer {
    pub delay: i32,
    pub running: bool,
    pub due: f64,
}

pub struct PopItem {
    pub id: i32,
    pub text: String,
    pub checked: bool,
    pub disabled: bool,
    pub sub: Option<ObjId>,
    pub separator: bool,
}

pub enum Kind {
    System(u16),
    Gui(Box<Gui>),
    Container(Box<Container>),
    Timer(Timer),
    List(Vec<Value>),
    Map(HashMap<(i32, i32), i32>),
    Popup(Vec<PopItem>),
    ConfigItem(String),
    ConfigAttr(String, String),
    CfgGroup(String),
    Plain,
}

pub struct Obj {
    pub class: u16,
    listeners: Vec<(u16, u32)>,
    members: Vec<(u16, Rc<str>, Value)>,
    pub kind: Kind,
}

struct Script {
    l: Loaded,
    code: Rc<[u8]>,
    /// Handlers by variable: (lower-case member name, code offset).
    events: HashMap<u32, Vec<(Rc<str>, u32)>>,
    system: ObjId,
    group: Option<ObjId>,
    param: String,
    instantiated: Vec<ObjId>,
    loaded: bool,
    alive: bool,
    name: String,
}

pub struct Engine {
    pub model: Rc<Model>,
    objs: Vec<Option<Obj>>,
    scripts: Vec<Script>,
    stack: Vec<Entry>,
    complete: bool,
    /// Whether the last `fire` was ended by `complete;`.
    pub last_complete: bool,
    pub containers: Vec<ObjId>,
    pub player: PlayerState,
    pub commands: Vec<Command>,
    dirty: BTreeSet<ObjId>,
    /// Containers whose windows (shown, layout) changed.
    pub windows_dirty: bool,
    pub now: f64,
    /// `getPrivateString` and friends.
    pub store: HashMap<String, String>,
    pub store_dirty: bool,
    pub active_window: Option<ObjId>,
    depth: u32,
    pub errors: Vec<String>,
    pub mouse: (i32, i32),
    /// The layout the pointer is over (its window), if any: where `mouse` is.
    pub mouse_layout: Option<ObjId>,
    /// Holds groups scripts made before they are attached.
    limbo: Option<ObjId>,
}

const MAX_STEPS: u32 = 2_000_000;

impl Engine {
    pub fn new(model: Rc<Model>) -> Self {
        Self {
            model,
            objs: Vec::new(),
            scripts: Vec::new(),
            stack: Vec::new(),
            complete: false,
            last_complete: false,
            containers: Vec::new(),
            player: PlayerState { volume: 200, eq_on: true, ..PlayerState::default() },
            commands: Vec::new(),
            dirty: BTreeSet::new(),
            windows_dirty: true,
            now: 0.0,
            store: HashMap::new(),
            store_dirty: false,
            active_window: None,
            depth: 0,
            errors: Vec::new(),
            mouse: (0, 0),
            mouse_layout: None,
            limbo: None,
        }
    }

    // --- Objects --------------------------------------------------------------

    pub fn create(&mut self, class: u16, kind: Kind) -> ObjId {
        let id = ObjId(self.objs.len() as u32);
        self.objs.push(Some(Obj { class, listeners: Vec::new(), members: Vec::new(), kind }));
        id
    }

    pub fn alive(&self, id: ObjId) -> bool {
        matches!(self.objs.get(id.0 as usize), Some(Some(_)))
    }

    pub fn obj(&self, id: ObjId) -> Option<&Obj> {
        self.objs.get(id.0 as usize).and_then(Option::as_ref)
    }

    pub fn obj_mut(&mut self, id: ObjId) -> Option<&mut Obj> {
        self.objs.get_mut(id.0 as usize).and_then(Option::as_mut)
    }

    pub fn class_of(&self, id: ObjId) -> u16 {
        self.obj(id).map_or(0, |o| o.class)
    }

    pub fn class_is(&self, id: ObjId, name: &str) -> bool {
        let r = registry();
        self.obj(id).is_some_and(|o| r.is_a(o.class, r.class(name)))
    }

    pub fn gui(&self, id: ObjId) -> Option<&Gui> {
        match &self.obj(id)?.kind {
            Kind::Gui(g) => Some(g),
            _ => None,
        }
    }

    pub fn gui_mut(&mut self, id: ObjId) -> Option<&mut Gui> {
        match &mut self.obj_mut(id)?.kind {
            Kind::Gui(g) => Some(g),
            _ => None,
        }
    }

    pub fn container(&self, id: ObjId) -> Option<&Container> {
        match &self.obj(id)?.kind {
            Kind::Container(c) => Some(c),
            _ => None,
        }
    }

    pub fn container_mut(&mut self, id: ObjId) -> Option<&mut Container> {
        match &mut self.obj_mut(id)?.kind {
            Kind::Container(c) => Some(c),
            _ => None,
        }
    }

    /// Destroys an object (and a GUI object's children).
    pub fn destroy(&mut self, id: ObjId) {
        let children = self.gui(id).map(|g| g.children.clone()).unwrap_or_default();
        for c in children {
            self.destroy(c);
        }
        if let Some(parent) = self.gui(id).and_then(|g| g.parent)
            && let Some(p) = self.gui_mut(parent)
        {
            p.children.retain(|c| *c != id);
            self.dirty.insert(parent);
        }
        if let Some(slot) = self.objs.get_mut(id.0 as usize) {
            *slot = None;
        }
        self.dirty.remove(&id);
    }

    /// Marks a GUI object for the UI to read again.
    pub fn touch(&mut self, id: ObjId) {
        self.dirty.insert(id);
    }

    /// The objects changed since the last call.
    pub fn take_dirty(&mut self) -> Vec<ObjId> {
        std::mem::take(&mut self.dirty).into_iter().filter(|id| self.alive(*id)).collect()
    }

    // --- Scripts ----------------------------------------------------------------

    /// Loads script `bytes` for `group` (none for a top-level script), and
    /// runs its `onScriptLoaded`. Returns the script's index.
    pub fn load_script(&mut self, name: &str, bytes: &[u8], group: Option<ObjId>, param: &str) -> Option<u16> {
        let program = match maki::binary::parse(bytes) {
            Ok(p) => p,
            Err(e) => {
                self.errors.push(format!("{name}: {e}"));
                return None;
            }
        };
        let l = Loaded::new(program);
        let s = self.scripts.len() as u16;
        let system = self.create(registry().class("System"), Kind::System(s));
        let mut events: HashMap<u32, Vec<(Rc<str>, u32)>> = HashMap::new();
        for e in &l.program.events {
            if let Some(Some((m, _))) = l.methods.get(e.method as usize) {
                let name: Rc<str> = Rc::from(members()[*m as usize].lower.as_str());
                events.entry(e.var).or_default().push((name, e.offset));
            }
        }
        let code: Rc<[u8]> = Rc::from(l.program.code.as_slice());
        let statics: Vec<(u32, Ty, bool)> = l
            .vars
            .iter()
            .enumerate()
            .map(|(i, v)| (i as u32, v.ty, v.is_static || (l.program.version < 0x17 && i == 0)))
            .collect();
        self.scripts.push(Script {
            l,
            code,
            events,
            system,
            group,
            param: param.to_owned(),
            instantiated: Vec::new(),
            loaded: false,
            alive: true,
            name: name.to_owned(),
        });
        // Var 0 and the predeclared singletons.
        let system_class = registry().class("System");
        for (i, ty, is_static) in statics {
            let Ty::Obj(class) = ty else { continue };
            if i == 0 || (is_static && class == system_class) {
                self.set_var(s, i, Value::obj(system));
            } else if is_static {
                let o = self.instantiate(s, class);
                self.set_var(s, i, Value::Obj(o));
            }
        }
        self.fire_named(system, "onScriptLoaded", &[]);
        self.scripts[s as usize].loaded = true;
        Some(s)
    }

    /// Unloads scripts of `group` (when it is destroyed).
    pub fn unload_scripts(&mut self, group: ObjId) {
        for s in 0..self.scripts.len() {
            if self.scripts[s].alive && self.scripts[s].group == Some(group) {
                let system = self.scripts[s].system;
                if self.scripts[s].loaded {
                    self.fire_named(system, "onScriptUnloading", &[]);
                }
                self.scripts[s].alive = false;
                for o in std::mem::take(&mut self.scripts[s].instantiated) {
                    self.destroy(o);
                }
            }
        }
    }

    pub fn script_count(&self) -> usize {
        self.scripts.len()
    }

    /// Fires a System event in every script (load order, or the reverse
    /// for keys and layouts).
    pub fn broadcast(&mut self, event: &str, args: &[Value], newest_first: bool) -> bool {
        let mut systems: Vec<ObjId> =
            self.scripts.iter().filter(|s| s.alive && s.loaded).map(|s| s.system).collect();
        if newest_first {
            systems.reverse();
        }
        for sys in systems {
            self.fire_named(sys, event, args);
            if newest_first && self.last_complete {
                return true;
            }
        }
        false
    }

    // --- Variables and assignment -------------------------------------------------

    fn coerce(&self, v: Value, ty: Ty) -> Value {
        match ty {
            Ty::Obj(class) => {
                let o = v.as_obj().filter(|o| self.alive(*o));
                match o {
                    Some(o) if class == 0 || registry().is_a(self.class_of(o), class) => Value::obj(o),
                    Some(o) => {
                        // A widget held through a class it does not have.
                        let r = registry();
                        log::debug!(
                            "maki: a {} assigned to a {} variable",
                            r.names[self.class_of(o) as usize],
                            r.names[class as usize]
                        );
                        Value::null()
                    }
                    None => Value::null(),
                }
            }
            Ty::Void => v,
            _ => v.convert(ty),
        }
    }

    fn set_var(&mut self, s: u16, i: u32, v: Value) -> Value {
        let Some(var) = self.scripts[s as usize].l.vars.get(i as usize) else { return Value::Void };
        let (ty, global, template, is_template) = (var.ty, var.global, var.template, var.is_template);
        let old = var.value.as_obj();
        let nv = self.coerce(v, ty);
        if matches!(ty, Ty::Obj(_)) && global && !is_template {
            let new = nv.as_obj();
            if old != new {
                if let Some(o) = old
                    && let Some(obj) = self.obj_mut(o)
                {
                    obj.listeners.retain(|l| *l != (s, i));
                }
                if let Some(o) = new {
                    let mut regs = vec![(s, i)];
                    let mut t = template;
                    let mut guard = 0;
                    while let Some(tv) = t
                        && guard < 16
                    {
                        regs.push((s, tv));
                        t = self.scripts[s as usize].l.vars.get(tv as usize).and_then(|v| v.template);
                        guard += 1;
                    }
                    if let Some(obj) = self.obj_mut(o) {
                        for r in regs {
                            if !obj.listeners.contains(&r) {
                                obj.listeners.push(r);
                            }
                        }
                    }
                }
            }
        }
        self.scripts[s as usize].l.vars[i as usize].value = nv.clone();
        nv
    }

    fn assign(&mut self, lv: &LRef, v: Value) -> Value {
        match lv {
            LRef::Var(s, i) => self.set_var(*s, *i, v),
            LRef::Member(o, s, name, ty) => {
                let nv = self.coerce(v, *ty);
                if let Some(obj) = self.obj_mut(*o) {
                    match obj.members.iter_mut().find(|(ms, n, _)| ms == s && n == name) {
                        Some(m) => m.2 = nv.clone(),
                        None => obj.members.push((*s, name.clone(), nv.clone())),
                    }
                }
                nv
            }
            LRef::None => v,
        }
    }

    fn static_type(&self, lv: &LRef) -> Option<Ty> {
        match lv {
            LRef::Var(s, i) => self.scripts[*s as usize].l.vars.get(*i as usize).map(|v| v.ty),
            LRef::Member(_, _, _, ty) => Some(*ty),
            LRef::None => None,
        }
    }

    // --- Events ---------------------------------------------------------------------

    /// Fires event `name` on `o`: every handler subscribed runs, in order,
    /// until one says `complete;`. Returns the last handler's value.
    pub fn fire_named(&mut self, o: ObjId, name: &str, args: &[Value]) -> Value {
        let Some(obj) = self.obj(o) else { return Value::Void };
        if obj.listeners.is_empty() {
            self.last_complete = false;
            return Value::Void;
        }
        let lower = name.to_ascii_lowercase();
        let regs = obj.listeners.clone();
        let saved = self.complete;
        self.complete = false;
        let mut last = Value::Void;
        'outer: for (s, v) in regs {
            let script = &self.scripts[s as usize];
            if !script.alive {
                continue;
            }
            let handlers: Vec<u32> = script
                .events
                .get(&v)
                .map(|hs| hs.iter().filter(|(n, _)| **n == *lower).map(|(_, off)| *off).collect())
                .unwrap_or_default();
            for off in handlers {
                let template = self.scripts[s as usize].l.vars[v as usize].is_template;
                let held = template.then(|| self.scripts[s as usize].l.vars[v as usize].value.clone());
                if template {
                    self.scripts[s as usize].l.vars[v as usize].value = Value::obj(o);
                }
                last = self.run_handler(s, off, args);
                if let Some(h) = held {
                    self.scripts[s as usize].l.vars[v as usize].value = h;
                }
                if self.complete {
                    break 'outer;
                }
            }
        }
        self.last_complete = self.complete;
        self.complete = saved;
        last
    }

    /// Whether any script listens to `o`.
    pub fn listened(&self, o: ObjId) -> bool {
        self.obj(o).is_some_and(|obj| !obj.listeners.is_empty())
    }

    /// Whether a script listens to the pointer on `o` (a click, a button, a
    /// hover): what makes it take the pointer. An animation's `onStop` does not.
    pub fn listens_pointer(&self, o: ObjId) -> bool {
        let Some(obj) = self.obj(o) else { return false };
        obj.listeners.iter().any(|(s, v)| {
            let script = &self.scripts[*s as usize];
            script.alive
                && script.events.get(v).is_some_and(|hs| {
                    hs.iter().any(|(n, _)| {
                        n.starts_with("onleft")
                            || n.starts_with("onright")
                            || n.starts_with("onmouse")
                            || n.starts_with("onenter")
                            || n.starts_with("onleave")
                            || n.starts_with("ondrag")
                            || n.contains("click")
                            || n.contains("wheel")
                    })
                })
        })
    }

    // --- The interpreter -----------------------------------------------------------

    fn push(&mut self, v: Value) {
        self.stack.push(Entry { v, lv: LRef::None });
    }

    fn pop(&mut self) -> Entry {
        self.stack.pop().unwrap_or(Entry { v: Value::Void, lv: LRef::None })
    }

    fn guru(&mut self, s: u16, msg: &str) {
        let text = format!("{}: {msg}", self.scripts[s as usize].name);
        log::debug!("maki: {text}");
        if self.errors.len() < 200 {
            self.errors.push(text);
        }
    }

    /// Runs the handler at `offset` of script `s` with `args`; returns its value.
    pub fn run_handler(&mut self, s: u16, offset: u32, args: &[Value]) -> Value {
        if self.depth > 64 {
            self.guru(s, "events nested too deep");
            return Value::Void;
        }
        self.depth += 1;
        let base = self.stack.len();
        for a in args.iter().rev() {
            self.push(a.clone());
        }
        let code = self.scripts[s as usize].code.clone();
        let mut ip = offset as usize;
        let mut calls: Vec<usize> = Vec::new();
        let mut steps = 0u32;
        let rd32 = |at: usize| -> i32 {
            code.get(at..at + 4).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        loop {
            steps += 1;
            if steps > MAX_STEPS {
                self.guru(s, "script ran too long");
                break;
            }
            let Some(&op) = code.get(ip) else {
                self.guru(s, "ran off the end of the code");
                break;
            };
            ip += 1;
            match op {
                0x00 => {}
                0x01 => {
                    let v = rd32(ip) as u32;
                    ip += 4;
                    let value = self.scripts[s as usize].l.vars.get(v as usize).map(|x| x.value.clone()).unwrap_or_default();
                    self.stack.push(Entry { v: value, lv: LRef::Var(s, v) });
                }
                0x02 => {
                    self.pop();
                }
                0x03 => {
                    let v = rd32(ip) as u32;
                    ip += 4;
                    let e = self.pop();
                    self.set_var(s, v, e.v);
                }
                0x08..=0x0D => {
                    let b = self.pop().v;
                    let a = self.pop().v;
                    let r = compare(op, &a, &b);
                    self.push(Value::Int(r as i32));
                }
                0x10 | 0x11 => {
                    let rel = rd32(ip);
                    ip += 4;
                    let c = self.pop().v.raw_nonzero();
                    if (op == 0x10) != c {
                        ip = (ip as i64 + rel as i64) as usize;
                    }
                }
                0x12 => {
                    let rel = rd32(ip);
                    ip += 4;
                    ip = (ip as i64 + rel as i64) as usize;
                }
                0x18 | 0x70 => {
                    let m = rd32(ip) as u32;
                    ip += 4;
                    let explicit = if op == 0x70 {
                        let n = code.get(ip).copied().unwrap_or(0);
                        ip += 1;
                        Some(n as usize)
                    } else {
                        let next = rd32(ip) as u32;
                        if next >> 16 == 0xFFFF {
                            ip += 4;
                            Some((next & 0xFFFF) as usize)
                        } else {
                            None
                        }
                    };
                    let method = self.scripts[s as usize].l.methods.get(m as usize).copied().flatten();
                    let n = explicit.unwrap_or_else(|| method.map_or(0, |(_, n)| n as usize));
                    let mut args = Vec::with_capacity(n);
                    for _ in 0..n {
                        args.push(self.pop().v);
                    }
                    let target = self.pop().v.as_obj().filter(|o| self.alive(*o));
                    let r = match (target, method) {
                        (None, _) => {
                            let name = self.scripts[s as usize].l.program.methods.get(m as usize).map(|m| m.name.clone()).unwrap_or_default();
                            self.guru(s, &format!("null object called ({name})"));
                            Value::Int(0)
                        }
                        (Some(_), None) => Value::Int(0),
                        (Some(o), Some((member, _))) => self.call(s, o, member, &args),
                    };
                    self.push(r);
                }
                0x19 => {
                    let rel = rd32(ip);
                    ip += 4;
                    if calls.len() > 512 {
                        self.guru(s, "calls nested too deep");
                        break;
                    }
                    calls.push(ip);
                    ip = (ip as i64 + rel as i64) as usize;
                }
                0x20 | 0x21 => match calls.pop() {
                    Some(back) => ip = back,
                    None => break,
                },
                0x28 => self.complete = true,
                0x30 => {
                    let val = self.pop().v;
                    let target = self.pop();
                    let nv = self.assign(&target.lv, val);
                    self.push(nv);
                }
                0x38..=0x3B => {
                    let e = self.pop();
                    let old = e.v.clone();
                    let up = op == 0x38 || op == 0x3A;
                    let new = match &old {
                        Value::Int(i) => Value::Int(if up { i.wrapping_add(1) } else { i.wrapping_sub(1) }),
                        Value::Float(f) => Value::Float(if up { f + 1.0 } else { f - 1.0 }),
                        Value::Double(d) => Value::Double(if up { d + 1.0 } else { d - 1.0 }),
                        Value::Bool(_) => Value::Bool(up as i32),
                        _ => {
                            self.guru(s, "increment of a non-number");
                            old.clone()
                        }
                    };
                    let stored = self.assign(&e.lv, new);
                    self.push(if op <= 0x39 { old } else { stored });
                }
                0x40 => {
                    let b = self.pop().v;
                    let a = self.pop().v;
                    let r = if let Value::Str(bs) = &b {
                        Value::str(format!("{}{}", a.as_string(), bs))
                    } else if let Value::Str(as_) = &a {
                        Value::str(format!("{}{}", as_, b.as_string()))
                    } else {
                        Value::Double(a.as_f64() + b.as_f64())
                    };
                    self.push(r);
                }
                0x41..=0x43 => {
                    let b = self.pop().v.as_f64();
                    let a = self.pop().v.as_f64();
                    let r = match op {
                        0x41 => a - b,
                        0x42 => a * b,
                        _ if b == 0.0 => {
                            self.guru(s, "division by zero");
                            0.0
                        }
                        _ => a / b,
                    };
                    self.push(Value::Double(r));
                }
                0x44 | 0x48 | 0x49 | 0x4D | 0x58 | 0x59 => {
                    let b = self.pop().v.as_int();
                    let a = self.pop().v;
                    let ai = a.as_int();
                    let r = match op {
                        0x44 => {
                            if b == 0 {
                                self.guru(s, "modulo by zero");
                                0
                            } else {
                                ai.wrapping_rem(b)
                            }
                        }
                        0x48 => ai & b,
                        0x49 => ai | b,
                        0x4D => ai ^ b,
                        0x58 => ai.wrapping_shl(b as u32),
                        _ => ai.wrapping_shr(b as u32),
                    };
                    self.push(a.int_like(r));
                }
                0x4A => {
                    let a = self.pop().v;
                    let r = match &a {
                        Value::Str(st) => st.is_empty(),
                        Value::Obj(o) => o.is_none(),
                        v => !v.as_bool(),
                    };
                    self.push(Value::bool(r));
                }
                0x4B => {
                    let a = self.pop().v;
                    let r = a.int_like(!a.as_int());
                    self.push(r);
                }
                0x4C => {
                    let a = self.pop().v;
                    let r = match a {
                        Value::Int(i) => Value::Int(i.wrapping_neg()),
                        Value::Float(f) => Value::Float(-f),
                        Value::Double(d) => Value::Double(-d),
                        Value::Bool(b) => Value::Bool(b),
                        other => {
                            self.guru(s, "negation of a non-number");
                            other
                        }
                    };
                    self.push(r);
                }
                0x50 | 0x51 => {
                    let b = self.pop().v.as_bool();
                    let a = self.pop().v.as_bool();
                    self.push(Value::bool(if op == 0x50 { a && b } else { a || b }));
                }
                0x60 => {
                    let n = rd32(ip) as u32;
                    ip += 4;
                    let class = if n >= 0x10000 {
                        match self.scripts[s as usize].l.vars.get((n - 0x10000) as usize).map(|v| v.ty) {
                            Some(Ty::Obj(c)) => c,
                            _ => 0,
                        }
                    } else {
                        self.scripts[s as usize].l.local_class(n)
                    };
                    let o = self.instantiate(s, class);
                    self.push(Value::Obj(o));
                }
                0x61 => {
                    let e = self.pop();
                    if let Some(Ty::Obj(class)) = self.static_type(&e.lv)
                        && instantiable(class)
                        && let Some(o) = e.v.as_obj()
                    {
                        self.assign(&e.lv, Value::null());
                        for sc in &mut self.scripts {
                            sc.instantiated.retain(|x| *x != o);
                        }
                        self.destroy(o);
                    }
                    self.stack.push(e);
                }
                0x68 => {
                    let ty_n = rd32(ip) as u32;
                    ip += 4;
                    let ty = match ty_n {
                        2 => Ty::Int,
                        3 => Ty::Float,
                        4 => Ty::Double,
                        5 => Ty::Bool,
                        6 => Ty::Str,
                        n if n >= 0x100 => Ty::Obj(self.scripts[s as usize].l.local_class(n)),
                        _ => Ty::Void,
                    };
                    let name: Rc<str> = Rc::from(self.pop().v.as_string().to_ascii_lowercase().as_str());
                    let obj = self.pop().v.as_obj().filter(|o| self.alive(*o));
                    match obj {
                        Some(o) => {
                            let current = self
                                .obj(o)
                                .and_then(|x| x.members.iter().find(|(ms, n, _)| *ms == s && *n == name).map(|m| m.2.clone()))
                                .unwrap_or_else(|| default_of(ty));
                            self.stack.push(Entry { v: current, lv: LRef::Member(o, s, name, ty) });
                        }
                        None => {
                            self.guru(s, "member of a null object");
                            self.push(default_of(ty));
                        }
                    }
                }
                other => {
                    self.guru(s, &format!("unknown opcode {other:#x} at {:#x}", ip - 1));
                    break;
                }
            }
        }
        let r = if self.stack.len() > base { self.pop().v } else { Value::Void };
        self.stack.truncate(base);
        self.depth -= 1;
        r
    }

    /// Creates an object of `class` for `NEW` (non-widget classes only).
    fn instantiate(&mut self, s: u16, class: u16) -> Option<ObjId> {
        if !instantiable(class) {
            return None;
        }
        let name = registry().names[class as usize];
        let kind = match name {
            "Timer" => Kind::Timer(Timer { delay: 1000, running: false, due: 0.0 }),
            "List" | "BitList" => Kind::List(Vec::new()),
            "Map" => Kind::Map(HashMap::new()),
            "PopupMenu" => Kind::Popup(Vec::new()),
            _ => Kind::Plain,
        };
        let o = self.create(class, kind);
        self.scripts[s as usize].instantiated.push(o);
        Some(o)
    }

    /// Calls member `member` of `o`: an event is fired, a method runs its native.
    fn call(&mut self, s: u16, o: ObjId, member: u16, args: &[Value]) -> Value {
        let m = &members()[member as usize];
        if m.event {
            return self.fire_named(o, m.name, args);
        }
        let class = registry().names[m.class as usize];
        natives::call(self, s, o, class, &m.lower, args)
    }

    // --- Time --------------------------------------------------------------------------

    /// Advances time to `now` (ms): timers fire, animations step.
    pub fn tick(&mut self, now: f64) {
        self.now = now;
        let due: Vec<ObjId> = self
            .objs
            .iter()
            .enumerate()
            .filter_map(|(i, o)| match o {
                Some(Obj { kind: Kind::Timer(t), .. }) if t.running && t.due <= now => Some(ObjId(i as u32)),
                _ => None,
            })
            .collect();
        for id in due {
            if let Some(Obj { kind: Kind::Timer(t), .. }) = self.obj_mut(id) {
                t.due = now + t.delay.max(10) as f64;
            }
            self.fire_named(id, "onTimer", &[]);
        }
        gui::step_animations(self, now);
    }

    // --- Script context ----------------------------------------------------------------

    fn script_group(&self, s: u16) -> Option<ObjId> {
        self.scripts[s as usize].group
    }

    fn script_param(&self, s: u16) -> String {
        self.scripts[s as usize].param.clone()
    }

    fn adopt(&mut self, s: u16, o: ObjId) {
        self.scripts[s as usize].instantiated.push(o);
    }
}

fn compare(op: u8, a: &Value, b: &Value) -> bool {
    use std::cmp::Ordering::*;
    match op {
        0x08 => a.equals(b),
        0x09 => match (a, b) {
            (Value::Str(_), Value::Str(_)) => !a.equals(b),
            _ => !a.equals(b),
        },
        _ => match a.compare(b) {
            Some(o) => match op {
                0x0A => o == Greater,
                0x0B => o != Less,
                0x0C => o == Less,
                _ => o != Greater,
            },
            None => false,
        },
    }
}

fn default_of(ty: Ty) -> Value {
    match ty {
        Ty::Int => Value::Int(0),
        Ty::Float => Value::Float(0.0),
        Ty::Double => Value::Double(0.0),
        Ty::Bool => Value::Bool(0),
        Ty::Str => Value::str(""),
        Ty::Obj(_) => Value::null(),
        Ty::Void => Value::Void,
    }
}

fn instantiable(class: u16) -> bool {
    matches!(
        registry().names[class as usize],
        "Timer" | "List" | "BitList" | "Map" | "PopupMenu" | "Region" | "File" | "XmlDoc" | "Config" | "WinampConfig" | "PlEdit" | "PlDir" | "Application"
    )
}

#[cfg(test)]
mod tests;
