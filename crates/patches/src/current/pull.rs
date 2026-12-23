//! Official public patch-feed acquisition. No acquired text is a game-data rule.
use super::{Error, parse_post, title_version};
use crate::{Note, SourceTopic, discovery};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const CURRENT_URL: &str = "https://pathofexile2.com/internal-api/community/posts";
const CURRENT_LIMIT: usize = 10;
const MAX_INDEX_PAGES: u16 = 200;
const LEGACY_LAUNCH_LINK: SourceTopic = SourceTopic::LegacyForum(4023062);
const LAUNCH: SourceTopic = SourceTopic::PoE2Community {
    post: 683,
    comment: None,
};
const MAX_GAPS: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryScope {
    Current,
    All,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PulledNote {
    pub note: Note,
    /// Normalized ISO UTC publication instant, including subsecond precision.
    /// A preview's order is publication order, not an assertion of deployment order.
    pub published_at: String,
    pub title: String,
    pub hotfix_number: Option<u16>,
}

#[derive(Debug, Default)]
pub struct HistoryPull {
    pub notes: Vec<PulledNote>,
    pub gaps: Vec<String>,
    pub current_pages: u16,
    pub legacy_pages: u16,
    pub current_index_end: bool,
    pub current_gap_count: usize,
    pub legacy_index_end: Option<bool>,
    pub cancelled: bool,
    /// Optional versioned data acquisition receipt; note history on its own
    /// does not authorize applying a catalog.
    pub client_source: Option<Result<crate::client_source::StagedSource, String>>,
}

impl HistoryPull {
    /// An incomplete Early Access forum does not invalidate the verified
    /// modern feed used by the 1.0 updater.
    pub fn verified_current(&self) -> bool {
        !self.cancelled && self.current_index_end && self.current_gap_count == 0
    }

    fn gap(&mut self, message: impl Into<String>) {
        if self.gaps.len() < MAX_GAPS {
            self.gaps.push(message.into());
        } else if self.gaps.len() == MAX_GAPS {
            self.gaps
                .push("Further gaps were omitted from this report.".into());
        }
    }

    /// True only when the requested indexes ended cleanly on this snapshot, not
    /// proof that GGG published standalone notes for every deployed revision.
    pub fn clean_indexes(&self) -> bool {
        !self.cancelled
            && self.current_index_end
            && self.legacy_index_end != Some(false)
            && self.gaps.is_empty()
    }
}

struct CurrentPage {
    total: usize,
    rows: Vec<Value>,
}

fn current_page(raw: &[u8], offset: usize, limit: usize) -> Result<CurrentPage, &'static str> {
    let bad = "Unexpected patch feed schema or page identity.";
    if raw.len() > crate::MAX_NOTE_BYTES || limit == 0 || !offset.is_multiple_of(limit) {
        return Err(bad);
    }
    let root: Value = serde_json::from_slice(raw).map_err(|_| bad)?;
    let meta = &root["meta"]["pagination"];
    let integer = |key| {
        meta[key]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(bad)
    };
    let total = integer("total")?;
    let count = integer("count")?;
    let page = integer("currentPage")?;
    let per_page = integer("perPage")?;
    let end = integer("totalPages")?;
    let rows = root["data"].as_array().ok_or(bad)?;
    if rows.len() != count
        || count != total.saturating_sub(offset).min(limit)
        || per_page != limit
        || page != offset / limit + 1
        || end != total.div_ceil(limit)
        || (total > 0 && offset >= total)
    {
        return Err(bad);
    }
    Ok(CurrentPage {
        total,
        rows: rows.clone(),
    })
}

