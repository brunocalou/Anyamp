//! MAKI, the modern skins' compiled scripts: their file format, values,
//! the standard classes they call into, and loading a script against them.

pub mod binary;
pub mod std_table;
pub mod value;

use std::{collections::HashMap, sync::OnceLock};

pub use binary::Program;
pub use value::{ObjId, Ty, Value};

/// The standard classes by index, with their members resolved.
pub struct Registry {
    pub names: Vec<&'static str>,
    lower: HashMap<String, u16>,
    by_guid: HashMap<String, u16>,
    pub parent: Vec<Option<u16>>,
    /// Members by class: lower-case name → member index.
    members: Vec<HashMap<String, u16>>,
}

/// A member of a standard class.
pub struct Member {
    pub class: u16,
    pub name: &'static str,
    pub lower: String,
    pub nparams: u8,
    pub event: bool,
}

/// Members of the classes skins declare in their own headers (`config.mi`,
/// `winampconfig.mi`, `pldir.mi`): (class, name, parameters, event).
const EXTRA_MEMBERS: &[(&str, &str, u8, bool)] = &[
    ("Config", "newItem", 2, false),
    ("Config", "getItem", 1, false),
    ("Config", "getItemByGuid", 1, false),
    ("ConfigItem", "getAttribute", 1, false),
    ("ConfigItem", "newAttribute", 2, false),
    ("ConfigItem", "getGuid", 0, false),
    ("ConfigItem", "getName", 0, false),
    ("ConfigAttribute", "getParentItem", 0, false),
    ("ConfigAttribute", "getAttributeName", 0, false),
    ("ConfigAttribute", "setData", 1, false),
    ("ConfigAttribute", "getData", 0, false),
    ("ConfigAttribute", "onDataChanged", 0, true),
    ("WinampConfig", "getGroup", 1, false),
    ("WinampConfigGroup", "getBool", 1, false),
    ("WinampConfigGroup", "setBool", 2, false),
    ("WinampConfigGroup", "getInt", 1, false),
    ("WinampConfigGroup", "setInt", 2, false),
    ("WinampConfigGroup", "getString", 1, false),
    ("WinampConfigGroup", "setString", 2, false),
    ("PlEdit", "showCurrentlyPlayingTrack", 0, false),
    ("PlEdit", "showTrack", 1, false),
    ("PlEdit", "getNumTracks", 0, false),
    ("PlEdit", "getCurrentIndex", 0, false),
    ("PlEdit", "getNumSelectedTracks", 0, false),
    ("PlEdit", "getNextSelectedTrack", 1, false),
    ("PlEdit", "getTitle", 1, false),
    ("PlEdit", "getLength", 1, false),
    ("PlEdit", "getExtendedInfo", 2, false),
    ("PlEdit", "getMetaData", 2, false),
    ("PlEdit", "getFileName", 1, false),
    ("PlEdit", "getRating", 1, false),
    ("PlEdit", "setRating", 2, false),
    ("PlEdit", "playTrack", 1, false),
    ("PlEdit", "removeTrack", 1, false),
    ("PlEdit", "moveTo", 2, false),
    ("PlEdit", "enqueueFile", 1, false),
    ("PlEdit", "clear", 0, false),
    ("PlEdit", "onPleditModified", 0, true),
    ("PlDir", "showCurrentlyPlayingEntry", 0, false),
    ("PlDir", "getNumItems", 0, false),
    ("PlDir", "getItemName", 1, false),
    ("PlDir", "playItem", 1, false),
    ("PlDir", "enqueueItem", 1, false),
    ("PlDir", "renameItem", 2, false),
    ("PlDir", "removeItem", 1, false),
    ("PlDir", "refresh", 0, false),
    ("PlDir", "onPlDirChanged", 0, true),
    ("Application", "getVersionString", 0, false),
    ("Application", "getVersionNumber", 0, false),
    ("Application", "getCommandLine", 0, false),
    ("Application", "getApplicationPath", 0, false),
    ("Application", "getSettingsPath", 0, false),
];

static REGISTRY: OnceLock<(Registry, Vec<Member>)> = OnceLock::new();

