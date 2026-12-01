// A small strict JSON reader. It also remembers where each value stood in the text, so one part of
// a file can be changed without touching the rest. Anything doubtful (a key given twice, broken
// text, too deep) is refused as a whole.

const DEEPEST: usize = 64;

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Kind {
    Null,
    Bool(bool),
    Number(String),
    Text(String),
    List(Vec<Node>),
    Object(Vec<Member>),
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Node {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Member {
    pub start: usize, // where its key begins
    pub key: String,
    pub value: Node,
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        self.members().iter().find(|m| m.key == key).map(|m| &m.value)
    }
    pub fn members(&self) -> &[Member] {
        if let Kind::Object(members) = &self.kind { members } else { &[] }
    }
    pub fn list(&self) -> &[Node] {
        if let Kind::List(list) = &self.kind { list } else { &[] }
    }
    pub fn text(&self) -> Option<&str> {
        if let Kind::Text(text) = &self.kind { Some(text) } else { None }
    }
    /// Its own text member of that name.
    pub fn word(&self, key: &str) -> Option<&str> {
        self.get(key)?.text()
    }
}

/// The whole text as one value, or None if anything at all is wrong with it.
pub fn parse(text: &str) -> Option<Node> {
    let mut r = Reader { text, at: 0 };
    r.space();
    let node = r.value(0)?;
    r.space();
    (r.at == text.len()).then_some(node)
}

/// Text as JSON writes it, with its quotes.
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }
    fn take(&mut self, word: &str) -> Option<()> {
        self.text[self.at..].starts_with(word).then(|| self.at += word.len())
    }

    fn value(&mut self, depth: usize) -> Option<Node> {
        if depth > DEEPEST {
            return None;
        }
        let start = self.at;
        let kind = match self.peek()? {
            b'n' => self.take("null").map(|_| Kind::Null)?,
            b't' => self.take("true").map(|_| Kind::Bool(true))?,
            b'f' => self.take("false").map(|_| Kind::Bool(false))?,
            b'"' => Kind::Text(self.string()?),
            b'[' => {
                let mut list = Vec::new();
                self.at += 1;
                self.space();
                if self.peek()? == b']' {
                    self.at += 1;
                } else {
                    loop {
                        list.push(self.value(depth + 1)?);
                        if self.more(b']')? {
                            break;
                        }
                    }
                }
                Kind::List(list)
            }
            b'{' => {
                let mut members: Vec<Member> = Vec::new();
                self.at += 1;
                self.space();
                if self.peek()? == b'}' {
                    self.at += 1;
                } else {
                    loop {
                        let start = self.at;
                        let key = self.string()?;
                        if members.iter().any(|m| m.key == key) {
                            return None;
                        }
                        self.space();
                        self.take(":")?;
                        self.space();
                        members.push(Member { start, key, value: self.value(depth + 1)? });
                        if self.more(b'}')? {
                            break;
                        }
                    }
                }
                Kind::Object(members)
            }
            _ => self.number()?,
        };
        Some(Node { kind, start, end: self.at })
    }

    /// After an item: true at the end of the list, false at a comma (and moves past it).
    fn more(&mut self, close: u8) -> Option<bool> {
        self.space();
        let c = self.peek()?;
        self.at += 1;
        if c == close {
            return Some(true);
        }
        self.space();
        (c == b',').then_some(false)
    }

    fn digits(&mut self) -> Option<()> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        (self.at > start).then_some(())
    }

    fn number(&mut self) -> Option<Kind> {
        let start = self.at;
        let _ = self.take("-");
        if self.take("0").is_none() {
            self.digits()?;
        }
        if self.take(".").is_some() {
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        Some(Kind::Number(self.text[start..self.at].to_string()))
    }

    fn hex(&mut self) -> Option<u32> {
        let part = self.text.get(self.at..self.at + 4).filter(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))?;
        self.at += 4;
        u32::from_str_radix(part, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.take("\"")?;
        let mut out = String::new();
        loop {
            let c = self.text[self.at..].chars().next()?;
            self.at += c.len_utf8();
            match c {
                '"' => return Some(out),
                '\\' => {
                    let e = self.peek()?;
                    self.at += 1;
                    out.push(match e {
                        b'"' | b'\\' | b'/' => e as char,
                        b'b' => '\u{8}',
                        b'f' => '\u{C}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let first = self.hex()?;
                            let code = if (0xD800..0xDC00).contains(&first) {
                                self.take("\\u")?;
                                let second = self.hex().filter(|s| (0xDC00..0xE000).contains(s))?;
                                0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                            } else {
                                first
                            };
                            char::from_u32(code)? // half a pair alone is refused
                        }
                        _ => return None,
                    });
                }
                c if (c as u32) < 0x20 => return None,
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_is_right() {
        let text = " {\"a\": [1, -2.5e3, true, null, {}], \"b\\n\": \"x\\u00e9\\ud83d\\ude00\\\\\"} ";
        let node = parse(text).unwrap();
        assert_eq!(node.get("a").unwrap().list().len(), 5);
        assert_eq!(node.word("b\n"), Some("x\u{e9}\u{1F600}\\"));
        let a = node.get("a").unwrap();
        assert_eq!(&text[a.start..a.end], "[1, -2.5e3, true, null, {}]");
        assert_eq!(parse(&quoted("a\"\\\n\u{e9}")).unwrap().text(), Some("a\"\\\n\u{e9}"));
    }

    #[test]
    fn refuses_what_is_wrong() {
        for bad in ["", "{", "[1,]", "{\"a\":1,}", "{\"a\":1,\"a\":2}", "{a:1}", "01", "+1", "1.", "\"\\ud800\"", "\"\\ud800\\u0041\"", "\"\\x\"", "\"a\nb\"", "\"", "1 2", "nul", "{\"a\" 1}", "\"\\u12\"", "\"\\u00\u{e9}0\"", "[1 2]", "\u{FEFF}{}"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        assert!(parse(&"[".repeat(100_000)).is_none());
        assert!(parse(&format!("{}{}", "[".repeat(60), "]".repeat(60))).is_some());
    }
}
