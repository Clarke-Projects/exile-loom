//! Typed lossless edits for common visual effects and conservative preview.
use super::{Action, Block, Decision, Directive, Document, Severity, op};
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
/// Numbered alerts 1–16 and volume 0–300: official GGG item-filter reference.
/// Pinned PoE2 exports independently exercise IDs 1–6.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AlertSound {
    pub id: u8,
    pub volume: u16,
}
impl AlertSound {
    pub const MIN_ID: u8 = 1;
    pub const MAX_ID: u8 = 16;
    pub const MAX_VOLUME: u16 = 300;
    pub fn new(id: u8, volume: u16) -> Result<Self, Error> {
        if !(Self::MIN_ID..=Self::MAX_ID).contains(&id) || volume > Self::MAX_VOLUME {
            return Err(Error::Range);
        }
        Ok(Self { id, volume })
    }
    pub fn parse(args: &[&str]) -> Result<Self, Error> {
        let [id, volume] = args else {
            return Err(Error::Range);
        };
        Self::new(
            id.parse().map_err(|_| Error::Range)?,
            volume.parse().map_err(|_| Error::Range)?,
        )
    }
    pub fn value(self) -> String {
        format!("{} {}", self.id, self.volume)
    }
}
/// Explicit disabled is different from removing the directive (earlier rules may apply).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlertSetting {
    Numbered(AlertSound),
    Disabled,
}
impl AlertSetting {
    pub fn parse(args: &[&str]) -> Result<Self, Error> {
        match args {
            ["None"] => Ok(Self::Disabled),
            [id] => Ok(Self::Numbered(AlertSound::new(
                id.parse().map_err(|_| Error::Range)?,
                50,
            )?)),
            _ => Ok(Self::Numbered(AlertSound::parse(args)?)),
        }
    }
    fn value(self) -> Result<String, Error> {
        match self {
            Self::Disabled => Ok("None".into()),
            Self::Numbered(v) => Ok(AlertSound::new(v.id, v.volume)?.value()),
        }
    }
}
/// A custom alert is an owner-supplied relative filename list, never a filesystem operation.
/// The game chooses from semicolon-separated names. Relative basenames avoid traversal or network paths.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CustomSound {
    Files { names: String, volume: u16 },
    Disabled,
}
impl CustomSound {
    pub const DEFAULT_VOLUME: u16 = 100;
    pub fn new(names: &str, volume: u16) -> Result<Self, Error> {
        if names.len() > 512
            || volume > AlertSound::MAX_VOLUME
            || names.split(';').any(|name| {
                name.is_empty()
                    || name.trim() != name
                    || name.starts_with('.')
                    || name.contains(['/', '\\', ':', '"', '#'])
                    || name.chars().any(char::is_control)
            })
            || names == "None"
            || names.split(';').any(|n| n == "None")
        {
            return Err(Error::Rejected("Use owner-provided relative sound filenames (semicolon-separated), without paths or control characters; volume 0–300.".into()));
        }
        Ok(Self::Files {
            names: names.to_owned(),
            volume,
        })
    }
    pub fn parse(args: &[super::Token], optional: bool) -> Result<Self, Error> {
        let Some(file) = args.first().filter(|x| x.quoted) else {
            return Err(Error::Range);
        };
        if file.text == "None" && args.len() == 1 && !optional {
            return Ok(Self::Disabled);
        }
        let volume = match args.get(1) {
            None => Self::DEFAULT_VOLUME,
            Some(v) if !v.quoted && args.len() == 2 => v.text.parse().map_err(|_| Error::Range)?,
            _ => return Err(Error::Range),
        };
        Self::new(&file.text, volume)
    }
    pub(crate) fn value(&self, optional: bool) -> Result<String, Error> {
        match self {
            Self::Disabled if !optional => Ok("\"None\"".into()),
            Self::Disabled => Err(Error::Range),
            Self::Files { names, volume } => {
                Self::new(names, *volume)?;
                Ok(format!("\"{names}\" {volume}"))
            }
        }
    }
}
#[derive(Clone, Default, Debug, Eq, PartialEq)]
pub struct Style {
    pub beam: Edit<(Color, bool)>,
    pub icon: Edit<(IconSize, Color, Shape)>,
    pub font: Edit<u8>,
    pub border: Edit<[u8; 4]>,
    pub text: Edit<[u8; 4]>,
    pub background: Edit<[u8; 4]>,
    pub alert: Edit<AlertSetting>,
    pub positional_alert: Edit<AlertSetting>,
    pub custom_alert: Edit<CustomSound>,
    pub optional_custom_alert: Edit<CustomSound>,
    /// Suppress the ordinary drop sound; remove restores prior/engine behavior.
    pub silence_drop: Edit<()>,
    pub enable_drop: Edit<()>,
    pub silence_drop_if_alert: Edit<()>,
    pub enable_drop_if_alert: Edit<()>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    UnknownRule,
    Malformed,
    Duplicate(String),
    Range,
    InvalidBase,
    NotMovable(usize),
    Rejected(String),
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
            Self::NotMovable(line) => {
                return write!(f, "The rule at line {line} has comments or blank lines between its directives; move, copy or delete it manually in the source editor so those lines stay attached.");
            }
            Self::Rejected(message) => return write!(f, "{message}"),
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
    fn checked<T>(
        e: &Edit<T>,
        f: impl FnOnce(&T) -> Result<String, Error>,
    ) -> Result<Edit<String>, Error> {
        Ok(match e {
            Edit::Keep => Edit::Keep,
            Edit::Remove => Edit::Remove,
            Edit::Apply(v) => Edit::Apply(f(v)?),
        })
    }
    Ok(vec![
        ("PlayAlertSound", checked(&edit.alert, |v| v.value())?),
        (
            "PlayAlertSoundPositional",
            checked(&edit.positional_alert, |v| v.value())?,
        ),
        (
            "CustomAlertSound",
            checked(&edit.custom_alert, |v| v.value(false))?,
        ),
        (
            "CustomAlertSoundOptional",
            checked(&edit.optional_custom_alert, |v| v.value(true))?,
        ),
        ("EnableDropSound", map(edit.enable_drop, |_| String::new())),
        (
            "DisableDropSoundIfAlertSound",
            map(edit.silence_drop_if_alert, |_| String::new()),
        ),
        (
            "EnableDropSoundIfAlertSound",
            map(edit.enable_drop_if_alert, |_| String::new()),
        ),
        (
            "DisableDropSound",
            map(edit.silence_drop, |_| "True".to_owned()),
        ),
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
    let exists = |name: &str| rule.directives.iter().any(|d| d.name == name);
    fn effective<T>(edit: &Edit<T>, existed: bool) -> bool {
        match edit {
            Edit::Keep => existed,
            Edit::Apply(_) => true,
            Edit::Remove => false,
        }
    }
    let active_existing = |name: &str| {
        rule.directives
            .iter()
            .any(|d| d.name == name && !(d.args.len() == 1 && d.args[0].text == "None"))
    };
    let normal = match changes.alert {
        Edit::Keep => active_existing("PlayAlertSound"),
        Edit::Remove | Edit::Apply(AlertSetting::Disabled) => false,
        Edit::Apply(AlertSetting::Numbered(_)) => true,
    };
    let positional = match changes.positional_alert {
        Edit::Keep => active_existing("PlayAlertSoundPositional"),
        Edit::Remove | Edit::Apply(AlertSetting::Disabled) => false,
        Edit::Apply(AlertSetting::Numbered(_)) => true,
    };
    let custom = match &changes.custom_alert {
        Edit::Keep => active_existing("CustomAlertSound"),
        Edit::Remove | Edit::Apply(CustomSound::Disabled) => false,
        Edit::Apply(CustomSound::Files { .. }) => true,
    };
    let optional = effective(
        &changes.optional_custom_alert,
        exists("CustomAlertSoundOptional"),
    );
    if (matches!(changes.alert, Edit::Apply(AlertSetting::Numbered(_)))
        || matches!(
            changes.positional_alert,
            Edit::Apply(AlertSetting::Numbered(_))
        ))
        && ((normal && positional) || custom)
    {
        return Err(Error::Rejected("Rule has a positional/custom alert. Remove the conflicting directive or use an optional custom alert.".into()));
    }
    if (matches!(changes.custom_alert, Edit::Apply(CustomSound::Files { .. }))
        || matches!(changes.optional_custom_alert, Edit::Apply(_)))
        && custom
        && optional
    {
        return Err(Error::Rejected(
            "Choose one required or optional custom alert per rule.".into(),
        ));
    }
    let drop = effective(&changes.silence_drop, exists("DisableDropSound"));
    let enable = effective(&changes.enable_drop, exists("EnableDropSound"));
    if (matches!(changes.silence_drop, Edit::Apply(_))
        || matches!(changes.enable_drop, Edit::Apply(_)))
        && drop
        && enable
    {
        return Err(Error::Rejected(
            "Rule has conflicting EnableDropSound/DisableDropSound directives.".into(),
        ));
    }
    let drop_if = effective(
        &changes.silence_drop_if_alert,
        exists("DisableDropSoundIfAlertSound"),
    );
    let enable_if = effective(
        &changes.enable_drop_if_alert,
        exists("EnableDropSoundIfAlertSound"),
    );
    if (matches!(changes.silence_drop_if_alert, Edit::Apply(_))
        || matches!(changes.enable_drop_if_alert, Edit::Apply(_)))
        && drop_if
        && enable_if
    {
        return Err(Error::Rejected(
            "Rule has conflicting conditional drop sound directives.".into(),
        ));
    }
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
        let by_name = |e: &str| {
            if e.is_empty() {
                name.to_owned()
            } else {
                format!("{name} {e}")
            }
        };
        match existing.as_slice() {
            [line] => {
                let entry = raw[line.line - 1];
                let lead = entry.len() - entry.trim_start_matches([' ', '\t']).len();
                let content = entry.trim_end_matches(['\r', '\n']);
                let newline = &entry[content.len()..];
                // Only custom sound arguments may contain quotes. A human
                // inline comment may contain arbitrary quotation marks;
                // separate its syntax before checking the directive itself.
                let tail = content.get(lead..).ok_or(Error::Malformed)?;
                let position = comment_start(tail);
                let arguments = &tail[..position.unwrap_or(tail.len())];
                if arguments.contains('"')
                    && !matches!(name, "CustomAlertSound" | "CustomAlertSoundOptional")
                {
                    return Err(Error::Malformed);
                }
                let comment = position.map(|i| &tail[i..]);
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
    pub area_level: Option<u16>,
    pub quality: Option<u16>,
    pub sockets: Option<u16>,
    pub identified: Option<bool>,
    /// Complete explicitly supplied affix names; absent is unknown.
    pub explicit_mod_names: Option<&'a [&'a str]>,
    pub corrupted: Option<bool>,
    pub mirrored: Option<bool>,
    pub gem_level: Option<u16>,
    pub stack_size: Option<u16>,
    pub waystone_tier: Option<u16>,
    pub unidentified_item_tier: Option<u16>,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub base_armour: Option<u16>,
    pub base_evasion: Option<u16>,
    pub base_energy_shield: Option<u16>,
    pub twice_corrupted: Option<bool>,
    pub any_enchantment: Option<bool>,
    pub always_show: Option<bool>,
    pub is_vaal_unique: Option<bool>,
    pub has_vaal_unique_mod: Option<bool>,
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
        "AreaLevel" => number(item.area_level?),
        "Quality" => number(item.quality?),
        "Sockets" => number(item.sockets?),
        "HasExplicitMod" => {
            if item.identified != Some(true) {
                return None;
            }
            let actual = item.explicit_mod_names?;
            let (n, patterns) = super::explicit_mod_count(&d.args)?;
            let exact = actual
                .iter()
                .filter(|a| patterns.iter().any(|p| **a == p.text))
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            if exact >= n {
                return Some(true);
            }
            // Partial wording is not assumed to be exact. If it could satisfy
            // the count, refuse local certainty rather than fabricate a result.
            let possible = actual
                .iter()
                .filter(|a| {
                    patterns
                        .iter()
                        .any(|p| a.to_lowercase().contains(&p.text.to_lowercase()))
                })
                .count();
            if possible < n { Some(false) } else { None }
        }
        "Identified" => boolean(item.identified?),
        "Corrupted" => boolean(item.corrupted?),
        "Mirrored" => boolean(item.mirrored?),
        "GemLevel" => number(item.gem_level?),
        "StackSize" => number(item.stack_size?),
        "WaystoneTier" => number(item.waystone_tier?),
        "UnidentifiedItemTier" => number(item.unidentified_item_tier?),
        "Width" => number(item.width?),
        "Height" => number(item.height?),
        "BaseArmour" => number(item.base_armour?),
        "BaseEvasion" => number(item.base_evasion?),
        "BaseEnergyShield" => number(item.base_energy_shield?),
        "TwiceCorrupted" => boolean(item.twice_corrupted?),
        "AnyEnchantment" => boolean(item.any_enchantment?),
        "AlwaysShow" => boolean(item.always_show?),
        "IsVaalUnique" => boolean(item.is_vaal_unique?),
        "HasVaalUniqueMod" => boolean(item.has_vaal_unique_mod?),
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

/// LF2 rule-list surgery. A rule owns its header line and its directive
/// lines. Operations permute or drop whole lines (terminators included), so
/// BOM, mixed CRLF/LF and the terminal newline state survive byte-exactly.
/// A rule whose header-to-last-directive span contains a line it does not
/// own (an interleaved comment or blank line) is refused with `NotMovable` —
/// attribution would be a guess, and the source editor stays the manual path.
fn owned_span(b: &Block) -> Option<(usize, usize)> {
    let start = b.line - 1;
    let end = b
        .directives
        .iter()
        .map(|x| x.line - 1)
        .max()
        .unwrap_or(start);
    let owned: std::collections::BTreeSet<usize> = std::iter::once(b.line)
        .chain(b.directives.iter().map(|x| x.line))
        .collect();
    (start..=end)
        .all(|l| owned.contains(&(l + 1)))
        .then_some((start, end))
}
fn body_lines(document: &str) -> (String, Vec<String>) {
    let (bom, body) = match document.strip_prefix('\u{feff}') {
        Some(_) => ("\u{feff}".to_owned(), &document[3..]),
        None => (String::new(), document),
    };
    (bom, body.split_inclusive('\n').map(str::to_owned).collect())
}
fn check(document: &str) -> Result<Document, Error> {
    let d = Document::parse(document);
    if d.lint(|_| true)
        .iter()
        .any(|x| x.severity == Severity::Error)
    {
        return Err(Error::Malformed);
    }
    Ok(d)
}
fn selected(d: &Document, from: usize) -> Result<&Block, Error> {
    d.blocks().get(from).ok_or(Error::UnknownRule)
}
/// Move the block at index `from` to index `to` (Vec remove/insert
/// semantics: the block lands at position `to` in the final block order).
pub fn move_rule(document: &str, from: usize, to: usize) -> Result<String, Error> {
    let d = check(document)?;
    let n = d.blocks().len();
    if from >= n {
        return Err(Error::UnknownRule);
    }
    if to >= n {
        return Err(Error::Range);
    }
    if from == to {
        return Ok(document.to_owned());
    }
    let block = selected(&d, from)?;
    let (start, end) = owned_span(block).ok_or(Error::NotMovable(block.line))?;
    let (bom, mut lines) = body_lines(document);
    let moved: Vec<String> = lines.drain(start..=end).collect();
    // Insertion point: before the target's header when moving up, after the
    // target's last line when moving down (drain shifts later lines left).
    let target = &d.blocks()[to];
    let mut at = if to > from {
        let target_end = target
            .directives
            .iter()
            .map(|x| x.line - 1)
            .max()
            .unwrap_or(target.line - 1);
        target_end + 1 - (end - start + 1)
    } else {
        target.line - 1
    };
    // Block order guarantees at <= lines.len() after the drain; the upper
    // clamp stays as a defensive bound against splice panics.
    at = at.min(lines.len());
    lines.splice(at..at, moved);
    if !document.ends_with('\n')
        && let Some(i) = lines.iter().position(|line| !line.ends_with('\n'))
        && i + 1 < lines.len()
    {
        let last = lines.last_mut().ok_or(Error::Malformed)?;
        let eol = if last.ends_with("\r\n") { "\r\n" } else { "\n" };
        if !last.ends_with('\n') {
            return Err(Error::Malformed);
        }
        last.truncate(last.len() - eol.len());
        lines[i].push_str(eol);
    }
    let mut out = bom;
    out.extend(lines);
    Ok(out)
}
/// Copy the block at index `from` and insert the copy directly below it.
pub fn duplicate_rule(document: &str, from: usize) -> Result<String, Error> {
    let d = check(document)?;
    let block = selected(&d, from)?;
    let (start, end) = owned_span(block).ok_or(Error::NotMovable(block.line))?;
    let (bom, mut lines) = body_lines(document);
    let copy: Vec<String> = lines[start..=end].to_vec();
    if !lines[end].ends_with('\n') {
        let eol = if lines[start].ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        lines[end].push_str(eol);
    }
    lines.splice((end + 1)..(end + 1), copy);
    let mut out = bom;
    out.extend(lines);
    Ok(out)
}
/// Delete the block at index `from` together with its owned lines.
pub fn delete_rule(document: &str, from: usize) -> Result<String, Error> {
    let d = check(document)?;
    let block = selected(&d, from)?;
    let (start, end) = owned_span(block).ok_or(Error::NotMovable(block.line))?;
    let (bom, mut lines) = body_lines(document);
    lines.drain(start..=end);
    let mut out = bom;
    out.extend(lines);
    Ok(out)
}

/// The directives the LF3 rule-editor form may write. Everything else the
/// parser knows stays manual in the source editor; the form cannot construct
/// it and the engine refuses it with a reason. AreaLevel is the PoE2-native
/// leveling-section condition: the syntax family has no character-level-relative
/// or affix-tier conditions (verified against the GGG filter guide).
///
/// The typed condition vocabulary: levels, sockets, the retention-tier
/// numeric and boolean conditions, rarity and the corruption/enchantment
/// flags. Names outside this list stay manual in the source editor.
const MAX_DIRECTIVE_VALUE_BYTES: usize = 4096;
const EDITABLE: [&str; 26] = [
    "BaseType",
    "Class",
    "ItemLevel",
    "DropLevel",
    "AreaLevel",
    "Quality",
    "Sockets",
    "GemLevel",
    "StackSize",
    "WaystoneTier",
    "UnidentifiedItemTier",
    "Width",
    "Height",
    "BaseArmour",
    "BaseEvasion",
    "BaseEnergyShield",
    "Rarity",
    "Corrupted",
    "TwiceCorrupted",
    "Mirrored",
    "AnyEnchantment",
    "AlwaysShow",
    "Identified",
    "IsVaalUnique",
    "HasVaalUniqueMod",
    "HasExplicitMod",
];
fn unsupported(name: &str) -> Error {
    Error::Rejected(format!(
        "{name} is not a condition the rule editor supports; edit it in the source editor."
    ))
}
/// First '#' outside a quoted run — a quoted name may legally contain one.
fn comment_start(s: &str) -> Option<usize> {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if c == '#' && !quoted {
            return Some(i);
        }
    }
    None
}
fn find_block(d: &Document, rule_line: usize) -> Result<&Block, Error> {
    d.blocks()
        .iter()
        .find(|b| b.line == rule_line)
        .ok_or(Error::UnknownRule)
}
/// Swap the Show/Hide header token in place. Indentation, trailing comments,
/// BOM, line endings and every other byte stay exactly as they were.
pub fn set_action(document: &str, rule_line: usize, action: Action) -> Result<String, Error> {
    let d = check(document)?;
    let b = find_block(&d, rule_line)?;
    let raw = d.as_text();
    let h = &raw[b.header.clone()];
    let lead = h.len() - h.trim_start_matches([' ', '\t']).len();
    let word = h[lead..]
        .split(|c: char| c.is_whitespace() || c == '#')
        .next()
        .unwrap_or("");
    if word != "Show" && word != "Hide" {
        return Err(Error::Malformed);
    }
    let name = if action == Action::Show {
        "Show"
    } else {
        "Hide"
    };
    let mut out = String::with_capacity(document.len());
    out.push_str(&raw[..b.header.start + lead]);
    out.push_str(name);
    out.push_str(&raw[b.header.start + lead + word.len()..]);
    Ok(out)
}
/// Set one condition directive on a rule. The value is validated through the
/// real parser and linter before anything is written; failures come back as
/// `Error::Rejected` with the concrete reason. An existing occurrence is
/// replaced in place (indent and trailing comment preserved); a new one is
/// inserted before `Continue`, else after the block's last directive.
pub fn set_directive(
    document: &str,
    rule_line: usize,
    name: &str,
    value: &str,
) -> Result<String, Error> {
    if value.len() > MAX_DIRECTIVE_VALUE_BYTES {
        return Err(Error::Rejected(format!(
            "{name}: condition value exceeds {MAX_DIRECTIVE_VALUE_BYTES} bytes."
        )));
    }
    if !EDITABLE.contains(&name) {
        return set_style_directive(document, rule_line, name, Some(value));
    }
    if value.chars().any(|c| c.is_control() && c != '\t') || comment_start(value).is_some() {
        return Err(Error::Rejected(format!(
            "{name}: expected one condition value, without line breaks or inline comments."
        )));
    }
    let d = check(document)?;
    let b = find_block(&d, rule_line)?;
    let value = value.trim();
    let raw: Vec<&str> = d.as_text().split_inclusive('\n').collect();
    let indent = b.directives.first().map_or("    ", |dir| {
        let entry = raw[dir.line - 1];
        &entry[..entry.len() - entry.trim_start_matches([' ', '\t']).len()]
    });
    let candidate = format!("{indent}{name} {value}");
    let probe = Document::parse(&format!("Show\n{candidate}\n"));
    if name == "HasExplicitMod"
        && !probe
            .blocks()
            .first()
            .and_then(|b| b.directives.first())
            .and_then(|d| super::explicit_mod_count(&d.args))
            .is_some_and(|(n, names)| {
                n <= 16 && names.len() <= 64 && names.iter().all(|t| t.text.len() <= 128)
            })
    {
        return Err(Error::Rejected("HasExplicitMod: use >=count and quoted affix names (count 1–16, up to 64 names of 128 bytes).".into()));
    }

    if let Some(e) = probe
        .lint(|_| true)
        .into_iter()
        .find(|x| x.severity == Severity::Error)
    {
        return Err(Error::Rejected(format!("{name}: {}", e.message)));
    }
    if !matches!(
        probe.blocks(),
        [block] if matches!(block.directives.as_slice(), [directive] if directive.name == name)
    ) {
        return Err(Error::Rejected(format!(
            "{name}: expected exactly one matching condition."
        )));
    }
    let existing: Vec<usize> = b
        .directives
        .iter()
        .filter(|x| x.name == name)
        .map(|x| x.line - 1)
        .collect();
    let eol = if raw[b.line - 1].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::new();
    match existing.as_slice() {
        [] => {
            let at = b
                .directives
                .iter()
                .find(|x| x.name == "Continue")
                .map(|x| x.line - 1)
                .or_else(|| b.directives.last().map(|x| x.line))
                .unwrap_or(b.line);
            let mut inserted = false;
            for (i, s) in raw.iter().enumerate() {
                if i == at && !inserted {
                    out.push_str(&candidate);
                    out.push_str(eol);
                    inserted = true;
                }
                out.push_str(s);
            }
            if !inserted {
                if !out.ends_with('\n') {
                    out.push_str(eol);
                }
                out.push_str(&candidate);
                out.push_str(eol);
            }
        }
        [line] => {
            let entry = raw[*line];
            let content = entry.trim_end_matches(['\r', '\n']);
            let newline = &entry[content.len()..];
            let lead = entry.len() - entry.trim_start_matches([' ', '\t']).len();
            let tail = content.get(lead..).ok_or(Error::Malformed)?;
            let comment = comment_start(tail).map(|i| format!(" {}", &tail[i..]));
            out.push_str(&raw[..*line].concat());
            out.push_str(&format!(
                "{}{name} {value}{}",
                &entry[..lead],
                comment.unwrap_or_default()
            ));
            out.push_str(newline);
            out.push_str(&raw[*line + 1..].concat());
        }
        _ => return Err(Error::Duplicate(name.into())),
    }
    Ok(out)
}
/// Explicit Continue edit with native parser validation; preserve trailing
/// comment text and use the exact header/terminator for new lines.
pub fn set_continue(document: &str, rule_line: usize, enabled: bool) -> Result<String, Error> {
    let d = check(document)?;
    let rule = find_block(&d, rule_line)?;
    let raw: Vec<&str> = document.split_inclusive('\n').collect();
    if let Some(line) = rule.directives.iter().find(|line| line.name == "Continue") {
        if enabled {
            return Ok(document.to_owned());
        }
        let entry = raw[line.line - 1];
        let lead = entry.len() - entry.trim_start_matches([' ', '\t']).len();
        let mut out = raw[..line.line - 1].concat();
        if let Some(comment) = comment_start(entry) {
            out.push_str(&entry[..lead]);
            out.push_str(&entry[comment..]);
        }
        out.push_str(&raw[line.line..].concat());
        return Ok(out);
    }
    if !enabled {
        return Ok(document.to_owned());
    }
    let at = rule.directives.last().map_or(rule.line, |dir| dir.line);
    let eol = if raw[rule.line - 1].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = raw[..at].concat();
    if !out.ends_with('\n') {
        out.push_str(eol);
    }
    out.push_str("    Continue");
    out.push_str(eol);
    out.push_str(&raw[at..].concat());
    Ok(out)
}

/// Native style form backed by the same typed Style editor: MCP cannot
/// introduce arbitrary style tokens, paths, or unsupported values.
pub fn set_style_directive(
    document: &str,
    rule_line: usize,
    name: &str,
    value: Option<&str>,
) -> Result<String, Error> {
    let args: Vec<_> = value.unwrap_or_default().split_whitespace().collect();
    if value.is_some_and(|s| s.chars().any(|c| c.is_control() && c != '\t') || s.contains('#')) {
        return Err(Error::Range);
    }
    let color = |x: &str| {
        Color::ALL
            .into_iter()
            .find(|c| c.name() == x)
            .ok_or(Error::Range)
    };
    let shape = |x: &str| {
        Shape::ALL
            .into_iter()
            .find(|c| c.name() == x)
            .ok_or(Error::Range)
    };
    let rgba = || -> Result<Edit<[u8; 4]>, Error> {
        if value.is_none() {
            return Ok(Edit::Remove);
        }
        if !(3..=4).contains(&args.len()) {
            return Err(Error::Range);
        }
        let mut result = [255; 4];
        for (i, x) in args.iter().enumerate() {
            result[i] = x.parse().map_err(|_| Error::Range)?;
        }
        Ok(Edit::Apply(result))
    };
    let mut style = Style::default();
    match name {
        "PlayAlertSound" | "PlayAlertSoundPositional" => {
            let edit = if value.is_none() {
                Edit::Remove
            } else {
                Edit::Apply(AlertSetting::parse(&args)?)
            };
            if name == "PlayAlertSound" {
                style.alert = edit
            } else {
                style.positional_alert = edit
            }
        }
        "CustomAlertSound" | "CustomAlertSoundOptional" => {
            let optional = name == "CustomAlertSoundOptional";
            let edit = if let Some(value) = value {
                let doc = Document::parse(&format!("Show\n    {name} {value}\n"));
                let [block] = doc.blocks() else {
                    return Err(Error::Range);
                };
                let [directive] = block.directives.as_slice() else {
                    return Err(Error::Range);
                };
                if directive.name != name
                    || doc
                        .lint(|_| true)
                        .iter()
                        .any(|d| d.severity == Severity::Error)
                {
                    return Err(Error::Range);
                }
                Edit::Apply(CustomSound::parse(&directive.args, optional)?)
            } else {
                Edit::Remove
            };
            if optional {
                style.optional_custom_alert = edit
            } else {
                style.custom_alert = edit
            }
        }
        "EnableDropSound" | "DisableDropSoundIfAlertSound" | "EnableDropSoundIfAlertSound" => {
            let edit = if value.is_none() {
                Edit::Remove
            } else if args.is_empty() {
                Edit::Apply(())
            } else {
                return Err(Error::Range);
            };
            match name {
                "EnableDropSound" => style.enable_drop = edit,
                "DisableDropSoundIfAlertSound" => style.silence_drop_if_alert = edit,
                _ => style.enable_drop_if_alert = edit,
            }
        }
        "DisableDropSound" => {
            style.silence_drop = if value.is_none() {
                Edit::Remove
            } else if args.is_empty() || args.as_slice() == ["True"] {
                Edit::Apply(())
            } else {
                return Err(Error::Range);
            }
        }
        "SetFontSize" => {
            style.font = if value.is_none() {
                Edit::Remove
            } else if let [v] = args.as_slice() {
                Edit::Apply(v.parse().map_err(|_| Error::Range)?)
            } else {
                return Err(Error::Range);
            }
        }
        "SetBorderColor" => style.border = rgba()?,
        "SetTextColor" => style.text = rgba()?,
        "SetBackgroundColor" => style.background = rgba()?,
        "PlayEffect" => {
            style.beam = if value.is_none() {
                Edit::Remove
            } else {
                match args.as_slice() {
                    [c] => Edit::Apply((color(c)?, false)),
                    [c, "Temp"] => Edit::Apply((color(c)?, true)),
                    _ => return Err(Error::Range),
                }
            }
        }
        "MinimapIcon" => {
            style.icon = if value.is_none() {
                Edit::Remove
            } else if let [size, c, h] = args.as_slice() {
                let size = match *size {
                    "0" => IconSize::Large,
                    "1" => IconSize::Medium,
                    "2" => IconSize::Small,
                    _ => return Err(Error::Range),
                };
                Edit::Apply((size, color(c)?, shape(h)?))
            } else {
                return Err(Error::Range);
            }
        }
        _ => return Err(unsupported(name)),
    }
    edit_style(&Document::parse(document), rule_line, style)
}

/// Remove one condition directive line from a rule. A rule without the
/// condition is a no-op; duplicates must be resolved in the source editor.
pub fn remove_directive(document: &str, rule_line: usize, name: &str) -> Result<String, Error> {
    if !EDITABLE.contains(&name) {
        return set_style_directive(document, rule_line, name, None);
    }
    let d = check(document)?;
    let b = find_block(&d, rule_line)?;
    let existing: Vec<usize> = b
        .directives
        .iter()
        .filter(|x| x.name == name)
        .map(|x| x.line - 1)
        .collect();
    match existing.as_slice() {
        [] => Ok(document.to_owned()),
        [line] => {
            let (bom, mut lines) = body_lines(document);
            let entry = &lines[*line];
            // Conditions have the same lossless comment ownership as styles.
            if let Some(comment) = comment_start(entry) {
                let lead = entry.len() - entry.trim_start_matches([' ', '\t']).len();
                let preserved = format!("{}{}", &entry[..lead], &entry[comment..]);
                lines[*line] = preserved;
            } else {
                lines.drain(*line..*line + 1);
            }
            let mut out = bom;
            out.extend(lines);
            Ok(out)
        }
        _ => Err(Error::Duplicate(name.into())),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_style_continue_and_last_rule_surgery_are_lossless() {
        let start = "Show\r\n    BaseType == \"Bone Wand\"\r\nHide\r\n    Rarity Normal";
        let t = set_directive(start, 1, "SetFontSize", "35").unwrap();
        assert_eq!(t, start.replace("Hide", "    SetFontSize 35\r\nHide"));
        assert_eq!(remove_directive(&t, 1, "SetFontSize").unwrap(), start);
        assert!(set_directive(start, 1, "SetFontSize", "100").is_err());
        assert!(set_directive(start, 1, "MinimapIcon", "1 Cyan Fake").is_err());
        assert!(set_directive(start, 1, "PlayEffect", "Cyan\nHide").is_err());
        let t = set_continue(start, 1, true).unwrap();
        assert_eq!(t, start.replace("Hide", "    Continue\r\nHide"));
        assert_eq!(set_continue(&t, 1, false).unwrap(), start);
        assert_eq!(
            move_rule(start, 1, 0).unwrap(),
            "Hide\r\n    Rarity Normal\r\nShow\r\n    BaseType == \"Bone Wand\""
        );
        let duplicated = duplicate_rule(start, 1).unwrap();
        assert_eq!(duplicated, format!("{start}\r\nHide\r\n    Rarity Normal"));
        assert_eq!(Document::parse(&duplicated).blocks().len(), 3);
    }

    #[test]
    fn area_level_visibility_is_supplied_and_fails_closed() {
        let d = Document::parse("Show\n    AreaLevel >= 65\n");
        let hit = Item {
            name: "Clasped Sceptre",
            area_level: Some(70),
            ..Default::default()
        };
        assert_eq!(
            preview(&d, &hit),
            Decision::Matched {
                line: 1,
                action: Action::Show
            }
        );
        let miss = Item {
            name: "Clasped Sceptre",
            area_level: Some(60),
            ..Default::default()
        };
        assert_eq!(preview(&d, &miss), Decision::NoMatch);
        // Without a supplied area level the verdict stays indeterminate.
        let unknown = Item {
            name: "Clasped Sceptre",
            ..Default::default()
        };
        assert_eq!(preview(&d, &unknown), Decision::Indeterminate);
    }

    #[test]
    fn retention_tier_conditions_are_supplied_and_fail_closed() {
        let d = Document::parse("Hide\n    GemLevel >= 20\n    IsVaalUnique True\n");
        // Both conditions supplied and matching: the rule hides the item.
        let hit = Item {
            name: "Bone Wand",
            gem_level: Some(25),
            is_vaal_unique: Some(true),
            ..Default::default()
        };
        assert_eq!(
            preview(&d, &hit),
            Decision::Matched {
                line: 1,
                action: Action::Hide
            }
        );
        // One condition supplied, the other missing: indeterminate, not false.
        let partial = Item {
            name: "Bone Wand",
            gem_level: Some(25),
            ..Default::default()
        };
        assert_eq!(preview(&d, &partial), Decision::Indeterminate);
        // Supplied but not matching: no match.
        let miss = Item {
            name: "Bone Wand",
            gem_level: Some(10),
            is_vaal_unique: Some(true),
            ..Default::default()
        };
        assert_eq!(preview(&d, &miss), Decision::NoMatch);
    }

    #[test]
    fn identified_affix_candidate_requires_right_base_and_complete_name_count() {
        let d = Document::parse(
            "Show\n    BaseType == \"Bone Wand\"\n    Identified True\n    Rarity Magic Rare\n    HasExplicitMod >=2 \"Runic\" \"of Finesse\"\nShow\n    BaseType == \"Bone Wand\"\nHide\n",
        );
        let sample = |name: &str, identified, mods: Option<&[&str]>| {
            preview(
                &d,
                &Item {
                    name,
                    rarity: Some(Rarity::Rare),
                    identified: Some(identified),
                    explicit_mod_names: mods,
                    ..Default::default()
                },
            )
        };
        assert_eq!(
            sample("Bone Wand", true, Some(&["Runic", "of Finesse"])),
            Decision::Matched {
                line: 1,
                action: Action::Show
            }
        );
        assert_eq!(
            sample("Bone Wand", true, Some(&["Runic"])),
            Decision::Matched {
                line: 6,
                action: Action::Show
            }
        );
        assert_eq!(
            sample("Bone Wand", false, None),
            Decision::Matched {
                line: 6,
                action: Action::Show
            }
        );
        assert_eq!(
            sample("Other Wand", true, Some(&["Runic", "of Finesse"])),
            Decision::Matched {
                line: 8,
                action: Action::Hide
            }
        );
        assert_eq!(sample("Bone Wand", true, None), Decision::Indeterminate);
        assert_eq!(
            sample("Bone Wand", true, Some(&["Runic", "Runic"])),
            Decision::Indeterminate
        );
        assert_eq!(
            sample(
                "Bone Wand",
                true,
                Some(&["Runic of something", "of Finesse"])
            ),
            Decision::Indeterminate
        );
    }

    #[test]
    fn named_affix_condition_edit_is_typed_and_byte_preserving() {
        let source = "Show\r\n    HasExplicitMod >=1 \"Runic\" # note\r\n    Continue\r\nHide\r\n";
        let updated =
            set_directive(source, 1, "HasExplicitMod", ">=2 \"Runic\" \"of Finesse\"").unwrap();
        assert_eq!(
            updated,
            source.replace(">=1 \"Runic\"", ">=2 \"Runic\" \"of Finesse\"")
        );
        assert!(
            remove_directive(&updated, 1, "HasExplicitMod")
                .unwrap()
                .contains("    # note\r\n")
        );
        for bad in [
            "1 \"Runic\"",
            ">=0 \"Runic\"",
            ">=17 \"Runic\"",
            ">=2 Runic",
            ">=1 \"Runic\"\nHide",
        ] {
            assert!(
                set_directive(source, 1, "HasExplicitMod", bad).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn positional_and_custom_audio_are_typed_lossless_and_never_resolve_files() {
        let source = "\u{feff}Show\r\n    PlayAlertSoundPositional 2 50 # numbered\r\n    CustomAlertSoundOptional \"Old sound.mp3\" 100 # keep\r\n    Continue\r\nHide\r\n";
        let changed = set_directive(
            source,
            1,
            "CustomAlertSoundOptional",
            "\"New sound.mp3;Rare.wav\" 222",
        )
        .unwrap();
        assert_eq!(
            changed,
            source.replace("\"Old sound.mp3\" 100", "\"New sound.mp3;Rare.wav\" 222")
        );
        let positional = set_directive(&changed, 1, "PlayAlertSoundPositional", "16 10").unwrap();
        assert!(positional.contains("PlayAlertSoundPositional 16 10 # numbered"));
        assert!(positional.contains("CustomAlertSoundOptional \"New sound.mp3;Rare.wav\" 222"));
        assert!(set_directive(&positional, 1, "PlayAlertSound", "1 100").is_err());
        let disabled = set_directive(&positional, 1, "PlayAlertSoundPositional", "None").unwrap();
        assert!(disabled.contains("PlayAlertSoundPositional None # numbered"));
        let removed = remove_directive(&disabled, 1, "CustomAlertSoundOptional").unwrap();
        assert!(removed.contains("    # keep\r\n"));
        let new = set_directive(&removed, 1, "PlayAlertSound", "16").unwrap();
        assert!(new.contains("PlayAlertSound 16 50"));
        let required = set_directive(&new, 1, "CustomAlertSound", "\"Mine.mp3\"").unwrap();
        assert!(required.contains("CustomAlertSound \"Mine.mp3\" 100"));
        assert!(
            set_directive(
                &required,
                1,
                "CustomAlertSoundOptional",
                "\"Other.mp3\" 100"
            )
            .is_err()
        );
        let required_off = set_directive(&required, 1, "CustomAlertSound", "\"None\"").unwrap();
        assert!(required_off.contains("CustomAlertSound \"None\""));
        let conditional =
            set_directive(&required_off, 1, "DisableDropSoundIfAlertSound", "").unwrap();
        assert!(conditional.contains("DisableDropSoundIfAlertSound\r\n"));
        assert!(set_directive(&conditional, 1, "EnableDropSoundIfAlertSound", "").is_err());
        for bad in [
            "\"/tmp/file.mp3\" 100",
            "\"../file.mp3\" 100",
            "\"C:\\sound.mp3\" 100",
            "\"https://site/sound.mp3\" 100",
            "\"foo.mp3;\" 100",
            "\"foo.mp3\" 301",
            "foo.mp3 100",
            "\"foo.mp3\" 10\nHide",
        ] {
            assert!(
                set_directive("Show\n", 1, "CustomAlertSound", bad).is_err(),
                "{bad}"
            );
        }
        assert!(set_directive("Show\n", 1, "CustomAlertSoundOptional", "\"None\"").is_err());
    }

    #[test]
    fn style_edit_preserves_quoted_inline_comments() {
        let source = "Show\r\n    PlayAlertSound 2 100 # user note \"Rare Drops\"\r\n    SetFontSize 35 # unmatched quote \"\r\n";
        let changed = set_directive(source, 1, "PlayAlertSound", "16 222").unwrap();
        assert_eq!(changed, source.replace("2 100", "16 222"));
        assert_eq!(
            set_directive(&changed, 1, "SetFontSize", "40").unwrap(),
            changed.replace("35 #", "40 #")
        );
        assert_eq!(
            remove_directive(&changed, 1, "PlayAlertSound").unwrap(),
            changed.replace("PlayAlertSound 16 222 ", "")
        );
        // Unquoted style arguments containing a quoted value still cannot be
        // edited by guessing where the original syntax ends.
        assert!(
            set_directive(
                "Show\n    PlayAlertSound \"2\" 100\n",
                1,
                "PlayAlertSound",
                "1 50"
            )
            .is_err()
        );
    }

    #[test]
    fn typed_audio_edit_preserves_source_and_refuses_conflicts() {
        let source = "\u{feff}Show\r\n    PlayAlertSound 2 100 # keep note\r\n    Continue\r\nHide\r\n    CustomAlertSound \"My sound.wav\"\r\n";
        let edited = edit_style(
            &Document::parse(source),
            1,
            Style {
                alert: Edit::Apply(AlertSetting::Numbered(AlertSound::new(16, 222).unwrap())),
                silence_drop: Edit::Apply(()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            edited,
            source
                .replace("2 100 # keep note", "16 222 # keep note")
                .replace("    Continue", "    DisableDropSound True\r\n    Continue")
        );
        let removed = remove_directive(&edited, 1, "PlayAlertSound").unwrap();
        assert!(removed.contains("    # keep note\r\n"));
        assert!(removed.contains("CustomAlertSound \"My sound.wav\""));
        for bad in [
            "0 100",
            "17 100",
            "1 301",
            "1 -1",
            "1 100\nHide",
            "1 100 # injected",
            "\"1\" 100",
        ] {
            assert!(
                set_directive(source, 1, "PlayAlertSound", bad).is_err(),
                "{bad}"
            );
        }
        assert!(set_directive(source, 4, "PlayAlertSound", "1 100").is_err());
        assert!(
            set_directive(
                "Show\n    EnableDropSound True\n",
                1,
                "DisableDropSound",
                "True"
            )
            .is_err()
        );
        assert!(set_directive("Show\n", 1, "DisableDropSound", "Invalid").is_err());
        assert!(
            set_directive(
                "Show\n    PlayAlertSound 1 300\n    PlayAlertSound 2 300\n",
                1,
                "PlayAlertSound",
                "4 300"
            )
            .is_err()
        );
    }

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
    #[test]
    fn rule_list_surgery_permutes_whole_lines_byte_exactly() {
        let source = "Show\n    BaseType == \"Clasped Sceptre\"\n    Rarity Normal Magic Rare\n    SetTextColor 175 244 255 255\n\nHide\n    BaseType == \"Bone Wand\"\n    Rarity Normal\n\nShow\n    BaseType == \"Clasped Sceptre\"\n    MinimapIcon 1 Cyan Triangle\n";
        let moved = move_rule(source, 0, 2).unwrap();
        let expect = "\nHide\n    BaseType == \"Bone Wand\"\n    Rarity Normal\n\nShow\n    BaseType == \"Clasped Sceptre\"\n    MinimapIcon 1 Cyan Triangle\nShow\n    BaseType == \"Clasped Sceptre\"\n    Rarity Normal Magic Rare\n    SetTextColor 175 244 255 255\n";
        assert_eq!(moved, expect);
        let mut a: Vec<&str> = source.split_inclusive('\n').collect();
        let mut b: Vec<&str> = moved.split_inclusive('\n').collect();
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b);
        let d = Document::parse(&moved);
        assert_eq!(
            d.blocks()
                .iter()
                .map(|x| (x.line, x.action))
                .collect::<Vec<_>>(),
            [(2, Action::Hide), (6, Action::Show), (9, Action::Show)]
        );
        // Moving the middle block back to the front restores the order.
        let back = move_rule(&moved, 1, 0).unwrap();
        let d2 = Document::parse(&back);
        assert_eq!(
            d2.blocks().iter().map(|x| x.action).collect::<Vec<_>>(),
            vec![Action::Show, Action::Hide, Action::Show]
        );
    }
    #[test]
    fn rule_surgery_refuses_ambiguous_rules_and_keeps_bom_crlf() {
        let commented = "Show\n    BaseType == \"Clasped Sceptre\"\n    # keep me attached\n    Rarity Normal\nHide\n";
        assert!(matches!(
            move_rule(commented, 0, 1),
            Err(Error::NotMovable(1))
        ));
        assert!(matches!(
            duplicate_rule(commented, 0),
            Err(Error::NotMovable(1))
        ));
        assert!(matches!(
            delete_rule(commented, 0),
            Err(Error::NotMovable(1))
        ));
        // The clean rule next to it can still be moved.
        assert_eq!(
            move_rule(commented, 1, 0).unwrap(),
            "Hide\nShow\n    BaseType == \"Clasped Sceptre\"\n    # keep me attached\n    Rarity Normal\n"
        );
        let source = "\u{feff}Show # a\r\n    BaseType == \"Clasped Sceptre\"\r\n\r\nHide\r\n    Rarity Normal";
        let dup = duplicate_rule(source, 0).unwrap();
        assert!(dup.starts_with(
            "\u{feff}Show # a\r\n    BaseType == \"Clasped Sceptre\"\r\nShow # a\r\n"
        ));
        assert_eq!(Document::parse(&dup).blocks().len(), 3);
        assert!(dup.ends_with("Hide\r\n    Rarity Normal"));
        assert_eq!(
            delete_rule(source, 0).unwrap(),
            "\u{feff}\r\nHide\r\n    Rarity Normal"
        );
        let clean = "Show\n    BaseType == \"Bone Wand\"\nHide\n    Rarity Normal\n";
        assert!(matches!(move_rule(clean, 5, 0), Err(Error::UnknownRule)));
        assert!(matches!(move_rule(clean, 0, 5), Err(Error::Range)));
        assert!(matches!(duplicate_rule(clean, 9), Err(Error::UnknownRule)));
        assert!(matches!(delete_rule(clean, 9), Err(Error::UnknownRule)));
        assert!(matches!(
            move_rule("Show bogus\n  BaseType ==\n", 0, 0),
            Err(Error::Malformed)
        ));
        assert_eq!(move_rule(clean, 1, 1).unwrap(), clean);
    }
    #[test]
    fn typed_conditions_are_bounded_and_roundtrip_cleanly() {
        let start =
            "\u{feff}Show\r\n    Quality >= 12 # native comment\r\n    Continue\r\nHide\r\n";
        let with_identified = set_directive(start, 1, "Identified", "False").unwrap();
        assert_eq!(
            with_identified,
            start.replace("    Continue", "    Identified False\r\n    Continue")
        );
        let updated = set_directive(&with_identified, 1, "Quality", "<= 25").unwrap();
        assert_eq!(updated, with_identified.replace(">= 12", "<= 25"));
        assert_eq!(
            remove_directive(&updated, 1, "Identified").unwrap(),
            start.replace(">= 12", "<= 25")
        );
        for value in ["False\n", "False\r", "False # comment", "False\0"] {
            assert!(matches!(
                set_directive(start, 1, "Identified", value),
                Err(Error::Rejected(_))
            ));
        }
        let over_limit = "x".repeat(MAX_DIRECTIVE_VALUE_BYTES + 1);
        assert!(matches!(
            set_directive(start, 1, "BaseType", &over_limit),
            Err(Error::Rejected(_))
        ));
        assert!(
            set_directive(start, 1, "BaseType", "== \"Test # exact name\"")
                .unwrap()
                .contains("Test # exact name")
        );
    }

    #[test]
    fn rule_condition_edits_are_validated_and_lossless() {
        let source = "\u{feff}# header\r\nShow # keep\r\n  BaseType == \"Clasped Sceptre\" # pinned\r\n  Rarity Normal\r\n  Continue\r\nHide\r\n  Rarity Rare";
        // Action swap keeps indentation, comment, CRLF and the BOM.
        let t = set_action(source, 2, Action::Hide).unwrap();
        assert!(t.starts_with("\u{feff}# header\r\nHide # keep\r\n"));
        assert!(t.ends_with("Hide\r\n  Rarity Rare"));
        // Replacing an existing condition keeps the line indent and comment.
        let t = set_directive(&t, 2, "BaseType", "== \"Bone Wand\"").unwrap();
        assert!(t.contains("  BaseType == \"Bone Wand\" # pinned\r\n"));
        // A new condition is inserted before Continue with the block indent.
        let t = set_directive(&t, 2, "ItemLevel", ">= 60").unwrap();
        assert!(t.contains("  ItemLevel >= 60\r\n  Continue\r\n"));
        // Removing a condition drops its line; absent ones are a no-op.
        let t = remove_directive(&t, 2, "Rarity").unwrap();
        assert!(!t.contains("Rarity Normal"));
        assert_eq!(remove_directive(&t, 2, "Corrupted").unwrap(), t);
        // AreaLevel: the PoE2-native leveling-section condition, same
        // validation family and the same whole-line splice semantics.
        let with_ar = set_directive(&t, 2, "AreaLevel", ">= 65").unwrap();
        assert!(with_ar.contains("  AreaLevel >= 65\r\n  Continue\r\n"));
        assert!(matches!(
            set_directive(&t, 2, "AreaLevel", ">= zero"),
            Err(Error::Rejected(_))
        ));
        assert!(matches!(
            set_directive(&t, 2, "AreaLevel", ""),
            Err(Error::Rejected(_))
        ));
        assert_eq!(remove_directive(&t, 2, "AreaLevel").unwrap(), t);
        let replaced = set_directive(&with_ar, 2, "AreaLevel", "<= 40").unwrap();
        assert!(replaced.contains("  AreaLevel <= 40\r\n"));
        assert!(!replaced.contains(">= 65"));
        // Form-edited output lints clean (no errors).
        let d = Document::parse(&t);
        assert!(
            d.lint(|_| true)
                .iter()
                .all(|x| x.severity != Severity::Error)
        );
        // Unknown directives are refused with a reason, never written.
        match set_directive(&t, 2, "FutureOp", "1") {
            Err(Error::Rejected(m)) => assert!(m.contains("FutureOp")),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            remove_directive(&t, 2, "FutureOp"),
            Err(Error::Rejected(_))
        ));
        // Invalid values are refused by the real linter with a reason.
        match set_directive(&t, 2, "ItemLevel", ">= abc") {
            Err(Error::Rejected(m)) => assert!(m.contains("ItemLevel")),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            set_directive(&t, 2, "Rarity", ""),
            Err(Error::Rejected(_))
        ));
        assert!(matches!(
            set_directive(&t, 2, "BaseType", "== \"Ba\"se\""),
            Err(Error::Rejected(_))
        ));
        // Guards: unknown rule, malformed source, duplicates.
        assert!(matches!(
            set_action(source, 99, Action::Show),
            Err(Error::UnknownRule)
        ));
        assert!(matches!(
            set_directive("Show bogus\n", 1, "Rarity", "Normal"),
            Err(Error::Malformed)
        ));
        let dup = "Show\n  Rarity Normal\n  Rarity Rare\n";
        assert!(matches!(
            set_directive(dup, 1, "Rarity", "Magic"),
            Err(Error::Duplicate(_))
        ));
        assert!(matches!(
            remove_directive(dup, 1, "Rarity"),
            Err(Error::Duplicate(_))
        ));
    }
}