fn build() -> (Registry, Vec<Member>) {
    let mut r = Registry {
        names: Vec::new(),
        lower: HashMap::new(),
        by_guid: HashMap::new(),
        parent: Vec::new(),
        members: Vec::new(),
    };
    for (i, (name, guid, _)) in std_table::CLASSES.iter().enumerate() {
        r.names.push(name);
        r.lower.insert(name.to_ascii_lowercase(), i as u16);
        r.by_guid.insert(guid.to_ascii_uppercase(), i as u16);
        r.members.push(HashMap::new());
    }
    r.lower.insert("component".into(), r.lower["windowholder"]);
    for (_, _, parent) in std_table::CLASSES {
        r.parent.push(r.lower.get(&parent.to_ascii_lowercase()).copied());
    }
    let mut members = Vec::new();
    for (class, name, nparams, event) in std_table::MEMBERS.iter().chain(EXTRA_MEMBERS) {
        let Some(&c) = r.lower.get(&class.to_ascii_lowercase()) else { continue };
        let lower = name.to_ascii_lowercase();
        r.members[c as usize].entry(lower.clone()).or_insert(members.len() as u16);
        members.push(Member { class: c, name, lower, nparams: *nparams, event: *event });
    }
    (r, members)
}

pub fn registry() -> &'static Registry {
    &REGISTRY.get_or_init(build).0
}

pub fn members() -> &'static [Member] {
    &REGISTRY.get_or_init(build).1
}

impl Registry {
    /// A class by name (any case).
    pub fn class(&self, name: &str) -> u16 {
        self.lower.get(&name.to_ascii_lowercase()).copied().unwrap_or(0)
    }

    pub fn by_guid(&self, guid: &str) -> Option<u16> {
        self.by_guid.get(&guid.to_ascii_uppercase()).copied()
    }

    /// Whether `class` is `ancestor` or derives from it.
    pub fn is_a(&self, class: u16, ancestor: u16) -> bool {
        let mut c = Some(class);
        while let Some(k) = c {
            if k == ancestor {
                return true;
            }
            c = self.parent[k as usize];
        }
        false
    }

    /// Member `name` of `class` or the nearest ancestor declaring it.
    pub fn member(&self, class: u16, name: &str) -> Option<u16> {
        let lower = name.to_ascii_lowercase();
        let mut c = Some(class);
        while let Some(k) = c {
            if let Some(&m) = self.members[k as usize].get(&lower) {
                return Some(m);
            }
            c = self.parent[k as usize];
        }
        None
    }
}

/// A variable slot.
#[derive(Clone, Debug)]
pub struct Var {
    pub ty: Ty,
    /// For an object of a script-defined class: its template variable.
    pub template: Option<u32>,
    pub is_template: bool,
    pub global: bool,
    pub is_static: bool,
    pub value: Value,
}

/// A script loaded against the standard classes.
pub struct Loaded {
    pub program: Program,
    /// Methods by local index: (member, parameter count).
    pub methods: Vec<Option<(u16, u8)>>,
    pub vars: Vec<Var>,
    /// The host class of local class number `n` (`NEW`, `UMV`).
    pub classes: Vec<u16>,
}

