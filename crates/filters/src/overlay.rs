//! Shared native exact-base overlay. Callers must validate names against the
//! pinned catalog; no path access or implicit build selection.
use std::collections::BTreeSet;
pub const BEGIN: &str = "# BEGIN NATIVE BUILD TARGETS";
pub const END: &str = "# END NATIVE BUILD TARGETS";

fn managed_range(clean: &str) -> Result<Option<std::ops::Range<usize>>, &'static str> {
    let mut markers = Vec::new();
    let mut at = 0;
    for l in clean.split_inclusive('\n') {
        match l.trim_end_matches(['\r', '\n']) {
            BEGIN => markers.push((true, at, at + l.len())),
            END => markers.push((false, at, at + l.len())),
            _ => {}
        }
        at += l.len();
    }
    match markers.as_slice() {
        [] => Ok(None),
        [(true, start, _), (false, _, end)] => Ok(Some(*start..*end)),
        _ => Err(
            "The planner rule markers are incomplete or duplicated. Repair them before changing the build overlay.",
        ),
    }
}

pub fn split_overlay(src: &str) -> Result<(&str, Option<&str>, String), &'static str> {
    let clean = src.strip_prefix('\u{feff}').unwrap_or(src);
    let bom = &src[..src.len() - clean.len()];
    let Some(range) = managed_range(clean)? else {
        return Ok((bom, None, clean.to_owned()));
    };
    let rest = format!("{}{}", &clean[..range.start], &clean[range.end..]);
    Ok((bom, Some(&clean[range]), rest))
}

/// Preserve unrelated bytes verbatim and replace only the marked build block.
pub fn derive(src: &str, names: &BTreeSet<String>) -> Result<String, &'static str> {
    if names.is_empty() {
        return Err("The active build has no verified rare equipment bases.");
    }
    if names.iter().any(|name| {
        name.is_empty() || name.len() > 256 || name.chars().any(|c| c == '"' || c.is_control())
    }) {
        return Err("The overlay contains an invalid exact base name.");
    }
    let (bom, _, rest) = split_overlay(src)?;
    let clean = src.strip_prefix('\u{feff}').unwrap_or(src);
    let eol = if clean.contains("\r\n") { "\r\n" } else { "\n" };
    let mut body = Vec::new();
    body.push(BEGIN.into());
    for name in names {
        body.push("Show".into());
        body.push(format!("    BaseType == \"{name}\""));
        body.extend(
            [
                "    Rarity Normal Magic Rare",
                "    Corrupted False",
                "    Mirrored False",
                "    SetFontSize 45",
                "    SetTextColor 175 244 255 255",
                "    SetBorderColor 89 221 247 255",
                "    SetBackgroundColor 9 37 53 239",
                "    MinimapIcon 1 Cyan Triangle",
                "    PlayEffect Cyan",
                "",
            ]
            .map(str::to_owned),
        );
    }
    body.push(END.into());
    body.push(String::new());
    let prefix = body.join(eol);
    Ok(format!("{bom}{prefix}{rest}"))
}

pub fn remove(src: &str) -> Result<String, &'static str> {
    let (bom, old, rest) = split_overlay(src)?;
    if old.is_none() {
        return Err("There is no managed build overlay to remove.");
    }
    Ok(format!("{bom}{rest}"))
}
