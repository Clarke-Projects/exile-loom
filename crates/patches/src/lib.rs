//! An review ledger and ordered replay for locally mapped PoE2 patch evidence.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

pub const OFFICIAL_INDEX: &str = "https://www.pathofexile.com/forum/view-forum/2212";
pub const MAX_NOTE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ARCHIVE_ENTRIES: usize = 2_048;
pub const MAX_ARCHIVE_BODY_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    TooLarge,
    ArchiveFull,
    Header,
    InvalidVersion,
    InvalidDate,
    InvalidTopic,
    EmptyBody,
    BadCharacters,
    UnknownHash,
    ReviewAlreadyRecorded,
    ConflictingAcceptance,
    InvalidReviewer,
    InvalidCoverage,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge=>"The local patch note exceeds the archive size limit.",
            Self::ArchiveFull=>"The staging archive is full.",
            Self::Header=>"Expected a poe2-patch-note-v1 header, Version, Date-UTC, Source and an empty separator line.",
            Self::InvalidVersion=>"Expected three or four numeric patch components, optionally followed by a lowercase hotfix letter.",
            Self::InvalidDate=>"Expected a valid Gregorian UTC date written YYYY-MM-DD.",
            Self::InvalidTopic=>"Expected an HTTPS official PoE forum or English PoE2 community post URL without query or fragment.",
            Self::EmptyBody=>"The local patch note has no body.",
            Self::BadCharacters=>"The note contains a control character other than a newline or tab.",
            Self::UnknownHash=>"No staged note has this canonical hash.",
            Self::ReviewAlreadyRecorded=>"This note already has a final review record.",
            Self::ConflictingAcceptance=>"A different note for this topic has already been accepted.",
            Self::InvalidReviewer=>"A review needs a nonempty reviewer and rationale.",
            Self::InvalidCoverage=>"The explicit expected coverage list is empty, duplicate, overlapping or has an invalid UTC date window.",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct DateUtc(u16, u8, u8);