impl Loaded {
    /// Resolves `program`'s classes, methods and variables.
    pub fn new(program: Program) -> Self {
        let reg = registry();
        let legacy = program.version < 0x16;
        let classes: Vec<u16> = if legacy {
            let mut v = vec![0u16; 64];
            for (n, name) in binary::LEGACY_CLASSES {
                v[*n as usize] = reg.class(name);
            }
            v
        } else {
            program
                .classes
                .iter()
                .map(|g| {
                    reg.by_guid(g).unwrap_or_else(|| {
                        log::debug!("maki: unknown class {g}");
                        0
                    })
                })
                .collect()
        };
        let class_of = |n: u32| -> u16 {
            let i = if legacy { n } else { n.wrapping_sub(0x100) };
            classes.get(i as usize).copied().unwrap_or(0)
        };
        let methods = program
            .methods
            .iter()
            .map(|m| {
                let class = class_of(m.class);
                let found = reg.member(class, &m.name);
                if found.is_none() {
                    log::debug!("maki: unbound method {}.{}", reg.names[class as usize], m.name);
                }
                found.map(|i| (i, members()[i as usize].nparams))
            })
            .collect();
        let templates: Vec<u32> = program
            .vars
            .iter()
            .filter(|v| v.ty >= 0x10000)
            .map(|v| v.ty - 0x10000)
            .collect();
        let base_ty = |mut t: u32| -> Ty {
            let mut guard = 0;
            while t >= 0x10000 && guard < 32 {
                t = program.vars.get((t - 0x10000) as usize).map_or(0, |v| v.ty);
                guard += 1;
            }
            match t {
                2 => Ty::Int,
                3 => Ty::Float,
                4 => Ty::Double,
                5 => Ty::Bool,
                6 => Ty::Str,
                t if !legacy && t >= 0x100 => Ty::Obj(class_of(t)),
                t if legacy && t >= 7 => Ty::Obj(class_of(t)),
                _ => Ty::Void,
            }
        };
        let mut vars: Vec<Var> = program
            .vars
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let ty = base_ty(v.ty);
                let value = match ty {
                    Ty::Int => Value::Int(v.raw as i32),
                    Ty::Bool => Value::Bool(v.raw as i32),
                    Ty::Float => Value::Float(f32::from_bits(v.raw)),
                    Ty::Double => Value::Double(f32::from_bits(v.raw) as f64),
                    Ty::Str => Value::str(""),
                    Ty::Obj(_) => Value::null(),
                    Ty::Void => Value::Void,
                };
                Var {
                    ty,
                    template: (v.ty >= 0x10000).then(|| v.ty - 0x10000),
                    is_template: templates.contains(&(i as u32)),
                    global: v.global,
                    is_static: v.is_static,
                    value,
                }
            })
            .collect();
        for (var, text) in &program.strings {
            vars[*var as usize].value = Value::str(text);
        }
        Self { program, methods, vars, classes }
    }

    /// The host class of a `NEW`/`UMV` operand.
    pub fn local_class(&self, n: u32) -> u16 {
        let legacy = self.program.version < 0x16;
        let i = if !legacy && n >= 0x100 { n - 0x100 } else { n };
        self.classes.get(i as usize).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_inherited_members() {
        let r = registry();
        let button = r.class("Button");
        let m = r.member(button, "onLeftButtonDown").expect("inherited");
        assert_eq!(r.names[members()[m as usize].class as usize], "GuiObject");
        assert!(r.is_a(r.class("Layout"), r.class("GuiObject")));
        assert_eq!(members()[r.member(r.class("System"), "getToken").unwrap() as usize].nparams, 3);
    }

    #[test]
    fn loads_headamps_scripts() {
        let Ok(home) = std::env::var("HOME") else { return };
        let Ok(bytes) = std::fs::read(format!("{home}/Downloads/HeadAMP.wal")) else { return };
        let skin = crate::wal::archive::Archive::read(&bytes).unwrap();
        for name in skin.names().filter(|n| n.ends_with(".maki")).cloned().collect::<Vec<_>>() {
            let p = binary::parse(skin.get("", &name).unwrap()).unwrap();
            let l = Loaded::new(p);
            let unbound = l.methods.iter().filter(|m| m.is_none()).count();
            assert_eq!(unbound, 0, "{name}");
            assert_eq!(l.vars[0].ty, Ty::Obj(registry().class("System")));
        }
    }

    /// Every script of every skin in `$WAL_CORPUS` loads with its methods bound.
    #[test]
    fn loads_the_corpus() {
        let Ok(dir) = std::env::var("WAL_CORPUS") else { return };
        let mut unbound = Vec::new();
        let mut scripts = 0;
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let Ok(bytes) = std::fs::read(entry.path()) else { continue };
            let Ok(skin) = crate::wal::archive::Archive::read(&bytes) else { continue };
            for name in skin.names().filter(|n| n.ends_with(".maki")).cloned().collect::<Vec<_>>() {
                let p = match binary::parse(skin.get("", &name).unwrap()) {
                    Ok(p) => p,
                    Err(e) => {
                        unbound.push(format!("{:?} {name}: {e}", entry.file_name()));
                        continue;
                    }
                };
                scripts += 1;
                let l = Loaded::new(p.clone());
                for (i, m) in l.methods.iter().enumerate() {
                    if m.is_none() {
                        unbound.push(format!("{:?} {name}: {} (class {})", entry.file_name(), p.methods[i].name, p.methods[i].class));
                    }
                }
            }
        }
        eprintln!("{scripts} scripts");
        assert!(unbound.is_empty(), "{}", unbound.join("\n"));
    }
}
