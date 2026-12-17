//! Anonymous opt-in acquisition from the observed GGG frontend transport.
//! A response is staged as plain read-only evidence, never applied as rules.
use crate::{Note, SourceTopic, Version};
mod pull;
pub use pull::{HistoryPull, HistoryScope, PulledNote, pull_history};
use serde_json::Value;

pub const OFFICIAL_100C_POST: u64 = 12865;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidId,
    Transport,
    UnexpectedPost,
    UnsupportedBody,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidId => "Enter a positive numeric official GGG community post ID.",
            Self::Transport => {
                "GGG did not return usable patch JSON. Retry or import a local transcript."
            }
            Self::UnexpectedPost => "The response is not the expected English staff patch note.",
            Self::UnsupportedBody => {
                "Current GGG note body is not supported. Import a local transcript instead."
            }
        })
    }
}
impl std::error::Error for Error {}

pub fn fetch(post: u64) -> Result<Note, Error> {
    if post == 0 {
        return Err(Error::InvalidId);
    }
    let body = crate::discovery::fetch_fixed(
        &format!("https://pathofexile2.com/internal-api/community/posts/{post}"),
        "application/json",
    )
    .map_err(|_| Error::Transport)?;
    parse(post, &body)
}

fn parse(post: u64, bytes: &[u8]) -> Result<Note, Error> {
    if post == 0 || bytes.len() > crate::MAX_NOTE_BYTES {
        return Err(Error::UnexpectedPost);
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::UnexpectedPost)?;
    parse_post(post, &value["data"]).map(|entry| entry.note)
}

fn title_version(title: &str) -> Option<(Version, Option<u16>)> {
    if let Some(release) = title.strip_prefix("Content Update ") {
        let (version, subtitle) = release
            .split_once(" — ")
            .or_else(|| release.split_once(" - "))?;
        if subtitle.trim().is_empty() {
            return None;
        }
        return Some((version.parse().ok()?, None));
    }
    let (version, kind) = title.split_once(' ')?;
    let hotfix = match kind {
        "Patch Notes" | "Patch Notes (restartless)" | "Patch Notes (Restartless)" => None,
        "Hotfix" => Some(1),
        _ => {
            let suffix = kind.strip_prefix("Hotfix ")?;
            let number: u16 = suffix.parse().ok()?;
            if number == 0 || suffix != number.to_string() {
                return None;
            }
            Some(number)
        }
    };
    Some((version.parse().ok()?, hotfix))
}

fn parse_post(post: u64, v: &Value) -> Result<PulledNote, Error> {
    if post == 0
        || v["id"].as_u64() != Some(post)
        || v["locale"] != "en_US"
        || v["type"] != "patch_notes"
        || v["author"]["staff"] != true
        || v["content"]["type"] != "doc"
    {
        return Err(Error::UnexpectedPost);
    }
    let title = v["title"].as_str().ok_or(Error::UnexpectedPost)?;
    let (version, hotfix_number) = title_version(title).ok_or(Error::UnexpectedPost)?;
    let stamp = v["createTime"].as_str().ok_or(Error::UnexpectedPost)?;
    if !(stamp.ends_with("+00:00") || stamp.ends_with('Z')) {
        return Err(Error::UnexpectedPost);
    }
    let (date, published_at) =
        crate::discovery::normalized_utc(stamp).ok_or(Error::UnexpectedPost)?;
    let mut out = String::new();
    render(&v["content"], &mut out, 0)?;
    let note = Note::new(
        version,
        date,
        SourceTopic::PoE2Community {
            post,
            comment: None,
        },
        &out,
    )
    .map_err(|_| Error::UnsupportedBody)?;
    Ok(PulledNote {
        note,
        published_at,
        title: title.into(),
        hotfix_number,
    })
}