fn walk_current(
    report: &mut HistoryPull,
    mut get: impl FnMut(usize) -> Result<Vec<u8>, String>,
    cancel: &impl Fn() -> bool,
) {
    let mut source_ids = BTreeSet::new();
    let mut fixed_total = None;
    let mut body_bytes = 0usize;
    for page_no in 0..MAX_INDEX_PAGES {
        if cancel() {
            report.cancelled = true;
            return;
        }
        let offset = usize::from(page_no) * CURRENT_LIMIT;
        let result = get(offset)
            .and_then(|raw| current_page(&raw, offset, CURRENT_LIMIT).map_err(str::to_owned));
        let page = match result {
            Ok(p) => p,
            Err(error) => {
                report.gap(format!(
                    "Current patch feed stopped at page {}: {error}",
                    page_no + 1
                ));
                return;
            }
        };
        if fixed_total.is_some_and(|n| n != page.total) {
            report.gap("Current feed changed while paging; pull again for a consistent report.");
            return;
        }
        let ids = page
            .rows
            .iter()
            .map(|row| row["id"].as_u64().filter(|n| *n > 0))
            .collect::<Option<Vec<_>>>();
        let Some(ids) = ids else {
            report.gap(format!(
                "Current feed page {} has an unverifiable post ID.",
                page_no + 1
            ));
            return;
        };
        let page_set = ids.iter().copied().collect::<BTreeSet<_>>();
        if page_set.len() != ids.len() || !page_set.is_disjoint(&source_ids) {
            report.gap(format!(
                "Current feed page {} repeats post IDs; stopped before staging that page.",
                page_no + 1
            ));
            return;
        }
        source_ids.extend(page_set);
        fixed_total = Some(page.total);
        report.current_pages += 1;
        for (id, row) in ids.into_iter().zip(&page.rows) {
            if !row["tags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|tag| tag["id"] == "patch-notes"))
            {
                report.gap(format!(
                    "Current feed post {id} is not tagged as official patch notes."
                ));
                continue;
            }
            match parse_post(id, row) {
                Ok(note) => {
                    if report.notes.len() >= crate::MAX_ARCHIVE_ENTRIES
                        || body_bytes.saturating_add(note.note.body().len())
                            > crate::MAX_ARCHIVE_BODY_BYTES
                    {
                        report.gap("Current feed reached the local archive capacity; other notes were not pulled.");
                        return;
                    }
                    body_bytes += note.note.body().len();
                    report.notes.push(note);
                }
                Err(Error::UnexpectedPost) => report.gap(format!(
                    "Current feed post {id} is not a recognized English staff release note."
                )),
                Err(error) => report.gap(format!("Current feed post {id} was not usable: {error}")),
            }
        }
        if offset + page.rows.len() == page.total {
            report.current_index_end = true;
            if !report.notes.iter().any(|e| e.note.source() == LAUNCH) {
                report.gap("The canonical 1.0 launch note is missing from this current feed.");
            }
            return;
        }
    }
    report.gap("Current feed reached the safety page limit; later pages were not pulled.");
}

fn legacy_title(topic: &discovery::DiscoveredTopic) -> bool {
    let title = topic.title.to_ascii_lowercase();
    title.contains("patch")
        || title.contains("hotfix")
        || title.starts_with("content update ")
        || (topic.title_version.is_some()
            && (title.contains("restart") || title.contains("maintenance")))
}

fn walk_legacy(
    report: &mut HistoryPull,
    mut page_get: impl FnMut(u16) -> Result<discovery::IndexPage, discovery::Error>,
    mut note_get: impl FnMut(
        &discovery::DiscoveredTopic,
    ) -> Result<discovery::TopicPost, discovery::Error>,
    cancel: &impl Fn() -> bool,
) {
    report.legacy_index_end = Some(false);
    let mut topics = BTreeMap::<SourceTopic, discovery::DiscoveredTopic>::new();
    let mut conflicted = BTreeSet::new();
    let mut seen_pages = BTreeSet::new();
    for index in 1..=MAX_INDEX_PAGES {
        if cancel() {
            report.cancelled = true;
            return;
        }
        let page = match page_get(index) {
            Ok(p) if p.page == index && p.pagination_verified => p,
            Ok(_) => {
                report.gap(format!(
                    "Historical index page {index} did not verify its requested pagination."
                ));
                break;
            }
            Err(error) => {
                report.gap(format!(
                    "Historical index page {index} could not be pulled: {error}"
                ));
                break;
            }
        };
        let sources = page.topics.iter().map(|t| t.topic).collect::<BTreeSet<_>>();
        if sources.is_empty() {
            report.gap(format!(
                "Historical index page {index} has no staff topics despite being linked by the preceding page. Stopped rather than assuming later pages cover missing history."
            ));
            break;
        }
        if !seen_pages.insert(sources) {
            report.gap(format!(
                "Historical index page {index} repeated a previous page; stopped at that page."
            ));
            break;
        }
        report.legacy_pages += 1;
        if page.ambiguous_rows > 0 {
            report.gap(format!(
                "Historical index page {index} contains {} unverified staff-origin row(s).",
                page.ambiguous_rows
            ));
        }
        for topic in page.topics {
            if !legacy_title(&topic) || conflicted.contains(&topic.topic) {
                continue;
            }
            if let Some(old) = topics.get(&topic.topic) {
                if old != &topic {
                    report.gap(format!(
                        "Historical index gave conflicting metadata for {}.",
                        topic.topic
                    ));
                    topics.remove(&topic.topic);
                    conflicted.insert(topic.topic);
                }
            } else {
                topics.insert(topic.topic, topic);
            }
        }
        if page.next_page.is_none() {
            report.legacy_index_end = Some(true);
            break;
        }
        if page.next_page != index.checked_add(1) {
            report.gap(format!(
                "Historical index page {index} did not link to its immediate successor."
            ));
            break;
        }
    }
    if report.legacy_index_end == Some(false) && report.legacy_pages == MAX_INDEX_PAGES {
        report.gap("Historical feed reached the safety page limit; other pages were not pulled.");
    }
    let mut body_bytes = report
        .notes
        .iter()
        .map(|e| e.note.body().len())
        .sum::<usize>();
    for topic in topics.into_values() {
        if cancel() {
            report.cancelled = true;
            return;
        }
        let Some(version) = topic.title_version else {
            report.gap(format!(
                "Historical patch title needs a version review: {} ({})",
                topic.title, topic.topic
            ));
            continue;
        };
        if topic.topic == LEGACY_LAUNCH_LINK {
            // The old forum announcement redirects readers to the current
            // source of truth. Do not stage a second copy as another release.
            if !report.notes.iter().any(|e| e.note.source() == LAUNCH) {
                report.gap("Historical site links to the canonical 1.0 launch note, but that note was not pulled.");
            }
            continue;
        }
        let post = match note_get(&topic) {
            Ok(p) if p.topic == topic.topic => p,
            Ok(_) => {
                report.gap(format!("Historical post identity changed: {}", topic.topic));
                continue;
            }
            Err(error) => {
                report.gap(format!(
                    "Historical note {} could not be pulled: {error}",
                    topic.topic
                ));
                continue;
            }
        };
        let found = post
            .posted
            .explicit_datetime
            .as_deref()
            .and_then(discovery::normalized_utc);
        let Some((date, published_at)) = found else {
            report.gap(format!(
                "Historical post {} lacks an unambiguous UTC timestamp; review it manually.",
                topic.topic
            ));
            continue;
        };
        if post.posted.date_utc != Some(date)
            || topic
                .posted
                .explicit_datetime
                .as_deref()
                .and_then(discovery::normalized_utc)
                .is_some_and(|(_, ts)| ts != published_at)
        {
            report.gap(format!(
                "Historical index and first post disagree on the UTC instant for {}.",
                topic.topic
            ));
            continue;
        }
        let Ok(note) = Note::new(version, date, post.topic, &post.text) else {
            report.gap(format!(
                "Historical note {} exceeded text limits or had an unusable body.",
                topic.topic
            ));
            continue;
        };
        if report.notes.len() >= crate::MAX_ARCHIVE_ENTRIES
            || body_bytes.saturating_add(note.body().len()) > crate::MAX_ARCHIVE_BODY_BYTES
        {
            report.gap(
                "Patch acquisition reached the local archive capacity; some notes were not pulled.",
            );
            break;
        }
        body_bytes += note.body().len();
        let hotfix_number = title_version(&post.title).and_then(|(_, n)| n);
        report.notes.push(PulledNote {
            note,
            published_at,
            title: post.title,
            hotfix_number,
        });
    }
}

/// Only call after a user requests anonymous read-only official acquisition.
/// The report is inert evidence. It does not update the active catalog or saves.
pub fn pull_history(scope: HistoryScope, cancel: impl Fn() -> bool) -> HistoryPull {
    let mut report = HistoryPull::default();
    let page = |offset| {
        let url = format!(
            "{CURRENT_URL}?tags%5B%5D=patch-notes&sort=new&offset={offset}&limit={CURRENT_LIMIT}"
        );
        discovery::fetch_fixed(&url, "application/json").map_err(|error| error.to_string())
    };
    walk_current(&mut report, page, &cancel);
    report.current_gap_count = report.gaps.len();
    if scope == HistoryScope::All && !report.cancelled {
        let pause = || std::thread::sleep(std::time::Duration::from_millis(160));
        walk_legacy(
            &mut report,
            |page| {
                pause();
                discovery::fetch_index_page(page)
            },
            |topic| {
                pause();
                discovery::fetch_topic(topic)
            },
            &cancel,
        );
    }
    report.cancelled |= cancel();
    report.notes.sort_by(|a, b| {
        (&a.published_at, a.note.version(), a.note.source()).cmp(&(
            &b.published_at,
            b.note.version(),
            b.note.source(),
        ))
    });
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(id: u64, title: &str, instant: &str) -> Value {
        json!({"id": id, "title": title, "createTime": instant,
          "type": "patch_notes", "locale": "en_US", "author": {"staff": true},
          "tags": [{"id":"patch-notes"}],
          "content": {"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Synthetic evidence."}]}]}})
    }
    fn response(rows: Vec<Value>, total: usize, page: usize) -> Vec<u8> {
        json!({"data":rows,"meta":{"pagination":{"currentPage":page,"perPage":CURRENT_LIMIT,
             "totalPages":total.div_ceil(CURRENT_LIMIT),"total":total,"count": rows.len()}}})
        .to_string()
        .into_bytes()
    }

    #[test]
    fn current_pagination_identity_no_silent_duplicates_and_numbered_hotfix() {
        let first = (1..=10)
            .map(|id| row(id, "1.0.0c Hotfix 2", "2026-12-17T04:55:02+00:00"))
            .collect::<Vec<_>>();
        let mut report = HistoryPull::default();
        walk_current(
            &mut report,
            |offset| match offset {
                0 => Ok(response(first.clone(), 11, 1)),
                10 => Ok(response(
                    vec![row(10, "1.0.0c Hotfix 2", "2026-12-17T04:55:02Z")],
                    11,
                    2,
                )),
                _ => panic!("unexpected fetch"),
            },
            &|| false,
        );
        assert_eq!(report.current_pages, 1);
        assert_eq!(report.notes.len(), 10);
        assert_eq!(report.notes[0].hotfix_number, Some(2));
        assert_eq!(
            report.notes[0].published_at,
            "2026-12-17T04:55:02.000000000Z"
        );
        assert!(!report.clean_indexes());
        assert!(report.gaps[0].contains("repeats post IDs"));
    }

    #[test]
    fn archive_surfaces_missing_and_mislabeled_pages() {
        let first = vec![row(
            683,
            "Content Update 1.0.0 — Path of Exile 2: Full Release",
            "2026-12-08T01:14:23Z",
        )];
        let mut report = HistoryPull::default();
        walk_current(&mut report, |_| Ok(response(first.clone(), 1, 1)), &|| {
            false
        });
        assert!(report.clean_indexes());
        assert_eq!(report.notes[0].note.version().to_string(), "1.0.0");
        assert!(current_page(&response(first, 1, 1), 10, CURRENT_LIMIT).is_err());
        let mut missing = HistoryPull::default();
        walk_current(&mut missing, |_| Err("offline".into()), &|| false);
        assert!(!missing.clean_indexes());
        assert!(missing.gaps[0].contains("offline"));
        let mut stopped = HistoryPull::default();
        walk_current(&mut stopped, |_| panic!("cancelled"), &|| true);
        assert!(stopped.cancelled);
    }

    #[test]
    fn historical_walk_stops_at_repeated_or_mismatched_page_and_keeps_good_evidence() {
        let t = discovery::DiscoveredTopic {
            topic: SourceTopic::LegacyForum(111),
            title: "0.1.0 Patch Notes".into(),
            author: "GGG".into(),
            profile_path: "/account/view-profile/GGG-0000".into(),
            title_version: Some("0.1.0".parse().unwrap()),
            posted: discovery::Posted {
                display: None,
                date_utc: Some("2024-12-06".parse().unwrap()),
                explicit_datetime: Some("2024-12-06T14:13:20Z".into()),
            },
        };
        let mut r = HistoryPull::default();
        walk_legacy(
            &mut r,
            |index| {
                Ok(discovery::IndexPage {
                    page: index,
                    topics: vec![t.clone()],
                    skipped_non_staff: 0,
                    ambiguous_rows: 0,
                    next_page: Some(index + 1),
                    pagination_verified: true,
                })
            },
            |source| {
                Ok(discovery::TopicPost {
                    topic: source.topic,
                    title: source.title.clone(),
                    author: source.author.clone(),
                    posted: source.posted.clone(),
                    text: "Synthetic body".into(),
                    community_links: vec![],
                })
            },
            &|| false,
        );
        assert_eq!(r.notes.len(), 1);
        assert_eq!(r.legacy_pages, 1);
        assert_eq!(r.legacy_index_end, Some(false));
        assert!(r.gaps[0].contains("repeated"));
    }

    #[test]
    #[ignore = "large explicit anonymous historical archive request"]
    fn official_full_history_live() {
        let report = pull_history(HistoryScope::All, || false);
        eprintln!(
            "{} notes; current pages {}; historical pages {}; endpoints {} / {:?}; {} gaps",
            report.notes.len(),
            report.current_pages,
            report.legacy_pages,
            report.current_index_end,
            report.legacy_index_end,
            report.gaps.len()
        );
        for gap in &report.gaps {
            eprintln!("{gap}");
        }
        assert!(report.current_index_end);
        assert!(report.legacy_pages >= 10);
        assert!(report.legacy_index_end == Some(true) || !report.gaps.is_empty());
        assert!(
            report
                .notes
                .iter()
                .any(|entry| entry.note.source() == SourceTopic::LegacyForum(3740562))
        );
        assert!(
            report
                .notes
                .iter()
                .any(|entry| entry.note.source() == SourceTopic::LegacyForum(4000864))
        );
        assert!(
            report
                .notes
                .iter()
                .any(|entry| entry.note.version().to_string() == "0.1.0")
        );
        assert!(
            report
                .notes
                .iter()
                .any(|entry| entry.note.version().to_string() == "1.0.0c")
        );
    }
    #[test]
    #[ignore = "explicit anonymous request to the current GGG patch-note listing"]
    fn official_current_feed_live() {
        let report = pull_history(HistoryScope::Current, || false);
        assert!(report.clean_indexes(), "{:?}", report.gaps);
        assert!(report.notes.iter().any(|n| n.note.source() == LAUNCH));
        assert!(report.notes.iter().any(|n| n.note.source()
            == (SourceTopic::PoE2Community {
                post: 2941,
                comment: None
            })));
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.note.version().to_string() == "1.0.0c")
        );
        assert!(
            report
                .notes
                .windows(2)
                .all(|w| w[0].published_at <= w[1].published_at)
        );
        eprintln!(
            "{} verified current notes on {} page(s).",
            report.notes.len(),
            report.current_pages
        );
    }
}