impl FromStr for DateUtc {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        let b = s.as_bytes();
        if b.len() != 10
            || b[4] != b'-'
            || b[7] != b'-'
            || !b
                .iter()
                .enumerate()
                .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
        {
            return Err(Error::InvalidDate);
        }
        let y: u16 = s[..4].parse().map_err(|_| Error::InvalidDate)?;
        let m: u8 = s[5..7].parse().map_err(|_| Error::InvalidDate)?;
        let d: u8 = s[8..].parse().map_err(|_| Error::InvalidDate)?;
        let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
        let max = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => 0,
        };
        if y == 0 || d == 0 || d > max {
            return Err(Error::InvalidDate);
        }
        Ok(Self(y, m, d))
    }
}
impl fmt::Display for DateUtc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Version {
    base: [u16; 3],
    revision: Option<u16>,
    hotfix: Option<u8>,
}
impl FromStr for Version {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        let (digits, hotfix) = match s.as_bytes().last() {
            Some(&c) if c.is_ascii_lowercase() => (&s[..s.len() - 1], Some(c)),
            _ => (s, None),
        };
        let mut v = digits.split('.');
        let mut next = || -> Result<Option<u16>, Error> {
            v.next()
                .map(|t| {
                    if t.is_empty()
                        || (t.len() > 1 && t.starts_with('0'))
                        || !t.bytes().all(|b| b.is_ascii_digit())
                    {
                        return Err(Error::InvalidVersion);
                    }
                    t.parse().map_err(|_| Error::InvalidVersion)
                })
                .transpose()
        };
        let mut base = [0; 3];
        for n in &mut base {
            *n = next()?.ok_or(Error::InvalidVersion)?;
        }
        let revision = next()?;
        if v.next().is_some() {
            return Err(Error::InvalidVersion);
        }
        Ok(Self {
            base,
            revision,
            hotfix,
        })
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.base[0], self.base[1], self.base[2])?;
        if let Some(n) = self.revision {
            write!(f, ".{n}")?;
        }
        if let Some(l) = self.hotfix {
            write!(f, "{}", char::from(l))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum SourceTopic {
    LegacyForum(u64),
    PoE2Community { post: u64, comment: Option<u64> },
}
impl FromStr for SourceTopic {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        fn id(s: &str) -> Result<u64, Error> {
            if s.starts_with('0') || s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
                return Err(Error::InvalidTopic);
            }
            s.parse().map_err(|_| Error::InvalidTopic)
        }
        let s = s.strip_suffix('/').unwrap_or(s);
        if let Some(path) = s
            .strip_prefix("https://www.pathofexile.com/forum/view-thread/")
            .or_else(|| s.strip_prefix("https://pathofexile.com/forum/view-thread/"))
        {
            return Ok(Self::LegacyForum(id(path)?));
        }
        let path = s
            .strip_prefix("https://pathofexile2.com/")
            .or_else(|| s.strip_prefix("https://www.pathofexile2.com/"))
            .ok_or(Error::InvalidTopic)?;
        let path = path.strip_prefix("en/").unwrap_or(path);
        let path = path
            .strip_prefix("community/post/")
            .ok_or(Error::InvalidTopic)?;
        let (post, comment) = match path.split_once("/comment/") {
            Some((post, comment)) => (id(post)?, Some(id(comment)?)),
            None => (id(path)?, None),
        };
        Ok(Self::PoE2Community { post, comment })
    }
}
impl fmt::Display for SourceTopic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LegacyForum(id) => {
                write!(f, "https://www.pathofexile.com/forum/view-thread/{id}")
            }
            Self::PoE2Community { post, comment } => {
                write!(f, "https://pathofexile2.com/en/community/post/{post}")?;
                if let Some(comment) = comment {
                    write!(f, "/comment/{comment}")?;
                }
                Ok(())
            }
        }
    }
}
pub type Hash = [u8; 32];
pub fn hash_hex(h: &Hash) -> String {
    h.iter().map(|v| format!("{v:02x}")).collect()
}
fn field(hash: &mut Sha256, data: &str) {
    hash.update((data.len() as u64).to_be_bytes());
    hash.update(data.as_bytes());
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Note {
    version: Version,
    date: DateUtc,
    source: SourceTopic,
    body: String,
    hash: Hash,
}
impl Note {
    pub fn parse_local(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_NOTE_BYTES {
            return Err(Error::TooLarge);
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut l = text.splitn(6, '\n');
        if l.next().map(|s| s.strip_suffix('\r').unwrap_or(s)) != Some("poe2-patch-note-v1") {
            return Err(Error::Header);
        }
        let mut next = |prefix: &str| {
            l.next()
                .and_then(|s| s.strip_suffix('\r').unwrap_or(s).strip_prefix(prefix))
                .ok_or(Error::Header)
        };
        let version = next("Version: ")?.parse()?;
        let date = next("Date-UTC: ")?.parse()?;
        let source = next("Source: ")?.parse()?;
        if !matches!(l.next(), Some("" | "\r")) {
            return Err(Error::Header);
        }
        Self::new(version, date, source, l.next().ok_or(Error::EmptyBody)?)
    }
    pub fn new(
        version: Version,
        date: DateUtc,
        source: SourceTopic,
        body: &str,
    ) -> Result<Self, Error> {
        if body.len() > MAX_NOTE_BYTES - 256 {
            return Err(Error::TooLarge);
        }
        if body.trim().is_empty() {
            return Err(Error::EmptyBody);
        }
        if body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(Error::BadCharacters);
        }
        let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
        let body_lines = normalized
            .split('\n')
            .map(|s| s.trim_end_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n");
        let canonical = body_lines.trim_end_matches('\n');
        let mut h = Sha256::new();
        field(&mut h, "poe2-patch-note-v1");
        field(&mut h, &version.to_string());
        field(&mut h, &date.to_string());
        field(&mut h, &source.to_string());
        field(&mut h, canonical);
        Ok(Self {
            version,
            date,
            source,
            body: body.into(),
            hash: h.finalize().into(),
        })
    }
    pub fn version(&self) -> Version {
        self.version
    }
    pub fn date(&self) -> DateUtc {
        self.date
    }
    pub fn source(&self) -> SourceTopic {
        self.source
    }
    pub fn canonical_hash(&self) -> Hash {
        self.hash
    }
    pub fn body(&self) -> &str {
        &self.body
    }
    /// Export with canonical header and the original body bytes.
    pub fn to_local_text(&self) -> String {
        format!(
            "poe2-patch-note-v1\nVersion: {}\nDate-UTC: {}\nSource: {}\n\n{}",
            self.version, self.date, self.source, self.body
        )
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    Accept,
    Reject,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Review {
    pub decision: Decision,
    pub reviewer: String,
    pub rationale: String,
    pub reviewed_on: DateUtc,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub note: Note,
    pub review: Option<Review>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stage {
    Staged(Hash),
    Duplicate(Hash),
    Conflict { added: Hash, others: Vec<Hash> },
}
#[derive(Default, Debug)]
pub struct Archive {
    entries: BTreeMap<Hash, Entry>,
    body_bytes: usize,
}
impl Archive {
    pub fn entries(&self) -> impl Iterator<Item = (&Hash, &Entry)> {
        self.entries.iter()
    }
    pub fn stage(&mut self, note: Note) -> Result<Stage, Error> {
        let h = note.hash;
        if self.entries.contains_key(&h) {
            return Ok(Stage::Duplicate(h));
        }
        if self.entries.len() >= MAX_ARCHIVE_ENTRIES
            || self.body_bytes + note.body.len() > MAX_ARCHIVE_BODY_BYTES
        {
            return Err(Error::ArchiveFull);
        }
        let mut others = Vec::new();
        for (hash, e) in &self.entries {
            if e.note.source == note.source {
                others.push(*hash);
            }
        }
        self.body_bytes += note.body.len();
        self.entries.insert(h, Entry { note, review: None });
        if others.is_empty() {
            Ok(Stage::Staged(h))
        } else {
            Ok(Stage::Conflict { added: h, others })
        }
    }
    /// A review is an explicit human assertion, not URL verification. Reject
    /// conflicting alternates before treating an accepted note as covered.
    pub fn review(&mut self, hash: &Hash, review: Review) -> Result<(), Error> {
        let e = self.entries.get(hash).ok_or(Error::UnknownHash)?;
        if e.review.is_some() {
            return Err(Error::ReviewAlreadyRecorded);
        }
        fn ok(s: &str, max: usize) -> bool {
            !s.trim().is_empty() && s.len() <= max && !s.chars().any(|c| c.is_control())
        }
        if !ok(&review.reviewer, 128) || !ok(&review.rationale, 1024) {
            return Err(Error::InvalidReviewer);
        }
        if review.decision == Decision::Accept
            && self
                .entries
                .iter()
                .any(|(h, n)| h != hash && e.note.source == n.note.source && accepted(n))
        {
            return Err(Error::ConflictingAcceptance);
        }
        self.entries.get_mut(hash).unwrap().review = Some(review);
        Ok(())
    }
    pub fn coverage(&self, plan: &CoveragePlan) -> Coverage {
        let mut rows = Vec::new();
        let mut used = BTreeSet::new();
        let mut previous_date = None;
        for target in &plan.expected {
            let topic_match = |e: &Entry| target.source.is_some_and(|topic| e.note.source == topic);
            let applicable: Vec<_> = self
                .entries
                .iter()
                .filter(|(_, e)| {
                    topic_match(e) || (target.source.is_none() && e.note.version == target.version)
                })
                .collect();
            used.extend(applicable.iter().map(|(h, _)| **h));
            let unavailable = applicable.is_empty();
            let nonrejected: Vec<_> = applicable.iter().filter(|(_, e)| !rejected(e)).collect();
            let mut candidates: Vec<Hash> = nonrejected.iter().map(|(h, _)| **h).collect();
            let mut status = if unavailable {
                CoverageStatus::Missing
            } else if candidates.is_empty() {
                candidates = applicable.iter().map(|(h, _)| **h).collect();
                CoverageStatus::Rejected
            } else if let [one] = nonrejected.as_slice() {
                let (h, e) = **one;
                let source_conflict = self.entries.iter().any(|(other_hash, other)| {
                    other_hash != h && !rejected(other) && other.note.source == e.note.source
                });
                if source_conflict {
                    CoverageStatus::Conflict
                } else if e.note.version != target.version {
                    CoverageStatus::WrongVersion
                } else if plan
                    .window
                    .is_some_and(|(lo, hi)| e.note.date < lo || e.note.date > hi)
                {
                    CoverageStatus::OutsideWindow
                } else if !accepted(e) {
                    CoverageStatus::AwaitingReview
                } else if previous_date.is_some_and(|date| e.note.date < date) {
                    CoverageStatus::DateOutOfOrder
                } else {
                    previous_date = Some(e.note.date);
                    CoverageStatus::Covered
                }
            } else {
                CoverageStatus::Conflict
            };
            // Expose all nonrejected same-topic siblings in a version-only row too.
            if status == CoverageStatus::Conflict
                && candidates.len() == 1
                && let Some((_, entry)) = nonrejected.first()
            {
                candidates.extend(
                    self.entries
                        .iter()
                        .filter(|(h, e)| {
                            !rejected(e)
                                && e.note.source == entry.note.source
                                && **h != candidates[0]
                        })
                        .map(|(h, _)| *h)
                        .collect::<Vec<_>>(),
                );
                candidates.sort_unstable();
            }
            if status == CoverageStatus::Covered && candidates.len() != 1 {
                status = CoverageStatus::Conflict;
            }
            rows.push(CoverageRow {
                expected: *target,
                status,
                candidates,
            });
        }
        let extras = self
            .entries
            .keys()
            .filter(|h| !used.contains(*h))
            .copied()
            .collect();
        Coverage {
            rows,
            extras,
            window: plan.window,
        }
    }
}
fn accepted(e: &Entry) -> bool {
    e.review
        .as_ref()
        .is_some_and(|r| r.decision == Decision::Accept)
}
fn rejected(e: &Entry) -> bool {
    e.review
        .as_ref()
        .is_some_and(|r| r.decision == Decision::Reject)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Expected {
    pub version: Version,
    pub source: Option<SourceTopic>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoveragePlan {
    expected: Vec<Expected>,
    window: Option<(DateUtc, DateUtc)>,
}
impl CoveragePlan {
    /// The caller supplies authoritative expected order. No numerical gaps
    /// are inferred from version labels or from forum pages outside the plan.
    pub fn new(expected: Vec<Expected>, window: Option<(DateUtc, DateUtc)>) -> Result<Self, Error> {
        if expected.is_empty()
            || expected.len() > MAX_ARCHIVE_ENTRIES
            || window.is_some_and(|(a, b)| a > b)
        {
            return Err(Error::InvalidCoverage);
        }
        let mut topics = BTreeSet::new();
        let mut versions = BTreeMap::<Version, bool>::new();
        for e in &expected {
            if e.source.is_some_and(|s| !topics.insert(s)) {
                return Err(Error::InvalidCoverage);
            }
            let version_only = e.source.is_none();
            if versions
                .insert(e.version, version_only)
                .is_some_and(|previous| previous || version_only)
            {
                return Err(Error::InvalidCoverage);
            }
        }
        Ok(Self { expected, window })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoverageStatus {
    Covered,
    Missing,
    AwaitingReview,
    Rejected,
    Conflict,
    WrongVersion,
    OutsideWindow,
    DateOutOfOrder,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoverageRow {
    pub expected: Expected,
    pub status: CoverageStatus,
    pub candidates: Vec<Hash>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage {
    rows: Vec<CoverageRow>,
    /// Unplanned entries are visible but don't imply known gaps.
    extras: Vec<Hash>,
    window: Option<(DateUtc, DateUtc)>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplayManifest {
    /// Ordered reviewed note digests, not executable rules or a stat dataset.
    pub ordered_notes: Vec<Hash>,
    pub digest: Hash,
}
impl Coverage {
    pub fn rows(&self) -> &[CoverageRow] {
        &self.rows
    }
    pub fn extras(&self) -> &[Hash] {
        &self.extras
    }
    pub fn window(&self) -> Option<(DateUtc, DateUtc)> {
        self.window
    }

    pub fn manifest(&self) -> Option<ReplayManifest> {
        if self.rows.is_empty() {
            return None;
        }
        let mut h = Sha256::new();
        field(&mut h, "poe2-reviewed-patch-manifest-v1");
        if let Some((lo, hi)) = self.window {
            field(&mut h, &lo.to_string());
            field(&mut h, &hi.to_string());
        } else {
            field(&mut h, "");
            field(&mut h, "");
        }
        let mut ordered_notes = Vec::with_capacity(self.rows.len());
        for r in &self.rows {
            let &[hash] = r.candidates.as_slice() else {
                return None;
            };
            if r.status != CoverageStatus::Covered {
                return None;
            }
            field(&mut h, &r.expected.version.to_string());
            field(
                &mut h,
                &r.expected.source.map(|t| t.to_string()).unwrap_or_default(),
            );
            field(&mut h, &hash_hex(&hash));
            ordered_notes.push(hash);
        }
        Some(ReplayManifest {
            ordered_notes,
            digest: h.finalize().into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(v: &str, d: &str, id: usize, body: &str) -> Note {
        Note::new(
            v.parse().unwrap(),
            d.parse().unwrap(),
            format!("https://www.pathofexile.com/forum/view-thread/{id}")
                .parse()
                .unwrap(),
            body,
        )
        .unwrap()
    }
    fn r(decision: Decision) -> Review {
        Review {
            decision,
            reviewer: "Local reviewer".into(),
            rationale: "Read GGG topic and checked date/version.".into(),
            reviewed_on: "2026-12-17".parse().unwrap(),
        }
    }
    fn target(n: &Note, exact: bool) -> Expected {
        Expected {
            version: n.version,
            source: exact.then_some(n.source),
        }
    }
    #[test]
    fn current_official_community_note_stages_without_colliding_with_legacy() {
        let local = |source: &str| {
            format!(
                "poe2-patch-note-v1\nVersion: 1.0.0c\nDate-UTC: 2026-12-17\nSource: {source}\n\nFixture body"
            )
        };
        let canonical = "https://pathofexile2.com/en/community/post/12865";
        let a = Note::parse_local(&local(canonical)).unwrap();
        let b = Note::parse_local(&local("https://www.pathofexile2.com/community/post/12865/"))
            .unwrap();
        assert_eq!(a.source().to_string(), canonical);
        assert_eq!(a.canonical_hash(), b.canonical_hash());
        assert_ne!(
            a.source(),
            "https://pathofexile.com/forum/view-thread/12865"
                .parse()
                .unwrap()
        );
        assert_ne!(
            a.source(),
            "https://pathofexile2.com/community/post/12865/comment/1"
                .parse()
                .unwrap()
        );
        assert_eq!(a, Note::parse_local(&a.to_local_text()).unwrap());
        for url in [
            "https://pathofexile2.com.example.org/en/community/post/12865",
            "https://pathofexile2.com@evil.example/en/community/post/12865",
            "https://pathofexile2.com/en/community/post/12865?query=1",
            "https://pathofexile2.com/en/community/post/12865#comment",
            "https://pathofexile2.com/en/community/post/%31",
            "https://pathofexile2.com/en/community/post/12865/comment/0",
            "https://pathofexile2.com/fr/community/post/12865",
        ] {
            assert_eq!(
                url.parse::<SourceTopic>(),
                Err(Error::InvalidTopic),
                "{url}"
            );
        }
    }

    #[test]
    fn note_contract_and_deceptive_urls() {
        let v = "\u{feff}poe2-patch-note-v1\r\nVersion: 1.0.0.4\r\nDate-UTC: 2026-12-16\r\nSource: https://pathofexile.com/forum/view-thread/1234/\r\n\r\nÄnderung\t\r\nLine two\r\n\r\n";
        let a = Note::parse_local(v).unwrap();
        assert_eq!(a.body(), "Änderung\t\r\nLine two\r\n\r\n");
        assert_eq!(
            a.source().to_string(),
            "https://www.pathofexile.com/forum/view-thread/1234"
        );
        assert_eq!(a.version().to_string(), "1.0.0.4");
        assert_eq!(a.date().to_string(), "2026-12-16");
        let b = n("1.0.0.4", "2026-12-16", 1234, "Änderung\nLine two");
        assert_eq!(a.canonical_hash(), b.canonical_hash());
        assert_eq!(Note::parse_local(&a.to_local_text()).unwrap(), a);
        assert!(Note::parse_local(&v.replace("2026-12-16", "2026-02-29")).is_err());
        assert!(Note::parse_local(&v.replace("Version: ", "version: ")).is_err());
        for malformed in [
            "http://www.pathofexile.com/forum/view-thread/123",
            "https://pathofexile.com.evil.example/forum/view-thread/123",
            "https://pathofexile.com@evil.example/forum/view-thread/123",
            "https://www.pathofexile.com/forum/view-thread/%31",
            "https://www.pathofexile.com/forum/view-thread/123?utm_source=x",
            "https://www.pathofexile.com/forum/view-thread/123#p999",
            "https://www.pathofexile.com/forum/view-forum/2212",
            "https://www.pathofexile.com/forum/view-thread/123/page/2",
        ] {
            assert_eq!(malformed.parse::<SourceTopic>(), Err(Error::InvalidTopic));
        }
        for v in [
            "1.0",
            "01.0.0",
            "1.0.0AA",
            "1.0.0.0.5",
            "1.0.-1",
            "1.0.0-rc",
        ] {
            assert_eq!(v.parse::<Version>(), Err(Error::InvalidVersion));
        }
        assert!("2000-02-29".parse::<DateUtc>().is_ok());
        assert!("2100-02-29".parse::<DateUtc>().is_err());
        assert_eq!("0.5.5e".parse::<Version>().unwrap().to_string(), "0.5.5e");
    }
    #[test]
    fn evidence_conflict_and_review_do_not_silently_disappear() {
        let n1 = n("1.0.0.4", "2026-12-16", 2, "GGG notes");
        let n2 = n(
            "1.0.0.5",
            "2026-12-16",
            2,
            "Different revision claim for same topic",
        );
        let (h1, h2) = (n1.hash, n2.hash);
        let mut a = Archive::default();
        assert_eq!(a.stage(n1.clone()), Ok(Stage::Staged(h1)));
        assert_eq!(a.stage(n1.clone()), Ok(Stage::Duplicate(h1)));
        assert_eq!(
            a.stage(n2),
            Ok(Stage::Conflict {
                added: h2,
                others: vec![h1]
            })
        );
        let p = CoveragePlan::new(vec![target(&n1, false)], None).unwrap();
        assert_eq!(a.coverage(&p).rows[0].status, CoverageStatus::Conflict);
        assert!(a.coverage(&p).manifest().is_none());
        assert_eq!(a.review(&h1, r(Decision::Accept)), Ok(()));
        assert_eq!(
            a.review(&h2, r(Decision::Accept)),
            Err(Error::ConflictingAcceptance)
        );
        assert!(a.coverage(&p).manifest().is_none());
        assert_eq!(a.review(&h2, r(Decision::Reject)), Ok(()));
        assert_eq!(a.coverage(&p).manifest().unwrap().ordered_notes, [h1]);
        assert_eq!(
            a.review(&h1, r(Decision::Reject)),
            Err(Error::ReviewAlreadyRecorded)
        );
    }
    #[test]
    fn explicit_topics_coverage_and_manifest_independent_of_ingest_order() {
        let n1 = n("0.5.5e", "2026-10-06", 1, "Notes");
        let n2 = n("0.5.5e", "2026-10-28", 2, "Hotfix");
        let n3 = n("1.0.0", "2026-12-08", 3, "Content release");
        let window = Some(("2026-10-01".parse().unwrap(), "2026-12-16".parse().unwrap()));
        let mut a = Archive::default();
        let make = |ns: &[Note]| {
            CoveragePlan::new(ns.iter().map(|n| target(n, true)).collect(), window).unwrap()
        };
        let notices = [n1.clone(), n2.clone(), n3.clone()];
        let p = make(&notices);
        assert_eq!(a.coverage(&p).rows[0].status, CoverageStatus::Missing);
        for n in notices.iter().rev() {
            assert_eq!(a.stage(n.clone()), Ok(Stage::Staged(n.hash)));
            assert_eq!(a.review(&n.hash, r(Decision::Accept)), Ok(()));
        }
        let ambiguous = CoveragePlan::new(vec![target(&n1, false)], None).unwrap();
        assert_eq!(
            a.coverage(&ambiguous).rows[0].status,
            CoverageStatus::Conflict
        );
        let overlap = CoveragePlan::new(vec![target(&n1, false), target(&n2, true)], None);
        assert_eq!(overlap, Err(Error::InvalidCoverage));
        let mut b = Archive::default();
        for n in &notices {
            b.stage(n.clone()).unwrap();
            b.review(&n.hash, r(Decision::Accept)).unwrap();
        }
        assert_eq!(a.coverage(&p).manifest(), b.coverage(&p).manifest());
        let bad = make(&[n2, n1, n3]);
        assert_eq!(
            a.coverage(&bad).rows[1].status,
            CoverageStatus::DateOutOfOrder
        );
        assert!(a.coverage(&bad).manifest().is_none());
    }
    #[test]
    fn rejected_unreviewed_mismatched_and_outside_window_are_explicit() {
        let note = n("1.0.0.2", "2026-12-13", 123, "An edit");
        let t = target(&note, true);
        let plan = |target| CoveragePlan::new(vec![target], None).unwrap();
        let mut a = Archive::default();
        a.stage(note.clone()).unwrap();
        assert_eq!(
            a.coverage(&plan(t)).rows[0].status,
            CoverageStatus::AwaitingReview
        );
        let wrong = Expected {
            version: "1.0.0.4".parse().unwrap(),
            ..t
        };
        assert_eq!(
            a.coverage(&plan(wrong)).rows[0].status,
            CoverageStatus::WrongVersion
        );
        let outside = CoveragePlan::new(
            vec![t],
            Some(("2026-12-15".parse().unwrap(), "2026-12-16".parse().unwrap())),
        )
        .unwrap();
        assert_eq!(
            a.coverage(&outside).rows[0].status,
            CoverageStatus::OutsideWindow
        );
        a.review(&note.hash, r(Decision::Reject)).unwrap();
        assert_eq!(
            a.coverage(&plan(t)).rows[0].status,
            CoverageStatus::Rejected
        );
    }
}

pub mod store;

pub mod discovery;

pub mod current;

pub mod replay;

pub mod client_source;

pub mod source_tables;

pub mod direct_source;

pub mod resource_guard;

pub mod official_tree;
