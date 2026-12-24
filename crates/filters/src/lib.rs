//! Lossless UTF-8 filter document with a deliberately conservative PoE2 lint.
use std::{collections::BTreeMap, ops::Range};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Diagnostic {
    pub line: usize,
    /// One-based UTF-8 byte column.
    pub column: usize,
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Action {
    Show,
    Hide,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Token {
    pub text: String,
    pub quoted: bool,
    pub column: usize,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Directive {
    pub line: usize,
    pub name: String,
    pub args: Vec<Token>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Block {
    pub line: usize,
    pub action: Action,
    pub directives: Vec<Directive>,
    pub continues: bool,
    /// Byte range of the original header, excluding its line terminator.
    pub header: Range<usize>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Document {
    text: String,
    blocks: Vec<Block>,
    diagnostics: Vec<Diagnostic>,
    unsafe_order: bool,
}
fn diag(line: usize, column: usize, severity: Severity, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        line,
        column,
        severity,
        message: message.into(),
    }
}

fn lex(line: &str, shift: usize) -> Result<Vec<Token>, (usize, &'static str)> {
    let mut it = line.char_indices().peekable();
    let mut tokens = Vec::new();
    while let Some((a, c)) = it.next() {
        let column = a + shift + 1;
        if c == '#' {
            break;
        }
        if c.is_whitespace() {
            continue;
        }
        if c.is_control() {
            return Err((column, "Control character in filter statement."));
        }
        let mut text = String::new();
        if c == '"' {
            let mut closed = false;
            for (_, t) in it.by_ref() {
                if t == '"' {
                    closed = true;
                    break;
                }
                if t.is_control() {
                    return Err((column, "Control character in quoted text."));
                }
                text.push(t);
            }
            if !closed {
                return Err((column, "Unclosed quoted string."));
            }
            if it
                .peek()
                .is_some_and(|(_, next)| *next != '#' && !next.is_whitespace())
            {
                return Err((column, "Expected whitespace after quoted token."));
            }
        } else {
            text.push(c);
            while let Some(&(_, t)) = it.peek() {
                if t == '#' || t.is_whitespace() {
                    break;
                }
                if t == '"' || t.is_control() {
                    return Err((column, "Expected whitespace before quoted token."));
                }
                text.push(t);
                it.next();
            }
        }
        tokens.push(Token {
            text,
            quoted: c == '"',
            column,
        });
    }
    Ok(tokens)
}

impl Document {
    pub fn parse(text: &str) -> Self {
        let mut d = Self {
            text: text.to_owned(),
            blocks: vec![],
            diagnostics: vec![],
            unsafe_order: false,
        };
        let mut current: Option<usize> = None;
        let mut after_opaque_header = false;
        let mut offset = 0;
        for (i, raw) in text.split_inclusive('\n').enumerate() {
            let line = i + 1;
            let source = raw.trim_end_matches(['\r', '\n']);
            let (source, shift) = if offset == 0 {
                source
                    .strip_prefix('\u{feff}')
                    .map(|s| (s, 3))
                    .unwrap_or((source, 0))
            } else {
                (source, 0)
            };
            let start = offset + shift;
            offset += raw.len();
            let tokens = match lex(source, shift) {
                Ok(tokens) => tokens,
                Err((column, e)) => {
                    d.unsafe_order = true;
                    d.diagnostics.push(diag(line, column, Severity::Error, e));
                    continue;
                }
            };
            let Some((key, args)) = tokens.split_first() else {
                continue;
            };
            let name = key.text.as_str();
            let action = match name {
                "Show" => Some(Action::Show),
                "Hide" => Some(Action::Hide),
                _ => None,
            };
            if key.quoted {
                d.unsafe_order = true;
                d.diagnostics.push(diag(
                    line,
                    key.column,
                    Severity::Error,
                    "Directive name cannot be quoted.",
                ));
            } else if let Some(action) = action {
                if !args.is_empty() {
                    d.unsafe_order = true;
                    d.diagnostics.push(diag(
                        line,
                        args[0].column,
                        Severity::Error,
                        "Show and Hide do not take arguments.",
                    ));
                }
                current = Some(d.blocks.len());
                after_opaque_header = false;
                d.blocks.push(Block {
                    line,
                    action,
                    directives: vec![],
                    continues: false,
                    header: start..start + source.len(),
                });
            } else if matches!(name, "Minimal" | "Import") {
                current = None;
                after_opaque_header = name == "Minimal";
                d.unsafe_order = true;
                d.diagnostics.push(diag(
                    line,
                    key.column,
                    Severity::Warning,
                    format!("{name} is preserved, but not parsed or expanded."),
                ));
            } else if let Some(idx) = current {
                let b = &mut d.blocks[idx];
                if name == "Continue" {
                    if !args.is_empty() || b.continues {
                        d.unsafe_order = true;
                        d.diagnostics.push(diag(
                            line,
                            key.column,
                            Severity::Error,
                            "Continue must appear without arguments at most once in its block.",
                        ));
                    }
                    b.continues = true;
                }
                b.directives.push(Directive {
                    line,
                    name: name.to_owned(),
                    args: args.to_vec(),
                });
            } else if !after_opaque_header {
                d.unsafe_order = true;
                let recognized = name == "Continue" || directive_kind(name) != Kind::Unsupported;
                d.diagnostics.push(diag(line,key.column,if recognized{Severity::Error}else{Severity::Warning},
                    if recognized {format!("{name} needs a preceding Show or Hide block.")}
                    else{format!("Unrecognized top-level statement {name}; preserved without interpretation.")}));
            }
        }
        d
    }
    /// Exact original text, including BOM, mixed CRLF/LF and terminal newline state.
    pub fn as_text(&self) -> &str {
        &self.text
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub fn lint(&self, mut exact_base: impl FnMut(&str) -> bool) -> Vec<Diagnostic> {
        let mut ds = self.diagnostics.clone();
        let mut cache = BTreeMap::<&str, bool>::new();
        for b in &self.blocks {
            for d in &b.directives {
                lint_directive(d, &mut ds, &mut |s| {
                    *cache.entry(s).or_insert_with(|| exact_base(s))
                });
            }
        }
        ds.sort_by_key(|d| (d.line, d.column));
        ds
    }
    /// Resolve block order when the caller can decide each condition. Non-modeled
    /// blocks, imports and errors intentionally make the result Indeterminate.
    /// No default visibility, styling, or drop-sound behavior is simulated.
    pub fn evaluate(&self, mut condition: impl FnMut(&Directive) -> Option<bool>) -> Decision {
        let lint = self.lint(|_| true);
        if self.unsafe_order || lint.iter().any(|d| d.severity == Severity::Error) {
            return Decision::Indeterminate;
        }
        let mut last = None;
        for block in &self.blocks {
            let mut impossible = false;
            let mut unknown = false;
            for d in &block.directives {
                match directive_kind(&d.name) {
                    Kind::Continue | Kind::Style => {}
                    Kind::Unsupported => unknown = true,
                    _ => match condition(d) {
                        Some(false) => impossible = true,
                        None => unknown = true,
                        Some(true) => {}
                    },
                }
            }
            if impossible {
                continue;
            }
            if unknown {
                return Decision::Indeterminate;
            }
            last = Some((block.line, block.action));
            if !block.continues {
                break;
            }
        }
        last.map_or(Decision::NoMatch, |(line, action)| Decision::Matched {
            line,
            action,
        })
    }
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Decision {
    NoMatch,
    Matched { line: usize, action: Action },
    Indeterminate,
}

#[derive(PartialEq, Eq)]
enum Kind {
    Continue,
    Name,
    Number,
    Boolean,
    Rarity,
    ExplicitMods,
    Style,
    Unsupported,
}
fn directive_kind(s: &str) -> Kind {
    match s {
        "Continue" => Kind::Continue,
        "BaseType" | "Class" => Kind::Name,
        "AreaLevel"
        | "ItemLevel"
        | "DropLevel"
        | "Quality"
        | "GemLevel"
        | "StackSize"
        | "WaystoneTier"
        | "UnidentifiedItemTier"
        | "Sockets"
        | "Width"
        | "Height"
        | "BaseArmour"
        | "BaseEvasion"
        | "BaseEnergyShield" => Kind::Number,
        "Identified" | "Corrupted" | "TwiceCorrupted" | "Mirrored" | "AnyEnchantment"
        | "AlwaysShow" | "IsVaalUnique" | "HasVaalUniqueMod" => Kind::Boolean,
        "Rarity" => Kind::Rarity,
        "HasExplicitMod" => Kind::ExplicitMods,
        "SetFontSize"
        | "SetTextColor"
        | "SetBackgroundColor"
        | "SetBorderColor"
        | "MinimapIcon"
        | "PlayEffect"
        | "PlayAlertSound"
        | "PlayAlertSoundPositional"
        | "CustomAlertSound"
        | "CustomAlertSoundOptional"
        | "DisableDropSound"
        | "EnableDropSound"
        | "DisableDropSoundIfAlertSound"
        | "EnableDropSoundIfAlertSound" => Kind::Style,
        _ => Kind::Unsupported,
    }
}
fn op(s: &str) -> bool {
    matches!(s, "=" | "==" | "!" | "!=" | "<" | ">" | "<=" | ">=")
}
/// Verified GGG numeric named-mod count form; compact and spaced >= count.
pub fn explicit_mod_count(args: &[Token]) -> Option<(usize, &[Token])> {
    let first = args.first()?;
    if first.quoted {
        return None;
    }
    let (n, names) = if first.text == ">=" {
        let token = args.get(1)?;
        if token.quoted {
            return None;
        }
        (token.text.parse::<usize>().ok()?, &args[2..])
    } else {
        (
            first.text.strip_prefix(">=")?.parse::<usize>().ok()?,
            &args[1..],
        )
    };
    if n == 0 || names.is_empty() || names.iter().any(|t| !t.quoted || t.text.is_empty()) {
        return None;
    }
    Some((n, names))
}

fn lint_directive<'a>(
    d: &'a Directive,
    ds: &mut Vec<Diagnostic>,
    known: &mut impl FnMut(&'a str) -> bool,
) {
    let kind = directive_kind(&d.name);
    let args = &d.args;
    let first = || args.first().map_or(1, |t| t.column);
    let err = |ds: &mut Vec<Diagnostic>, m: &str| {
        ds.push(diag(
            d.line,
            first(),
            Severity::Error,
            format!("{}: {m}", d.name),
        ))
    };
    let (operator, vals) = if args.first().is_some_and(|a| !a.quoted && op(&a.text)) {
        (Some(args[0].text.as_str()), &args[1..])
    } else {
        (None, &args[..])
    };
    let integers = |v: &[Token], max: u32| {
        v.iter()
            .all(|t| !t.quoted && t.text.parse::<u32>().is_ok_and(|n| n <= max))
    };
    match kind {
        Kind::Continue => {}
        Kind::Unsupported => ds.push(diag(
            d.line,
            1,
            Severity::Warning,
            format!("{} is preserved, but not linted or simulated.", d.name),
        )),
        Kind::Name => {
            if matches!(operator, Some("<" | ">" | "<=" | ">="))
                || vals.is_empty()
                || vals.iter().any(|t| {
                    t.text.is_empty()
                        || (!t.quoted && (op(&t.text) || t.text.contains(['=', '<', '>', '!'])))
                })
            {
                err(
                    ds,
                    "Expected one or more names, with an optional equality operator.",
                );
            } else if d.name == "BaseType" && operator == Some("==") {
                for t in vals {
                    if !known(&t.text) {
                        ds.push(diag(
                            d.line,
                            t.column,
                            Severity::Warning,
                            format!(
                                "Exact BaseType \"{}\" is missing from the installed catalog.",
                                t.text
                            ),
                        ));
                    }
                }
            }
        }
        Kind::Number => {
            if vals.len() != 1 || !integers(vals, u32::MAX) {
                err(
                    ds,
                    "Expected one non-negative integer, optionally preceded by an operator.",
                );
            }
        }
        Kind::Boolean => {
            if operator.is_some()
                || !matches!(vals,[t] if !t.quoted && matches!(t.text.as_str(),"True"|"False"))
            {
                err(ds, "Expected True or False without an operator.");
            }
        }
        Kind::Rarity => {
            if vals.is_empty()
                || vals.iter().any(|t| {
                    t.quoted || !matches!(t.text.as_str(), "Normal" | "Magic" | "Rare" | "Unique")
                })
            {
                err(ds, "Expected one or more of Normal, Magic, Rare or Unique.");
            } else if vals.len() > 1 && matches!(operator, Some("<" | ">" | "<=" | ">=")) {
                ds.push(diag(
                    d.line,
                    first(),
                    Severity::Warning,
                    "A rarity comparison against multiple values is not validated.",
                ));
            }
        }
        Kind::ExplicitMods => {
            if explicit_mod_count(args).is_none() {
                ds.push(diag(
                    d.line,
                    1,
                    Severity::Warning,
                    "HasExplicitMod form is preserved but not simulated.",
                ));
            }
        }
        Kind::Style => match d.name.as_str() {
            "SetTextColor" | "SetBackgroundColor" | "SetBorderColor" => {
                if !(3..=4).contains(&args.len()) || !integers(args, 255) {
                    err(ds, "Expected RGB plus optional alpha, each 0–255.");
                }
            }
            "SetFontSize" => {
                if args.len() != 1 || !integers(args, u32::MAX) {
                    err(ds, "Expected one non-negative font size.");
                }
            }
            "DisableDropSound" | "EnableDropSound"
                if !args.is_empty()
                    && !matches!(&args[..], [t] if !t.quoted && matches!(t.text.as_str(), "True"|"False")) =>
            {
                err(ds, "Expected no arguments or a Boolean value.");
            }
            _ => {} // Styling and audio argument semantics intentionally not modeled.
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_preservation_and_order() {
        let input = "\u{feff}# Réglage\r\n\tHide # then continue\n  BaseType == \"Clasped Sceptre\"\r\n  Continue # in order\r\n\nShow\n  BaseType == \"Clasped Sceptre\"\n  SetTextColor 255 180 0 255\nHide";
        let d = Document::parse(input);
        assert!(std::ptr::eq(d.as_text().as_bytes(), d.text.as_bytes()));
        assert_eq!(d.as_text().as_bytes(), input.as_bytes());
        assert_eq!(
            d.blocks()
                .iter()
                .map(|b| (b.line, b.action, b.continues))
                .collect::<Vec<_>>(),
            [
                (2, Action::Hide, true),
                (6, Action::Show, false),
                (9, Action::Hide, false)
            ]
        );
        assert_eq!(
            &input[d.blocks()[0].header.clone()],
            "\tHide # then continue"
        );
        assert!(d.lint(|s| s == "Clasped Sceptre").is_empty());
        assert_eq!(
            d.evaluate(|c| Some(c.args[1].text == "Clasped Sceptre")),
            Decision::Matched {
                line: 6,
                action: Action::Show
            }
        );
        assert_eq!(d.evaluate(|_| None), Decision::Indeterminate);
        let d = Document::parse("Hide\n  Continue\nShow\n  ItemLevel >= 85\n");
        assert_eq!(
            d.evaluate(|_| Some(false)),
            Decision::Matched {
                line: 1,
                action: Action::Hide
            }
        );
    }
    #[test]
    fn invalid_exact_names_warn_but_substrings_are_not_exact() {
        let d = Document::parse(
            "Show\n BaseType == \"Clasped Sceptre\" \"Apex Cleaver\" # exact\n BaseType \"Sceptre\"\n BaseType == \"Clasped Sceptre\"\n BaseType \"# literal\"\n",
        );
        let mut queries = vec![];
        let reports = d.lint(|n| {
            queries.push(n.to_owned());
            n == "Clasped Sceptre"
        });
        assert_eq!(queries, ["Clasped Sceptre", "Apex Cleaver"]);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].line, 2);
        assert_eq!(reports[0].severity, Severity::Warning);
        assert!(reports[0].message.contains("Apex Cleaver"));
    }
    #[test]
    fn syntax_errors_and_future_features_preserve_exact_text() {
        let t = "Continue\nShow bogus\n  BaseType ==\n  BaseType \"unfinished\n  BaseType \"Foo\"wrong\n  Continue\n  Continue bogus\n  FutureSpecial \"a#b\"\n  SetBorderColor 256 120 90\nImport \"x.filter\" Optional\nMinimal\n  Unknown Here\n";
        let d = Document::parse(t);
        assert_eq!(d.as_text(), t);
        let ds = d.lint(|_| false);
        let errors: Vec<_> = ds
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.line)
            .collect();
        assert_eq!(errors, [1, 2, 3, 4, 5, 7, 9]);
        let warnings: Vec<_> = ds
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .map(|d| d.line)
            .collect();
        assert_eq!(warnings, [8, 10, 11]);
        assert_eq!(d.evaluate(|_| Some(true)), Decision::Indeterminate);
        let unknown = Document::parse("Show\n  FutureOp 1\nHide\n");
        assert_eq!(unknown.evaluate(|_| Some(true)), Decision::Indeterminate);
    }
    #[test]
    fn user_copy_checked_when_supplied() {
        let Ok(path) = std::env::var("POE2_FILTER_QA") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let d = Document::parse(&text);
        assert_eq!(d.as_text().as_bytes(), text.as_bytes());
        let catalog = std::env::var("POE2_FILTER_BASE_NAMES")
            .ok()
            .map(|p| std::fs::read_to_string(p).unwrap());
        let names = catalog
            .as_ref()
            .map(|n| n.lines().collect::<std::collections::BTreeSet<_>>());
        let known = |n: &str| {
            names
                .as_ref()
                .map_or(n != "Apex Cleaver", |set| set.contains(n))
        };
        assert!(known("Clasped Sceptre"));
        assert!(!known("Apex Cleaver"));
        let ds = d.lint(known);
        assert!(ds.iter().all(|d| d.severity != Severity::Error), "{ds:?}");
        assert_eq!(d.blocks().len(), 478);
        assert_eq!(d.blocks().iter().filter(|b| b.continues).count(), 39);
        let injection = "Show\n BaseType == \"Apex Cleaver\" \"Clasped Sceptre\"\n";
        let check = Document::parse(injection).lint(known);
        assert_eq!(check.len(), 1);
        assert!(check[0].message.contains("Apex Cleaver"));
        eprintln!(
            "Verified {} exact UTF-8 bytes, {} blocks, {} warnings with {} catalog",
            text.len(),
            d.blocks().len(),
            ds.len(),
            if names.is_some() {
                "real pinned"
            } else {
                "test"
            }
        );
    }
}

pub mod controls;

pub mod generator;

pub mod official;

pub mod overlay;
