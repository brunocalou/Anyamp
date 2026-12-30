//! A modern skin's files: the `.wal` zip read into memory, looked up by
//! path without regard to case or slash direction, and its XML with every
//! `<include>` expanded in place.

use std::{collections::HashMap, io::Read};

use super::xml::{self, Node};

/// The skin's files by normalized path (lower case, `/`, no `./`).
pub struct Archive {
    files: HashMap<String, Vec<u8>>,
}

/// `path` normalized: lower case, forward slashes, `.` and `..` resolved.
pub fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    for part in lower.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The directory of `path` (normalized), "" at the root.
pub fn dir_of(path: &str) -> String {
    let n = normalize(path);
    n.rsplit_once('/').map(|(d, _)| d.to_owned()).unwrap_or_default()
}

impl Archive {
    /// Reads a `.wal` zip. Skins packed inside a folder are read from it.
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("not a zip archive ({e})"))?;
        let mut files = HashMap::new();
        for i in 0..zip.len() {
            let Ok(mut file) = zip.by_index(i) else { continue };
            if file.is_dir() || file.size() > 32 << 20 {
                continue;
            }
            let Ok(name) = file.name().map(|n| normalize(&n)) else { continue };
            let mut data = Vec::with_capacity(file.size() as usize);
            if file.read_to_end(&mut data).is_ok() {
                files.insert(name, data);
            }
        }
        // A skin zipped with its folder: strip the folder.
        if !files.contains_key("skin.xml")
            && let Some(prefix) = files.keys().find(|k| k.ends_with("/skin.xml")).map(|k| k.trim_end_matches("skin.xml").to_owned())
        {
            files = files
                .into_iter()
                .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|k| (k.to_owned(), v)))
                .collect();
        }
        Ok(Self { files })
    }

    /// Whether it is a modern skin (it has a `skin.xml`).
    pub fn is_modern(&self) -> bool {
        self.files.contains_key("skin.xml")
    }

    /// File `path`, relative to `base` (a directory) or the skin's root.
    pub fn get(&self, base: &str, path: &str) -> Option<&[u8]> {
        let rel = normalize(&format!("{base}/{path}"));
        self.files
            .get(&rel)
            .or_else(|| self.files.get(&normalize(path)))
            .map(Vec::as_slice)
    }

    /// The path a lookup of `path` from `base` finds.
    pub fn resolve(&self, base: &str, path: &str) -> Option<String> {
        let rel = normalize(&format!("{base}/{path}"));
        if self.files.contains_key(&rel) {
            return Some(rel);
        }
        let root = normalize(path);
        self.files.contains_key(&root).then_some(root)
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.files.keys()
    }

    /// The XML of `path` with its includes expanded, each element tagged
    /// with the directory it came from (`_dir`), so its file references
    /// resolve the way Winamp's did.
    pub fn xml(&self, path: &str) -> Vec<Node> {
        let mut seen = Vec::new();
        self.xml_at("", path, &mut seen, 0)
    }

    fn xml_at(&self, base: &str, path: &str, seen: &mut Vec<String>, depth: usize) -> Vec<Node> {
        let Some(found) = self.resolve(base, path) else {
            log::warn!("wal: missing {path}");
            return Vec::new();
        };
        if depth > 16 || seen.contains(&found) {
            return Vec::new();
        }
        seen.push(found.clone());
        let text = String::from_utf8_lossy(&self.files[&found]).into_owned();
        let dir = dir_of(&found);
        let nodes = xml::parse(&text);
        let out = self.expand(&dir, nodes, seen, depth);
        seen.pop();
        out
    }

    fn expand(&self, dir: &str, nodes: Vec<Node>, seen: &mut Vec<String>, depth: usize) -> Vec<Node> {
        let mut out = Vec::new();
        for mut node in nodes {
            if node.name == "include" {
                let file = node.get("file").to_owned();
                out.extend(self.xml_at(dir, &file, seen, depth + 1));
                continue;
            }
            node.set("_dir", dir);
            node.children = self.expand(dir, std::mem::take(&mut node.children), seen, depth);
            out.push(node);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize("XML\\Player.xml"), "xml/player.xml");
        assert_eq!(normalize("./a/../b/C.png"), "b/c.png");
        assert_eq!(dir_of("xml/player.xml"), "xml");
        assert_eq!(dir_of("skin.xml"), "");
    }

    #[test]
    fn expands_headamps_includes() {
        let Ok(home) = std::env::var("HOME") else { return };
        let Ok(bytes) = std::fs::read(format!("{home}/Downloads/HeadAMP.wal")) else { return };
        let skin = Archive::read(&bytes).unwrap();
        assert!(skin.is_modern());
        let xml = skin.xml("skin.xml");
        let root = xml.iter().find(|n| n.name == "winampabstractionlayer").expect("root");
        assert!(root.children.iter().any(|n| n.name == "container" && n.get("id") == "main"));
        assert!(root.children.iter().any(|n| n.name == "elements"));
    }
}
