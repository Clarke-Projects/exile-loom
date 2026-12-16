//! Typed lossless edits for common visual effects and conservative preview.
use super::{Action, Decision, Directive, Document, Severity, op};
use std::fmt;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Color {
    Red,
    Green,
    Blue,
    Brown,
    White,
    Yellow,
    Cyan,
    Grey,
    Orange,
    Pink,
    Purple,
}
impl Color {
    pub const ALL: [Self; 11] = [
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::Brown,
        Self::White,
        Self::Yellow,
        Self::Cyan,
        Self::Grey,
        Self::Orange,
        Self::Pink,
        Self::Purple,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Brown => "Brown",
            Self::White => "White",
            Self::Yellow => "Yellow",
            Self::Cyan => "Cyan",
            Self::Grey => "Grey",
            Self::Orange => "Orange",
            Self::Pink => "Pink",
            Self::Purple => "Purple",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shape {
    Circle,
    Diamond,
    Hexagon,
    Square,
    Star,
    Triangle,
    Cross,
    Kite,
    Pentagon,
    UpsideDownHouse,
}
impl Shape {
    pub const ALL: [Self; 10] = [
        Self::Circle,
        Self::Diamond,
        Self::Hexagon,
        Self::Square,
        Self::Star,
        Self::Triangle,
        Self::Cross,
        Self::Kite,
        Self::Pentagon,
        Self::UpsideDownHouse,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Circle => "Circle",
            Self::Diamond => "Diamond",
            Self::Hexagon => "Hexagon",
            Self::Square => "Square",
            Self::Star => "Star",
            Self::Triangle => "Triangle",
            Self::Cross => "Cross",
            Self::Kite => "Kite",
            Self::Pentagon => "Pentagon",
            Self::UpsideDownHouse => "UpsideDownHouse",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IconSize {
    Large = 0,
    Medium = 1,
    Small = 2,
}
/// Keep is distinct from explicit off; earlier matching Continue rules are not removed.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub enum Edit<T> {
    #[default]
    Keep,
    Apply(T),
    Remove,
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Style {
    pub beam: Edit<(Color, bool)>,
    pub icon: Edit<(IconSize, Color, Shape)>,
    pub font: Edit<u8>,
    pub border: Edit<[u8; 4]>,
    pub text: Edit<[u8; 4]>,
    pub background: Edit<[u8; 4]>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    UnknownRule,
    Malformed,
    Duplicate(String),
    Range,
    InvalidBase,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownRule => "The selected rule no longer exists.",
            Self::Malformed => "Correct source syntax errors before using the visual editor.",
            Self::Duplicate(n) => {
                return write!(
                    f,
                    "The rule contains multiple {n} directives. Resolve the duplicate manually."
                );
            }
            Self::Range => "The value is outside the supported filter rule range.",
            Self::InvalidBase => "Expected a verified exact base name for a new rule.",
        })
    }
}
impl std::error::Error for Error {}
fn replacement(edit: &Style) -> Result<Vec<(&'static str, Edit<String>)>, Error> {
    fn map<T>(e: Edit<T>, f: impl FnOnce(T) -> String) -> Edit<String> {
        match e {
            Edit::Keep => Edit::Keep,
            Edit::Remove => Edit::Remove,
            Edit::Apply(v) => Edit::Apply(f(v)),
        }
    }
    let rgb = |v: [u8; 4]| format!("{} {} {} {}", v[0], v[1], v[2], v[3]);
    if matches!(edit.font,Edit::Apply(v) if !(18..=45).contains(&v)) {
        return Err(Error::Range);
    }
    Ok(vec![
        (
            "PlayEffect",
            map(edit.beam, |(c, t)| {
                format!("{}{}", c.name(), if t { " Temp" } else { "" })
            }),
        ),
        (
            "MinimapIcon",
            map(edit.icon, |(sz, c, h)| {
                format!("{} {} {}", sz as u8, c.name(), h.name())
            }),
        ),
        ("SetFontSize", map(edit.font, |v| v.to_string())),
        ("SetBorderColor", map(edit.border, rgb)),
        ("SetTextColor", map(edit.text, rgb)),
        ("SetBackgroundColor", map(edit.background, rgb)),
    ])
}
/// Replace or remove only these exact recognized directive lines. Unknown
/// clauses, comments, BOM, line ending types and continuation order survive.
pub fn edit_style(d: &Document, rule_line: usize, changes: Style) -> Result<String, Error> {
    if d.lint(|_| true)
        .iter()
        .any(|d| d.severity == Severity::Error)
    {
        return Err(Error::Malformed);
    }
    let rule = d
        .blocks()
        .iter()
        .find(|r| r.line == rule_line)
        .ok_or(Error::UnknownRule)?;
    let raw: Vec<&str> = d.as_text().split_inclusive('\n').collect();
    let mut rewritten = std::collections::BTreeMap::new();
    let mut inserts = Vec::new();
    for (name, e) in replacement(&changes)? {
        if e == Edit::Keep {
            continue;
        }
        let existing = rule
            .directives
            .iter()
            .filter(|l| l.name == name)
            .collect::<Vec<_>>();
        let by_name = |e: &str| format!("{name} {e}");
        match existing.as_slice() {
            [line] => {
                let entry = raw[line.line - 1];
                let lead = entry.len() - entry.trim_start_matches([' ', '\t']).len();
                let content = entry.trim_end_matches(['\r', '\n']);
                let newline = &entry[content.len()..];
                // All controlled native style values are unquoted. If an opaque
                // legacy suffix contains a quote, refuse to guess at its comment.
                let tail = content.get(lead..).ok_or(Error::Malformed)?;
                if tail.contains('"') {
                    return Err(Error::Malformed);
                }
                let comment = tail.find('#').map(|i| &tail[i..]);
                let new = match e {
                    Edit::Apply(value) => format!(
                        "{}{}{}{newline}",
                        &entry[..lead],
                        by_name(&value),
                        comment.map(|s| format!(" {s}")).unwrap_or_default()
                    ),
                    Edit::Remove => comment
                        .map(|s| format!("{}{s}{newline}", &entry[..lead]))
                        .unwrap_or_default(),
                    Edit::Keep => unreachable!(),
                };
                rewritten.insert(line.line, new);
            }
            [] => {
                if let Edit::Apply(v) = e {
                    inserts.push(by_name(&v));
                }
            }
            _ => return Err(Error::Duplicate(name.into())),
        }
    }
    let before = rule
        .directives
        .iter()
        .find(|d| d.name == "Continue")
        .map(|d| d.line)
        .unwrap_or_else(|| rule.directives.last().map_or(rule.line, |d| d.line) + 1);
    let preferred = raw[rule.line - 1];
    let eol = if preferred.ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::new();
    for (i, s) in raw.iter().enumerate() {
        let line = i + 1;
        if line == before {
            for ins in &inserts {
                out.push_str("    ");
                out.push_str(ins);
                out.push_str(eol);
            }
        }
        if let Some(new) = rewritten.get(&line) {
            out.push_str(new);
        } else {
            out.push_str(s);
        }
    }
    if before == raw.len() + 1 && !inserts.is_empty() {
        if !out.ends_with('\n') {
            out.push_str(eol);
        }
        for ins in inserts {
            out.push_str("    ");
            out.push_str(&ins);
            out.push_str(eol);
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
}
impl Rarity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Magic => "Magic",
            Self::Rare => "Rare",
            Self::Unique => "Unique",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        [Self::Normal, Self::Magic, Self::Rare, Self::Unique]
            .into_iter()
            .find(|p| p.name() == s)
    }
}
#[derive(Default, Debug)]
pub struct Item<'a> {
    pub name: &'a str,
    pub rarity: Option<Rarity>,
    pub class: Option<&'a str>,
    pub item_level: Option<u16>,
    pub drop_level: Option<u16>,
    pub quality: Option<u16>,
    pub sockets: Option<u16>,
    pub identified: Option<bool>,
    pub corrupted: Option<bool>,
    pub mirrored: Option<bool>,
}
fn compare<T: Ord>(a: T, b: T, operator: Option<&str>) -> Option<bool> {
    Some(match operator.unwrap_or("=") {
        "=" | "==" => a == b,
        "!" | "!=" => a != b,
        "<" => a < b,
        ">" => a > b,
        "<=" => a <= b,
        ">=" => a >= b,
        _ => return None,
    })
}
fn test(item: &Item<'_>, d: &Directive) -> Option<bool> {
    let (operator, vals) = if d.args.first().is_some_and(|t| !t.quoted && op(&t.text)) {
        (Some(d.args[0].text.as_str()), &d.args[1..])
    } else {
        (None, &d.args[..])
    };
    let text = |actual: &str| {
        let exact = vals.iter().any(|v| actual == v.text);
        let contains = vals.iter().any(|v| actual.contains(&v.text));
        match operator {
            Some("==") => Some(exact),
            None | Some("=") => Some(contains),
            Some("!=" | "!") => Some(!contains),
            _ => None,
        }
    };
    let number = |actual: u16| compare(actual, vals.first()?.text.parse::<u16>().ok()?, operator);
    let boolean = |actual: bool| {
        compare(
            actual,
            match vals.first()?.text.as_str() {
                "True" => true,
                "False" => false,
                _ => return None,
            },
            operator,
        )
    };
    match d.name.as_str() {
        "BaseType" => text(item.name),
        "Class" => text(item.class?),
        "Rarity" => {
            let r = item.rarity?;
            if matches!(operator, Some("!" | "!=")) {
                Some(!vals.iter().any(|v| Rarity::parse(&v.text) == Some(r)))
            } else {
                Some(
                    vals.iter()
                        .filter_map(|v| Rarity::parse(&v.text))
                        .any(|v| compare(r, v, operator) == Some(true)),
                )
            }
        }
        "ItemLevel" => number(item.item_level?),
        "DropLevel" => number(item.drop_level?),
        "Quality" => number(item.quality?),
        "Sockets" => number(item.sockets?),
        "Identified" => boolean(item.identified?),
        "Corrupted" => boolean(item.corrupted?),
        "Mirrored" => boolean(item.mirrored?),
        _ => None,
    }
}
pub fn preview(d: &Document, i: &Item<'_>) -> Decision {
    d.evaluate(|r| test(i, r))
}
pub fn insert_base_rule(
    document: &str,
    exact_base: &str,
    verified: impl Fn(&str) -> bool,
    min_ilvl: Option<u16>,
    action: Action,
    palette: Style,
) -> Result<String, Error> {
    if exact_base.is_empty()
        || exact_base.len() > 256
        || exact_base.chars().any(|p| p == '"' || p.is_control())
        || !verified(exact_base)
    {
        return Err(Error::InvalidBase);
    }
    if min_ilvl.is_some_and(|v| !(1..=100).contains(&v)) {
        return Err(Error::Range);
    }
    let raw = document.strip_prefix('\u{feff}').unwrap_or(document);
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let mut output = if raw.len() == document.len() {
        String::new()
    } else {
        "\u{feff}".into()
    };
    let name = if action == Action::Show {
        "Show"
    } else {
        "Hide"
    };
    output.push_str(&format!("{name}{eol}    BaseType == \"{exact_base}\"{eol}    Rarity Normal Magic Rare{eol}    Corrupted False{eol}    Mirrored False{eol}"));
    if let Some(level) = min_ilvl {
        output.push_str(&format!("    ItemLevel >= {level}{eol}"));
    }
    for (n, e) in replacement(&palette)? {
        if let Edit::Apply(t) = e {
            output.push_str(&format!("    {n} {t}{eol}"));
        }
    }
    output.push_str(eol);
    output.push_str(raw);
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_keeps_comments_bom_and_other_blocks() {
        let source = "\u{feff}# notes\r\nShow # early\r\n    BaseType == \"Clasped Sceptre\"\r\n    PlayEffect Green # mine\r\n    Continue\r\nHide\r\n    Rarity Normal";
        let d = Document::parse(source);
        let text = edit_style(
            &d,
            2,
            Style {
                beam: Edit::Apply((Color::Cyan, true)),
                icon: Edit::Apply((IconSize::Medium, Color::Cyan, Shape::Triangle)),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            text,
            source.replace("Green # mine", "Cyan Temp # mine").replace(
                "    Continue",
                "    MinimapIcon 1 Cyan Triangle\r\n    Continue"
            )
        );
        let clean = edit_style(
            &Document::parse(&text),
            2,
            Style {
                beam: Edit::Remove,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(clean.contains("    # mine\r\n"));
        assert!(clean.ends_with("Hide\r\n    Rarity Normal"));
    }
    #[test]
    fn exact_base_priority_preview_respects_conditions() {
        let source = "Hide\n    Rarity < Unique\n";
        let t = insert_base_rule(
            source,
            "Clasped Sceptre",
            |n| n == "Clasped Sceptre",
            None,
            Action::Show,
            Style {
                beam: Edit::Apply((Color::Cyan, false)),
                ..Default::default()
            },
        )
        .unwrap();
        let d = Document::parse(&t);
        let i = Item {
            name: "Clasped Sceptre",
            rarity: Some(Rarity::Magic),
            corrupted: Some(false),
            mirrored: Some(false),
            ..Default::default()
        };
        assert_eq!(
            preview(&d, &i),
            Decision::Matched {
                line: 1,
                action: Action::Show
            }
        );
        let c = Item {
            corrupted: Some(true),
            ..i
        };
        assert!(matches!(
            preview(&d, &c),
            Decision::Matched {
                action: Action::Hide,
                ..
            }
        ));
        assert_eq!(
            preview(
                &d,
                &Item {
                    corrupted: None,
                    ..c
                }
            ),
            Decision::Indeterminate
        );
        assert!(
            insert_base_rule(
                source,
                "Apex Cleaver",
                |_| false,
                None,
                Action::Show,
                Style::default()
            )
            .is_err()
        );
    }
}
