//! What a command of the user's own has to tell: one board for the pill at rest and one for the health island.
//! The command prints JSON: `{"work": board, "health": board}`, each `{"title", "label", "level", "sections", "links"}`.
use serde::Deserialize;

/// How well something is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Good,
    Warn,
    Bad,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Row {
    pub text: String,
    pub sub: String,
    /// Short, at the right edge.
    pub side: String,
    pub level: Level,
    /// What a click opens; see `target`.
    pub open: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Section {
    pub title: String,
    pub note: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Link {
    pub label: String,
    pub open: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Board {
    /// What its panel is called; empty: the name it has anyway.
    pub title: String,
    /// What the bar says.
    pub label: String,
    pub level: Level,
    pub sections: Vec<Section>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Boards {
    pub work: Board,
    pub health: Board,
}

/// Longer than any line that is shown.
const LONGEST: usize = 300;

pub fn read(json: &str) -> Option<Boards> {
    let mut b: Boards = serde_json::from_str(json).ok()?;
    for b in [&mut b.work, &mut b.health] {
        shorten(&mut b.label, 40);
        shorten(&mut b.title, 40);
        b.sections.truncate(8);
        for s in &mut b.sections {
            s.rows.truncate(20);
            shorten(&mut s.title, 60);
            shorten(&mut s.note, 80);
            for r in &mut s.rows {
                shorten(&mut r.text, LONGEST);
                shorten(&mut r.sub, LONGEST);
                shorten(&mut r.side, 24);
                r.open = target(&r.open);
            }
        }
        b.links.truncate(3);
        for l in &mut b.links {
            shorten(&mut l.label, 30);
            l.open = target(&l.open);
        }
        b.links.retain(|l| !l.open.is_empty());
    }
    Some(b)
}

/// One line, of so many characters at most.
fn shorten(s: &mut String, most: usize) {
    if s.contains(char::is_control) {
        *s = s.replace(char::is_control, " ");
    }
    if let Some((at, _)) = s.char_indices().nth(most) {
        s.truncate(at);
    }
}

/// Notes, pages, pages of the Windows settings and what lies on a drive. Anything else opens nothing.
fn target(s: &str) -> String {
    let drive = matches!(s.as_bytes(), [d, b':', b'\\', ..] if d.is_ascii_alphabetic());
    let known = drive || ["obsidian://", "https://", "ms-settings:"].iter().any(|p| s.starts_with(p));
    if known {
        s.into()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_read() {
        let rows = r#"[{"text": "a\nb", "side": "Today", "level": "bad", "open": "C:\\a.md"}]"#;
        let links = r#"[{"label": "x", "open": "cmd"}]"#;
        let json = format!(r#"{{"work": {{"title": "Mine", "label": "3 need you", "level": "warn", "sections": [{{"title": "Due", "rows": {rows}}}], "links": {links}}}}}"#);
        let b = read(&json).unwrap();
        assert_eq!((b.work.label.as_str(), b.work.level), ("3 need you", Level::Warn));
        assert_eq!(b.work.title, "Mine");
        let r = &b.work.sections[0].rows[0];
        assert_eq!((r.text.as_str(), r.level, r.open.as_str()), ("a b", Level::Bad, "C:\\a.md"));
        assert!(b.work.links.is_empty(), "nothing to open, nothing to click");
        assert_eq!(b.health, Board::default());
        assert_eq!(read("no answer"), None);
    }

    #[test]
    fn an_unknown_level_is_none() {
        assert_eq!(read(r#"{"health": {"level": "purple"}}"#).unwrap().health.level, Level::None);
    }

    #[test]
    fn only_harmless_targets() {
        for good in ["obsidian://open?path=a", "https://example.com", "C:\\", "ms-settings:storagesense"] {
            assert_eq!(target(good), good);
        }
        for bad in ["", "calc.exe", "http://example.com", "file://x", "\\\\server\\share", "1:\\x"] {
            assert_eq!(target(bad), "");
        }
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        let mut s = "ż".repeat(50);
        shorten(&mut s, 40);
        assert_eq!(s.chars().count(), 40);
    }
}
