//! Reading a compiled MAKI script (`.maki`): its header, class table,
//! imported methods, variables with their initial values, string
//! constants, event bindings and bytecode. Little-endian throughout.

/// A class GUID as text (`{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`, upper case).
pub fn guid_text(b: &[u8]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

/// A variable's record.
#[derive(Clone, Debug, PartialEq)]
pub struct VarDef {
    /// Basic type (0..8), `0x100 + class`, or `0x10000 + template var`.
    pub ty: u32,
    /// The payload's first 4 bytes, as written.
    pub raw: u32,
    pub global: bool,
    pub is_static: bool,
}

/// An imported method: its declared class (local index) and name.
#[derive(Clone, Debug, PartialEq)]
pub struct MethodDef {
    pub class: u32,
    pub name: String,
}

/// An event binding: when `method` fires on `var`'s object, run `offset`.
#[derive(Clone, Debug, PartialEq)]
pub struct EventDef {
    pub var: u32,
    pub method: u32,
    pub offset: u32,
}

/// A script, as compiled.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub version: u32,
    /// Class GUIDs as text, by local index.
    pub classes: Vec<String>,
    pub methods: Vec<MethodDef>,
    pub vars: Vec<VarDef>,
    /// Initial strings: (var, text).
    pub strings: Vec<(u32, String)>,
    pub events: Vec<EventDef>,
    pub code: Vec<u8>,
}

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.at..self.at + n).ok_or("truncated script")?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn count(&mut self, item_size: usize) -> Result<usize, String> {
        let n = self.u32()? as usize;
        if n.saturating_mul(item_size) > self.b.len() {
            return Err("bad table size".into());
        }
        Ok(n)
    }
}

/// Legacy (0x15) class numbers, by their names in the class table.
pub const LEGACY_CLASSES: &[(u32, &str)] = &[
    (7, "Object"), (8, "System"), (9, "Container"), (10, "Layout"), (11, "Button"), (12, "Slider"), (13, "Text"),
    (14, "Layer"), (15, "AnimatedLayer"), (16, "Vis"), (17, "WindowHolder"), (18, "ToggleButton"), (19, "Timer"),
    (20, "Layer"), (21, "GuiObject"), (22, "AnimatedLayer"), (23, "Browser"), (24, "Edit"), (25, "Map"),
    (26, "PopupMenu"), (27, "Title"), (28, "ComponentBucket"), (29, "Status"), (30, "Region"), (32, "List"),
    (33, "BitList"), (34, "EqVis"),
];

/// Reads a `.maki` file.
pub fn parse(bytes: &[u8]) -> Result<Program, String> {
    let mut c = Cursor { b: bytes, at: 0 };
    if c.take(2)? != b"FG" {
        return Err("not a MAKI script".into());
    }
    c.take(2)?;
    let version = c.u32()?;
    if !(0x15..=0x17).contains(&version) {
        return Err(format!("unsupported MAKI version {version:#x}"));
    }
    let mut p = Program { version, ..Program::default() };
    if version >= 0x16 {
        let n = c.count(16)?;
        for _ in 0..n {
            p.classes.push(guid_text(c.take(16)?));
        }
    }
    let n = c.count(6)?;
    for _ in 0..n {
        let class = c.u32()?;
        let len = c.u16()? as usize;
        let name = String::from_utf8_lossy(c.take(len)?).into_owned();
        if name.is_empty() {
            return Err("empty method name".into());
        }
        p.methods.push(MethodDef { class, name });
    }
    let record = if version >= 0x17 { 14 } else { 13 };
    let n = c.count(record)?;
    for _ in 0..n {
        let ty = c.u32()?;
        let raw = c.u32()?;
        c.u32()?;
        let global = c.u8()? != 0;
        let is_static = if version >= 0x17 { c.u8()? != 0 } else { false };
        p.vars.push(VarDef { ty, raw, global, is_static });
    }
    let n = c.count(6)?;
    for _ in 0..n {
        let var = c.u32()?;
        let len = c.u16()? as usize;
        let text = String::from_utf8_lossy(c.take(len)?).into_owned();
        if var as usize >= p.vars.len() {
            return Err("string for a missing variable".into());
        }
        p.strings.push((var, text));
    }
    let n = c.count(12)?;
    for _ in 0..n {
        let e = EventDef { var: c.u32()?, method: c.u32()?, offset: c.u32()? };
        if e.var as usize >= p.vars.len() || e.method as usize >= p.methods.len() {
            return Err("bad event binding".into());
        }
        p.events.push(e);
    }
    let size = c.u32()? as usize;
    p.code = c.take(size)?.to_vec();
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_read_in_struct_layout() {
        let bytes = [0x71, 0x49, 0x65, 0x51, 0x87, 0x0D, 0x51, 0x4A, 0x91, 0xE3, 0xA6, 0xB5, 0x32, 0x35, 0xF3, 0xE7];
        assert_eq!(guid_text(&bytes), "{51654971-0D87-4A51-91E3-A6B53235F3E7}");
    }

    #[test]
    fn reads_headamps_scripts() {
        let Ok(home) = std::env::var("HOME") else { return };
        let Ok(bytes) = std::fs::read(format!("{home}/Downloads/HeadAMP.wal")) else { return };
        let skin = crate::wal::archive::Archive::read(&bytes).unwrap();
        let mut read = 0;
        for name in skin.names().filter(|n| n.ends_with(".maki")).cloned().collect::<Vec<_>>() {
            let p = parse(skin.get("", &name).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!p.classes.is_empty(), "{name}");
            read += 1;
        }
        assert!(read >= 4);
    }
}