fn render(v: &Value, out: &mut String, depth: u8) -> Result<(), Error> {
    if depth > 32 || out.len() > crate::MAX_NOTE_BYTES {
        return Err(Error::UnsupportedBody);
    }
    let kind = v["type"].as_str().ok_or(Error::UnsupportedBody)?;
    match kind {
        "text" => {
            out.push_str(v["text"].as_str().ok_or(Error::UnsupportedBody)?);
            return Ok(());
        }
        "hardBreak" => {
            out.push('\n');
            return Ok(());
        }
        "listItem" => out.push_str("- "),
        "image" => {
            // Patch art is evidence of an image, not a balance-data payload.
            // Keep optional alt text only; never fetch or embed the URL.
            out.push_str("[Image");
            if let Some(alt) = v["attrs"]["alt"].as_str().filter(|s| !s.is_empty()) {
                out.push_str(": ");
                out.push_str(alt);
            }
            out.push_str("]\n");
            return Ok(());
        }
        "spoiler" => out.push_str("[Spoiler]\n"),
        "doc" | "heading" | "paragraph" | "bulletList" | "orderedList" | "bold" | "italic"
        | "link" | "blockquote" => {}
        _ => return Err(Error::UnsupportedBody),
    }
    if let Some(children) = v["content"].as_array() {
        for child in children {
            render(child, out, depth + 1)?;
        }
    } else if kind != "paragraph" {
        return Err(Error::UnsupportedBody);
    }
    if matches!(kind, "heading" | "paragraph") {
        out.push('\n');
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample() -> Value {
        json!({"data":{"id":12865,"locale":"en_US","type":"patch_notes","author":{"staff":true},
        "title":"1.0.0c Patch Notes","createTime":"2026-12-17T00:06:01+00:00","content":{"type":"doc","content":[
        {"type":"heading","content":[{"type":"text","text":"1.0.0c Patch Notes"}]},
        {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[
            {"type":"text","text":"Synthetic item for transport validation."}
        ]}]}]}]}}})
    }
    #[test]
    fn exact_current_post_can_be_staged_in_an_isolated_archive() {
        let v = sample();
        let note = parse(OFFICIAL_100C_POST, &v.to_string().into_bytes()).unwrap();
        assert_eq!(note.date().to_string(), "2026-12-17");
        assert_eq!(note.version().to_string(), "1.0.0c");
        assert_eq!(
            note.source().to_string(),
            "https://pathofexile2.com/en/community/post/12865"
        );
        assert_eq!(
            note.body(),
            "1.0.0c Patch Notes\n- Synthetic item for transport validation.\n"
        );
        let archive = crate::store::Store::memory().unwrap();
        archive.stage(note.clone()).unwrap();
        let stored = archive.read().unwrap();
        assert_eq!(stored.entries().next().unwrap().1.note, note);
        assert!(matches!(
            archive.stage(note).unwrap(),
            crate::Stage::Duplicate(_)
        ));
    }
    #[test]
    fn rejects_html_shell_and_mismatched_metadata_or_schema() {
        assert_eq!(
            parse(OFFICIAL_100C_POST, b"<html>"),
            Err(Error::UnexpectedPost)
        );
        for (key, value) in [
            ("id", json!(12864)),
            ("locale", json!("fr_FR")),
            ("author", json!({"staff":false})),
            ("createTime", json!("2026-12-17T00:06:01-08:00")),
            ("title", json!("Community announcement")),
        ] {
            let mut v = sample();
            v["data"][key] = value;
            assert_eq!(
                parse(OFFICIAL_100C_POST, &v.to_string().into_bytes()),
                Err(Error::UnexpectedPost)
            );
        }
        let mut v = sample();
        v["data"]["content"]["content"][0]["type"] = json!("unknownWidget");
        assert_eq!(
            parse(OFFICIAL_100C_POST, &v.to_string().into_bytes()),
            Err(Error::UnsupportedBody)
        );
    }
    #[test]
    #[ignore = "explicit anonymous request to the current official GGG website"]
    fn official_100c_live_transport() {
        let note = fetch(OFFICIAL_100C_POST).unwrap();
        assert_eq!(note.version().to_string(), "1.0.0c");
        assert!(note.body().contains("Living Bomb"));
        assert!(note.body().contains("Spell Cascade"));
    }
}
