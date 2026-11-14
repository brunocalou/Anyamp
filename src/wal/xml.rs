//! A forgiving XML reader for modern Winamp skins. Skin XML is often not
//! well-formed: included files are fragments with many top-level elements,
//! attributes may be unquoted, `&` appears bare, tags close out of order
//! or not at all, and names differ in case. This reader builds a tree
//! anyway: element and attribute names are lower-cased, entities are
//! decoded where they are known, and a stray closing tag closes the nearest
//! open element of that name.

use std::collections::HashMap;

/// An element: its lower-cased name, attributes (lower-cased keys, in
/// document order) and children.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    /// The text directly inside it, trimmed (`<name>HeadAMP</name>`).
    pub text: String,
}

impl Node {
    /// Attribute `key` (lower-case).
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Attribute `key`, or "".
    pub fn get(&self, key: &str) -> &str {
        self.attr(key).unwrap_or("")
    }

    /// Sets attribute `key` (lower-case), replacing it if present.
    pub fn set(&mut self, key: &str, value: &str) {
        match self.attrs.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value.to_owned(),
            None => self.attrs.push((key.to_owned(), value.to_owned())),
        }
    }

    /// The attributes as a map.
    pub fn attr_map(&self) -> HashMap<String, String> {
        self.attrs.iter().cloned().collect()
    }
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|e| e + 1);
        match end.filter(|e| rest.as_bytes().get(*e) == Some(&b';')) {
            Some(e) => {
                let entity = &rest[1..e];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => entity[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                match decoded {
                    Some(c) => {
                        out.push(c);
                        rest = &rest[e + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &rest[1..];
                    }
                }
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    fn starts(&self, pat: &str) -> bool {
        self.s[self.at..].starts_with(pat.as_bytes())
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    fn skip_past(&mut self, pat: &str) {
        match find(&self.s[self.at..], pat.as_bytes()) {
            Some(i) => self.at += i + pat.len(),
            None => self.at = self.s.len(),
        }
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while self.peek().is_some_and(|c| !c.is_ascii_whitespace() && !b"/>=\"'<".contains(&c)) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.at]).to_ascii_lowercase()
    }

    fn value(&mut self) -> String {
        match self.peek() {
            Some(q @ (b'"' | b'\'')) => {
                self.at += 1;
                let start = self.at;
                while self.peek().is_some_and(|c| c != q) {
                    self.at += 1;
                }
                let v = String::from_utf8_lossy(&self.s[start..self.at]).into_owned();
                self.at = (self.at + 1).min(self.s.len());
                decode_entities(&v)
            }
            _ => {
                // Unquoted: up to whitespace or the tag's end.
                let start = self.at;
                while self.peek().is_some_and(|c| !c.is_ascii_whitespace() && c != b'>' && !(c == b'/' && self.s.get(self.at + 1) == Some(&b'>'))) {
                    self.at += 1;
                }
                decode_entities(&String::from_utf8_lossy(&self.s[start..self.at]))
            }
        }
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Parses `text` into its top-level elements.
pub fn parse(text: &str) -> Vec<Node> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut r = Reader { s: text.as_bytes(), at: 0 };
    // The open elements; index 0 is a synthetic root.
    let mut stack: Vec<Node> = vec![Node::default()];
    while r.at < r.s.len() {
        if r.peek() != Some(b'<') {
            let start = r.at;
            while r.peek().is_some_and(|c| c != b'<') {
                r.at += 1;
            }
            let t = decode_entities(String::from_utf8_lossy(&r.s[start..r.at]).trim());
            if !t.is_empty()
                && let Some(top) = stack.last_mut()
            {
                if !top.text.is_empty() {
                    top.text.push(' ');
                }
                top.text.push_str(&t);
            }
            continue;
        }
        if r.starts("<!--") {
            r.skip_past("-->");
            continue;
        }
        if r.starts("<![CDATA[") {
            r.at += 9;
            let start = r.at;
            r.skip_past("]]>");
            let t = String::from_utf8_lossy(&r.s[start..r.at.saturating_sub(3)]).trim().to_owned();
            if let Some(top) = stack.last_mut() {
                top.text.push_str(&t);
            }
            continue;
        }
        if r.starts("<?") || r.starts("<!") {
            r.skip_past(">");
            continue;
        }
        if r.starts("</") {
            r.at += 2;
            let name = r.name();
            r.skip_past(">");
            // Close the nearest open element of that name, and any left
            // open inside it.
            if let Some(i) = stack.iter().rposition(|n| n.name == name)
                && i > 0
            {
                while stack.len() > i {
                    let done = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(done);
                }
            }
            continue;
        }
        // An opening tag.
        r.at += 1;
        let name = r.name();
        if name.is_empty() {
            continue;
        }
        let mut node = Node { name, ..Node::default() };
        let mut self_closing = false;
        loop {
            r.skip_ws();
            match r.peek() {
                None => break,
                Some(b'>') => {
                    r.at += 1;
                    break;
                }
                Some(b'/') => {
                    r.at += 1;
                    if r.peek() == Some(b'>') {
                        r.at += 1;
                        self_closing = true;
                        break;
                    }
                }
                Some(b'<') => break,
                Some(_) => {
                    let key = r.name();
                    if key.is_empty() {
                        r.at += 1;
                        continue;
                    }
                    r.skip_ws();
                    let value = if r.peek() == Some(b'=') {
                        r.at += 1;
                        r.skip_ws();
                        r.value()
                    } else {
                        String::new()
                    };
                    node.set(&key, &value);
                }
            }
        }
        if self_closing {
            stack.last_mut().unwrap().children.push(node);
        } else {
            stack.push(node);
        }
    }
    while stack.len() > 1 {
        let done = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(done);
    }
    stack.pop().unwrap().children
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fragments_with_many_roots() {
        let nodes = parse("<a x=\"1\"/>\n<!-- c --><B Y='2'><c/></b>");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].get("x"), "1");
        assert_eq!(nodes[1].name, "b");
        assert_eq!(nodes[1].get("y"), "2");
        assert_eq!(nodes[1].children[0].name, "c");
    }

    #[test]
    fn tolerates_what_winamp_tolerated() {
        let nodes = parse("<layer id=bg x=10 image=\"a&b\" ghost /><group id=\"g\"><layer id=\"in\"></group>");
        assert_eq!(nodes[0].get("id"), "bg");
        assert_eq!(nodes[0].get("x"), "10");
        assert_eq!(nodes[0].get("image"), "a&b");
        assert_eq!(nodes[0].attr("ghost"), Some(""));
        // An unclosed child closes with its parent.
        assert_eq!(nodes[1].children[0].get("id"), "in");
    }

    #[test]
    fn keeps_text_and_entities() {
        let nodes = parse("<?xml version=\"1.0\"?><skininfo><name>Head &amp; AMP</name></skininfo>");
        assert_eq!(nodes[0].children[0].text, "Head & AMP");
    }
}
