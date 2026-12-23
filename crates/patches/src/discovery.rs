//! Optional, read-only discovery for GGG's historical PoE2 Early Access forum.
//! Offline parsing does not prove that supplied bytes originated from GGG.
//! Only the explicit fetch functions contact the fixed HTTPS origin.
pub mod artwork;

use super::{DateUtc, OFFICIAL_INDEX, SourceTopic, Version};
use html5ever::{
    QualName,
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
        states::RawKind,
    },
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::process::{Command, Stdio};

const ORIGIN: &str = "https://www.pathofexile.com";
pub const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_PAGES_PER_SCAN: u16 = 8;
const MAX_PAGE_NUMBER: u16 = 1000;
const MAX_TAGS: usize = 65_536;
const MAX_DEPTH: usize = 100;
const MEDIUM: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPage,
    TooLarge,
    InvalidHtml,
    NotOfficialForum,
    TopicMismatch,
    MissingStaffPost,
    Transport,
}
impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::InvalidPage=>"Invalid page number or capped pagination budget.",
            Self::TooLarge=>"Forum response exceeds the HTML or document complexity limit.",
            Self::InvalidHtml=>"Unable to parse the recognized public forum layout.",
            Self::NotOfficialForum=>"The document does not identify the expected PoE2 Early Access forum.",
            Self::TopicMismatch=>"The fetched original topic does not match the discovered title, topic or author.",
            Self::MissingStaffPost=>"The original first post is not an identifiable staff post.",
            Self::Transport=>"The explicit HTTPS fetch failed or returned a redirect, non-200 status, or unexpected content type.",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Posted {
    pub display: Option<String>,
    /// Known only with an explicit ISO offset or a supported source-declared
    /// timezone and locale. Never infer from device, locale alone, or HTTP Date.
    pub date_utc: Option<DateUtc>,
    /// Source timestamp, with an unambiguous resolved UTC offset.
    pub explicit_datetime: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredTopic {
    pub topic: SourceTopic,
    pub title: String,
    pub author: String,
    pub profile_path: String,
    pub posted: Posted,
    /// Optional title classification only; not a balance-data revision.
    pub title_version: Option<Version>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexPage {
    pub page: u16,
    pub topics: Vec<DiscoveredTopic>,
    pub skipped_non_staff: usize,
    pub ambiguous_rows: usize,
    pub next_page: Option<u16>,
    pub pagination_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovery {
    pub pages: Vec<IndexPage>,
    pub topics: Vec<DiscoveredTopic>,
    pub ambiguous_topics: Vec<SourceTopic>,
    pub resume_page: Option<u16>,
    /// Reached the end of this historical index, not complete patch coverage.
    pub reached_index_end: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopicPost {
    pub topic: SourceTopic,
    pub title: String,
    pub author: String,
    pub posted: Posted,
    /// First staff post only, rendered as inert text for manual review.
    pub text: String,
    /// Exact official PoE2 community post URLs found in the author's body.
    /// These are metadata only; this client never requests them.
    pub community_links: Vec<String>,
}

#[derive(Default)]
struct Node {
    name: String,
    attrs: Vec<(QualName, StrTendril)>,
    children: Vec<Node>,
    text: String,
}
impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| &*k.local == name)
            .map(|(_, v)| v.as_ref())
    }
    fn class(&self, class: &str) -> bool {
        self.attr("class")
            .is_some_and(|s| s.split_ascii_whitespace().any(|c| c == class))
    }
    fn child(&self, p: impl Fn(&Node) -> bool) -> Option<&Node> {
        let mut i = self.children.iter().filter(|n| p(n));
        let one = i.next()?;
        i.next().is_none().then_some(one)
    }
    fn select<'a>(&'a self, p: &impl Fn(&Node) -> bool, out: &mut Vec<&'a Node>) {
        if p(self) {
            out.push(self);
        }
        for n in &self.children {
            n.select(p, out);
        }
    }
    fn find(&self, p: impl Fn(&Node) -> bool) -> Vec<&Node> {
        let mut out = Vec::new();
        self.select(&p, &mut out);
        out
    }
}

struct Dom {
    stack: Vec<Node>,
    tags: usize,
    over_limit: bool,
    text_bytes: usize,
}
impl Dom {
    fn new() -> Self {
        Self {
            stack: vec![Node::default()],
            tags: 0,
            over_limit: false,
            text_bytes: 0,
        }
    }
    fn end(&mut self, tag: &str) {
        if let Some(pos) = self.stack.iter().rposition(|n| n.name == tag)
            && pos > 0
        {
            self.finish(pos);
        }
    }
    fn finish(&mut self, min: usize) {
        while self.stack.len() > min {
            let item = self.stack.pop().unwrap();
            let top = self.stack.last_mut().unwrap();
            // The text segment of each node already includes its child content.
            // Bound aggregate copies explicitly even for very deep markup.
            self.text_bytes = self.text_bytes.saturating_add(item.text.len());
            if self.text_bytes > MAX_HTML_BYTES * 12 {
                self.over_limit = true;
                return;
            }
            // Only inert locale/timezone assignments from a top-level inline script
            // may be used. Never include a script in post text or follow its URLs.
            if item.name == "script" && item.attr("src").is_none() {
                top.children.push(item);
                continue;
            }
            if matches!(
                item.name.as_str(),
                "script"
                    | "style"
                    | "iframe"
                    | "xmp"
                    | "noembed"
                    | "noframes"
                    | "title"
                    | "textarea"
                    | "template"
            ) {
                continue;
            }
            top.text.push_str(&item.text);
            if matches!(item.name.as_str(), "p" | "div" | "li" | "h1" | "h2" | "h3") {
                top.text.push('\n');
            }
            top.children.push(item);
        }
    }
    fn start(&mut self, tag: Tag) -> TokenSinkResult<()> {
        self.tags += 1;
        if self.tags > MAX_TAGS || self.stack.len() >= MAX_DEPTH || tag.attrs.len() > 128 {
            self.over_limit = true;
            return TokenSinkResult::Continue;
        }
        let name = tag.name.to_string();
        let kind = match name.as_str() {
            "script" => Some(RawKind::ScriptData),
            "style" | "iframe" | "xmp" | "noembed" | "noframes" => Some(RawKind::Rawtext),
            "title" | "textarea" => Some(RawKind::Rcdata),
            _ => None,
        };
        let empty = matches!(
            name.as_str(),
            "area"
                | "base"
                | "br"
                | "col"
                | "embed"
                | "hr"
                | "img"
                | "input"
                | "link"
                | "meta"
                | "param"
                | "source"
                | "track"
                | "wbr"
        );
        let text = if name == "br" {
            String::from("\n")
        } else {
            String::new()
        };
        let attrs = tag.attrs.into_iter().map(|a| (a.name, a.value)).collect();
        let item = Node {
            name,
            attrs,
            children: Vec::new(),
            text,
        };
        if empty {
            if item.name == "br" {
                self.stack.last_mut().unwrap().text.push('\n');
            }
            self.stack.last_mut().unwrap().children.push(item);
        } else {
            // In HTML a self-closing slash on a non-void ordinary element is
            // not an end tag; preserve the normal start-tag scope.
            self.stack.push(item);
        }
        kind.map_or(TokenSinkResult::Continue, TokenSinkResult::RawData)
    }
    fn raw_scope(&self) -> bool {
        self.stack.iter().any(|p| {
            matches!(
                p.name.as_str(),
                "script"
                    | "style"
                    | "iframe"
                    | "xmp"
                    | "noembed"
                    | "noframes"
                    | "title"
                    | "textarea"
                    | "template"
            )
        })
    }
}
struct Sink(RefCell<Dom>);
impl TokenSink for Sink {
    type Handle = ();
    fn process_token(&self, t: Token, _: u64) -> TokenSinkResult<()> {
        let mut d = self.0.borrow_mut();
        if d.over_limit {
            return TokenSinkResult::Continue;
        }
        match t {
            Token::TagToken(tag) if tag.kind == TagKind::StartTag => return d.start(tag),
            Token::TagToken(tag) => d.end(tag.name.as_ref()),
            Token::CharacterTokens(text)
                if !d.raw_scope() || d.stack.last().is_some_and(|n| n.name == "script") =>
            {
                d.stack.last_mut().unwrap().text.push_str(&text)
            }
            Token::NullCharacterToken => d.over_limit = true,
            _ => {}
        }
        TokenSinkResult::Continue
    }
}
fn read_html(bytes: &[u8]) -> Result<Node, Error> {
    if bytes.len() > MAX_HTML_BYTES {
        return Err(Error::TooLarge);
    }
    let html = std::str::from_utf8(bytes).map_err(|_| Error::InvalidHtml)?;
    let tok = Tokenizer::new(Sink(RefCell::new(Dom::new())), TokenizerOpts::default());
    let q = BufferQueue::default();
    q.push_back(StrTendril::from(html));
    let _ = tok.feed(&q);
    tok.end();
    let mut d = tok.sink.0.into_inner();
    if d.over_limit {
        return Err(Error::TooLarge);
    }
    d.finish(1);
    if d.over_limit {
        return Err(Error::TooLarge);
    }
    Ok(d.stack.pop().unwrap())
}
fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn plain(s: &str, max: usize) -> Option<String> {
    if s.len() > max * 8 {
        return None;
    }
    let s = norm(s);
    (!s.is_empty()
        && s.len() <= max
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
    .then_some(s)
}
fn site_path(s: &str) -> Option<&str> {
    let path = s.strip_prefix(ORIGIN).unwrap_or(s);
    if !path.starts_with('/') || path.starts_with("//") || path.contains(['?', '#', '\\', '%']) {
        return None;
    }
    Some(path)
}
fn topic_path(s: &str) -> Option<SourceTopic> {
    let s = site_path(s)?;
    let tail = s.strip_prefix("/forum/view-thread/")?;
    if tail.is_empty() || tail.starts_with('0') || !tail.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    format!("{ORIGIN}{s}").parse().ok()
}
fn page_path(s: &str) -> Option<u16> {
    let tail = site_path(s)?.strip_prefix("/forum/view-forum/2212/page/")?;
    if tail.is_empty() || tail.starts_with('0') || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    tail.parse()
        .ok()
        .filter(|p| *p > 0 && *p <= MAX_PAGE_NUMBER)
}
fn profile(s: &str) -> Option<String> {
    let s = site_path(s)?;
    let tail = s.strip_prefix("/account/view-profile/")?;
    if tail.len() > 96
        || tail.is_empty()
        || !tail
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return None;
    }
    Some(s.to_owned())
}
fn staff(e: &Node) -> Option<(String, String)> {
    let e = e.child(|n| {
        n.name == "span"
            && n.class("profile-link")
            && n.class("staff")
            && n.class("post_by_account")
    })?;
    let a = e.child(|n| n.name == "a")?;
    Some((plain(&a.text, MEDIUM)?, profile(a.attr("href")?)?))
}
pub(crate) fn normalized_utc(s: &str) -> Option<(DateUtc, String)> {
    if !s.is_ascii()
        || s.len() < 20
        || s.as_bytes()[10] != b'T'
        || s.as_bytes()[13] != b':'
        || s.as_bytes()[16] != b':'
    {
        return None;
    }
    let mut day: DateUtc = s[..10].parse().ok()?;
    let num = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<i32>().ok())
            .flatten()
    };
    let h = num(&s[11..13])?;
    let m = num(&s[14..16])?;
    let sec = num(&s[17..19])?;
    if h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let mut tail = &s[19..];
    let mut fraction = 0u32;
    if let Some(f) = tail.strip_prefix('.') {
        let digits = f.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        fraction = f[..digits].parse::<u32>().ok()? * 10u32.pow(9 - digits as u32);
        tail = &f[digits..];
    }
    let offset = if tail == "Z" {
        0
    } else {
        let b = tail.as_bytes();
        if b.len() != 6 || !matches!(b[0], b'+' | b'-') || b[3] != b':' || tail == "-00:00" {
            return None;
        }
        let oh = num(&tail[1..3])?;
        let om = num(&tail[4..6])?;
        if oh > 23 || om > 59 {
            return None;
        }
        let positive = b[0] == b'+';
        (oh * 60 + om) * (if positive { 1 } else { -1 })
    };
    let mins = h * 60 + m - offset;
    if mins < 0 {
        if day.2 > 1 {
            day.2 -= 1;
        } else {
            if day.1 == 1 {
                day.0 = day.0.checked_sub(1)?;
                day.1 = 12;
            } else {
                day.1 -= 1;
            }
            if day.0 == 0 {
                return None;
            }
            day.2 = (28..=31).rev().find(|d| {
                format!("{:04}-{:02}-{d:02}", day.0, day.1)
                    .parse::<DateUtc>()
                    .is_ok()
            })?;
        }
    } else if mins >= 24 * 60 {
        if let Ok(d) = format!("{:04}-{:02}-{:02}", day.0, day.1, day.2 + 1).parse::<DateUtc>() {
            day = d;
        } else {
            if day.1 == 12 {
                day.0 += 1;
                day.1 = 1;
            } else {
                day.1 += 1;
            }
            if day.0 > 9999 {
                return None;
            }
            day.2 = 1;
        }
    }
    let time = mins.rem_euclid(24 * 60);
    Some((
        day,
        format!(
            "{day}T{:02}:{:02}:{sec:02}.{fraction:09}Z",
            time / 60,
            time % 60
        ),
    ))
}
fn iso_utc(s: &str) -> Option<DateUtc> {
    normalized_utc(s).map(|(d, _)| d)
}
fn legacy_zone(root: &Node) -> Option<&str> {
    let scripts = root.find(|n| n.name == "script");
    let values = |prefix| {
        scripts
            .iter()
            .flat_map(|node| node.text.lines())
            .filter_map(move |line| line.trim().strip_prefix(prefix))
            .collect::<BTreeSet<_>>()
    };
    if values("window.momentLocale = ") != BTreeSet::from(["'en_US';"]) {
        return None;
    }
    let zones = values("window.momentTimezone = ");
    if zones.len() != 1 {
        return None;
    }
    match *zones.first()? {
        "'UTC';" | "'Etc/UTC';" => Some("UTC"),
        "'Europe/Berlin';" => Some("Europe/Berlin"),
        _ => None,
    }
}
fn local_to_iso(s: &str, zone: &str) -> Option<String> {
    let (calendar, time) = s.rsplit_once(", ")?;
    let (mmdd, year) = calendar.split_once(", ")?;
    let (month_name, d) = mmdd.split_once(' ')?;
    let year: u16 = year.parse().ok()?;
    // This timezone adapter is confined to the actual PoE2 era and cannot
    // extrapolate changes to regional time laws across arbitrary years.
    if !(2024..=2099).contains(&year) {
        return None;
    }
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|&n| n == month_name)? as u8
        + 1;
    let d: u8 = d.parse().ok()?;
    let (clock, meridiem) = time.split_once(' ')?;
    let mut parts = clock.split(':');
    let hour: u8 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next()?.parse().ok()?;
    let second: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&hour) || minute > 59 || second > 59 {
        return None;
    }
    let hour = hour % 12
        + match meridiem {
            "AM" => 0,
            "PM" => 12,
            _ => return None,
        };
    let parsed = format!("{year:04}-{m:02}-{d:02}").parse::<DateUtc>().ok()?;
    let exact = match zone {
        "UTC" => "+00:00",
        "Europe/Berlin" => {
            // Modern EU transitions happen at 01:00 UTC on the last Sundays
            // of March and October. At local 02:xx the clock is skipped or
            // repeated; the page supplies no offset to resolve that case.
            let y = i32::from(year);
            let jan_less = y - 1;
            let sun = |month: u8| {
                let offsets = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
                let y = if month < 3 { jan_less } else { y };
                31 - ((y + y / 4 - y / 100 + y / 400 + offsets[month as usize - 1] + 31) % 7) as u8
            };
            let march = sun(3);
            let oct = sun(10);
            if hour == 2 && ((m, d) == (3, march) || (m, d) == (10, oct)) {
                return None;
            }
            if ((3, march, 3)..(10, oct, 2)).contains(&(m, d, hour)) {
                "+02:00"
            } else {
                "+01:00"
            }
        }
        _ => return None,
    };
    Some(format!("{parsed}T{hour:02}:{minute:02}:{second:02}{exact}"))
}
fn posted(e: &Node, official_zone: Option<&str>) -> Posted {
    let Some(node) = e.child(|n| n.class("post_date")) else {
        return Posted::default();
    };
    let display = plain(node.text.trim().trim_start_matches(','), MEDIUM);
    let dates = node.find(|n| n.name == "time" && n.attr("datetime").is_some());
    let explicit = if dates.len() == 1 {
        dates[0].attr("datetime").map(str::to_owned)
    } else if dates.is_empty() {
        display
            .as_deref()
            .zip(official_zone)
            .and_then(|(text, zone)| local_to_iso(text, zone))
    } else {
        None
    };
    let date_utc = explicit.as_deref().and_then(iso_utc);
    Posted {
        display,
        date_utc,
        explicit_datetime: explicit.filter(|_| date_utc.is_some()),
    }
}
fn title_version(s: &str) -> Option<Version> {
    s.split_ascii_whitespace().find_map(|token| {
        let version = token.trim_matches(|c: char| matches!(c, '(' | ')' | ':' | ',' | '—'));
        version.parse().ok().or_else(|| {
            // The official 0.3.1.d heading has an extra dot before a
            // letter. Keep its exact title, normalize only this spelling
            // for the structured version, and never permit invented IDs.
            let (base, suffix) = version.rsplit_once('.')?;
            (suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_lowercase())
                .then(|| format!("{base}{suffix}").parse().ok())
                .flatten()
        })
    })
}
fn table_rows(e: &Node) -> Vec<&Node> {
    e.children
        .iter()
        .flat_map(|n| {
            if n.name == "tbody" {
                n.children.iter().filter(|n| n.name == "tr").collect()
            } else if n.name == "tr" {
                vec![n]
            } else {
                vec![]
            }
        })
        .collect()
}
/// Parse one legacy official PoE2 index page. Page number is caller-supplied and
/// compared to the explicit current page control before pagination is trusted.
pub fn parse_index(bytes: &[u8], page: u16) -> Result<IndexPage, Error> {
    if page == 0 || page > MAX_PAGE_NUMBER {
        return Err(Error::InvalidPage);
    }
    let root = read_html(bytes)?;
    let tables = root.find(|n| {
        n.name == "table" && n.attr("id") == Some("view_forum_table") && n.class("viewForumTable")
    });
    let missing =
        root.find(|n| n.name == "h3" && n.class("strip-heading") && norm(&n.text) == "No Threads");
    if !((tables.len() == 1 && missing.is_empty()) || (tables.is_empty() && missing.len() == 1)) {
        return Err(Error::NotOfficialForum);
    }
    // The real index breadcrumb ends in a text node, not a link to itself.
    // Require that label plus an independently identifiable forum control.
    let forum_label = root.find(|n| {
        n.name == "div"
            && n.class("breadcrumb")
            && norm(&n.text).ends_with("Early Access Patch Notes")
    });
    let forum_control = root.find(|n| {
        n.name == "a"
            && n.attr("href").is_some_and(|href| {
                site_path(href) == Some("/forum/new-thread/2212") || page_path(href).is_some()
            })
    });
    if forum_label.len() != 1 || forum_control.is_empty() {
        return Err(Error::NotOfficialForum);
    }
    let zone = legacy_zone(&root);
    let mut topics = Vec::new();
    let mut skipped_non_staff = 0;
    let mut ambiguous_rows = 0;
    for row in tables
        .first()
        .map_or_else(Vec::new, |table| table_rows(table))
    {
        let Some(cell) = row.child(|n| n.name == "td" && n.class("thread")) else {
            continue;
        };
        let Some(by) = cell.child(|n| n.name == "div" && n.class("postBy")) else {
            ambiguous_rows += 1;
            continue;
        };
        let Some((author, profile_path)) = staff(by) else {
            if by.find(|n| n.class("staff")).is_empty() {
                skipped_non_staff += 1;
            } else {
                ambiguous_rows += 1;
            }
            continue;
        };
        let t = cell
            .child(|n| n.name == "div" && n.class("thread_title"))
            .and_then(|n| n.child(|n| n.name == "div" && n.class("title")))
            .and_then(|n| n.child(|n| n.name == "a"))
            .and_then(|n| Some((topic_path(n.attr("href")?)?, plain(&n.text, MEDIUM)?)));
        let Some((topic, title)) = t else {
            ambiguous_rows += 1;
            continue;
        };
        topics.push(DiscoveredTopic {
            topic,
            title_version: title_version(&title),
            title,
            author,
            profile_path,
            posted: posted(by, zone),
        });
    }
    let page_controls = root.find(|n| n.name == "div" && n.class("forumControls"));
    let mut current = BTreeSet::new();
    let mut next = BTreeSet::new();
    let mut invalid = false;
    let mut future_page = false;
    for control in page_controls {
        for p in control.find(|n| n.name == "div" && n.class("pagination")) {
            for a in p.find(|n| n.name == "a") {
                future_page |= a.attr("href").and_then(page_path).is_some_and(|p| p > page);
                if a.class("current") {
                    current.insert(a.attr("href").and_then(page_path));
                } else if norm(&a.text) == "Next" {
                    next.insert(a.attr("href").and_then(page_path));
                }
            }
        }
    }
    for n in &next {
        if *n != page.checked_add(1) {
            invalid = true;
        }
    }
    let pagination_verified =
        current == BTreeSet::from([Some(page)]) && !invalid && (!future_page || !next.is_empty());
    let next_page = if pagination_verified {
        next.iter().next().copied().flatten()
    } else {
        None
    };
    Ok(IndexPage {
        page,
        topics,
        skipped_non_staff,
        ambiguous_rows,
        next_page,
        pagination_verified,
    })
}
fn community_post(s: &str) -> Option<String> {
    let tail = s
        .strip_prefix("https://pathofexile2.com/community/post/")
        .or_else(|| s.strip_prefix("https://pathofexile2.com/en/community/post/"))?;
    if tail.len() > 16
        || tail.is_empty()
        || tail.starts_with('0')
        || !tail.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(format!("https://pathofexile2.com/community/post/{tail}"))
}
/// Extract only the expected initial staff post from a local HTML document.
pub fn parse_topic(bytes: &[u8], expected: &DiscoveredTopic) -> Result<TopicPost, Error> {
    let root = read_html(bytes)?;
    let tables = root.find(|n| n.name == "table" && n.class("forumPostListTable"));
    if tables.len() != 1 {
        return Err(Error::MissingStaffPost);
    }
    let rows = table_rows(tables[0]);
    let row = rows.first().ok_or(Error::MissingStaffPost)?;
    let (by, content) = if row.class("newsPost") && !row.class("newsPostInfo") {
        // Several major official patches use a news layout without the
        // normal topic header/breadcrumb or a staff class on the body row.
        // Verify the exact forum/title and requested thread's page-1
        // navigation, then its immediately following staff attribution.
        let expected_title = format!(
            "Early Access Patch Notes - {} - Forum - Path of Exile",
            expected.title
        );
        let document_title =
            root.find(|n| n.name == "meta" && n.attr("property") == Some("og:title"));
        if document_title.len() != 1
            || document_title[0].attr("content") != Some(expected_title.as_str())
        {
            return Err(Error::NotOfficialForum);
        }
        let first = format!("{}/page/1", expected.topic);
        let first = site_path(&first).ok_or(Error::TopicMismatch)?;
        let controls = root.find(|n| n.name == "div" && n.class("forumControls"));
        let selected = controls
            .iter()
            .flat_map(|n| n.find(|a| a.name == "a" && a.class("current")))
            .map(|a| a.attr("href").and_then(site_path))
            .collect::<BTreeSet<_>>();
        if selected != BTreeSet::from([Some(first)]) {
            return Err(Error::TopicMismatch);
        }
        let info = rows
            .get(1)
            .filter(|r| r.class("newsPost") && r.class("newsPostInfo"))
            .ok_or(Error::MissingStaffPost)?;
        let by = info
            .child(|n| n.name == "td")
            .and_then(|n| n.child(|n| n.name == "div" && n.class("posted-by")))
            .ok_or(Error::MissingStaffPost)?;
        let content = row
            .child(|n| n.name == "td")
            .and_then(|n| n.child(|n| n.name == "div" && n.class("content")))
            .ok_or(Error::InvalidHtml)?;
        (by, content)
    } else {
        let breadcrumb = root.find(|n| n.name == "div" && n.class("breadcrumb"));
        if !breadcrumb.iter().any(|n| {
            !n.find(|a| {
                a.name == "a"
                    && a.attr("href").and_then(site_path) == Some("/forum/view-forum/2212")
            })
            .is_empty()
        }) {
            return Err(Error::NotOfficialForum);
        }
        if !breadcrumb.iter().any(|n| {
            !n.find(|a| {
                a.name == "a" && a.attr("href").and_then(topic_path) == Some(expected.topic)
            })
            .is_empty()
        }) {
            return Err(Error::TopicMismatch);
        }
        let titles = root.find(|n| n.name == "h1" && n.class("layoutBoxTitle"));
        if titles.len() != 1 || plain(&titles[0].text, MEDIUM).as_deref() != Some(&expected.title) {
            return Err(Error::TopicMismatch);
        }
        if !row.class("staff") {
            return Err(Error::MissingStaffPost);
        }
        let by = row
            .child(|n| n.name == "td" && n.class("post_info"))
            .and_then(|n| n.child(|n| n.name == "div" && n.class("post_info_content")))
            .and_then(|n| n.child(|n| n.name == "div" && n.class("posted-by")))
            .ok_or(Error::MissingStaffPost)?;
        let content = row
            .child(|n| n.name == "td" && n.class("content-container"))
            .and_then(|n| n.child(|n| n.name == "div" && n.class("content")))
            .ok_or(Error::InvalidHtml)?;
        (by, content)
    };
    let (author, path) = staff(by).ok_or(Error::MissingStaffPost)?;
    if author != expected.author || path != expected.profile_path {
        return Err(Error::TopicMismatch);
    }
    let text = content
        .text
        .lines()
        .map(norm)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned();
    if text.is_empty() {
        return Err(Error::InvalidHtml);
    }
    let community_links = content
        .find(|n| n.name == "a")
        .into_iter()
        .filter_map(|a| a.attr("href").and_then(community_post))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(TopicPost {
        topic: expected.topic,
        title: expected.title.clone(),
        author,
        posted: posted(by, legacy_zone(&root)),
        text,
        community_links,
    })
}

fn fetch(url: &str) -> Result<Vec<u8>, Error> {
    // Defense in depth: no URL from raw HTML or callers reaches curl. Only
    // canonical typed forum paths; config, redirects, proxy and creds disabled.
    let allowed = url.starts_with(ORIGIN)
        && (url == OFFICIAL_INDEX || page_path(url).is_some() || topic_path(url).is_some());
    if !allowed {
        return Err(Error::Transport);
    }
    fetch_fixed(url, "text/html")
}

/// Request only URLs constructed by a source adapter from verified typed IDs.
pub(crate) fn fetch_fixed(url: &str, content_type: &str) -> Result<Vec<u8>, Error> {
    fetch_fixed_bounded(url, content_type, MAX_HTML_BYTES)
}

pub(crate) fn fetch_fixed_bounded(
    url: &str,
    content_type: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, Error> {
    if max_bytes == 0 || max_bytes > 32 * 1024 * 1024 {
        return Err(Error::TooLarge);
    }
    let mut process = Command::new("/usr/bin/curl")
        .env_clear()
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--noproxy",
            "*",
            "--no-location",
            "--globoff",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "5",
            "--max-time",
            "12",
            "--max-filesize",
            &max_bytes.to_string(),
            "--write-out",
            "\n%{http_code}\t%{content_type}",
            "--url",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| Error::Transport)?;
    let mut out = Vec::new();
    let read = process
        .stdout
        .take()
        .ok_or(Error::Transport)?
        .take((max_bytes + 257) as u64)
        .read_to_end(&mut out);
    if read.is_err() || out.len() > max_bytes + 256 {
        let _ = process.kill();
        let _ = process.wait();
        return Err(Error::TooLarge);
    }
    if !process.wait().map_err(|_| Error::Transport)?.success() {
        return Err(Error::Transport);
    }
    let end = out
        .iter()
        .rposition(|b| *b == b'\n')
        .ok_or(Error::Transport)?;
    let info = std::str::from_utf8(&out[end + 1..]).map_err(|_| Error::Transport)?;
    if !info.strip_prefix("200\t").is_some_and(|s| {
        s.split(';')
            .next()
            .is_some_and(|typ| typ.trim().eq_ignore_ascii_case(content_type))
    }) {
        return Err(Error::Transport);
    }
    out.truncate(end);
    if out.len() > max_bytes {
        return Err(Error::TooLarge);
    }
    Ok(out)
}

fn scan(
    start: u16,
    budget: u16,
    mut page_source: impl FnMut(u16) -> Result<IndexPage, Error>,
) -> Result<Discovery, Error> {
    if start == 0 || start > MAX_PAGE_NUMBER || !(1..=MAX_PAGES_PER_SCAN).contains(&budget) {
        return Err(Error::InvalidPage);
    }
    let mut pages = Vec::new();
    let mut topics = BTreeMap::<SourceTopic, DiscoveredTopic>::new();
    let mut ambiguous = BTreeSet::new();
    let mut next = Some(start);
    let mut reached_index_end = false;
    for _ in 0..budget {
        let Some(n) = next else {
            break;
        };
        let page = page_source(n)?;
        if page.page != n {
            return Err(Error::InvalidPage);
        }
        for topic in &page.topics {
            if ambiguous.contains(&topic.topic) {
                continue;
            }
            if let Some(old) = topics.get(&topic.topic) {
                if old != topic {
                    topics.remove(&topic.topic);
                    ambiguous.insert(topic.topic);
                }
            } else {
                topics.insert(topic.topic, topic.clone());
            }
        }
        next = if page.pagination_verified {
            page.next_page
        } else {
            None
        };
        reached_index_end = page.pagination_verified && next.is_none();
        pages.push(page);
    }
    Ok(Discovery {
        pages,
        topics: topics.into_values().rev().collect(),
        ambiguous_topics: ambiguous.into_iter().collect(),
        resume_page: next,
        reached_index_end,
    })
}

/// Explicitly contact the historical GGG index. No automatic startup work.
/// The bounded scan does not assert complete coverage of published PoE2 patches.
pub fn discover_index(max_pages: u16) -> Result<Discovery, Error> {
    discover_index_from(1, max_pages)
}
pub fn discover_index_from(start: u16, max_pages: u16) -> Result<Discovery, Error> {
    scan(start, max_pages, fetch_index_page)
}
pub(crate) fn fetch_index_page(n: u16) -> Result<IndexPage, Error> {
    let url = if n == 1 {
        OFFICIAL_INDEX.to_owned()
    } else {
        format!("{OFFICIAL_INDEX}/page/{n}")
    };
    parse_index(&fetch(&url)?, n)
}
/// Explicitly fetch a previously discovered historical staff topic for review.
pub fn fetch_topic(expected: &DiscoveredTopic) -> Result<TopicPost, Error> {
    parse_topic(&fetch(&expected.topic.to_string())?, expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    const HTML: &str = r#"
      <script>const text = '<table id="view_forum_table" class="viewForumTable">fake</table>';</script>
      <template><table id="view_forum_table" class="viewForumTable"></table></template>
      <div class="breadcrumb"><a href="/forum/view-forum/2212">Early Access Patch Notes</a></div>
      <table id="view_forum_table" class="forumTable viewForumTable"><tbody>
        <tr><td class="thread"><div class="thread_title"><div class="title">
         <a href="/forum/view-thread/1234">0.6.1b Patch &amp; Notes</a>
        </div></div><div class="postBy">
         <span class="profile-link staff post_by_account"><a href="/account/view-profile/Test_GGG-0000">Test_GGG</a></span>
         <span class="post_date">, Dec 8, 2026, 2:49:05 AM</span>
        </div></td><td class="last_post">
        <span class="post_date"><time datetime="2026-12-10T18:04:00Z">Different date</time></span>
        </td></tr>
        <tr><td class="flags"><div class="flag staff"></div></td><td class="thread"><div class="thread_title"><div class="title">
         <a href="/forum/view-thread/1235">Player note</a>
        </div></div><div class="postBy"><span class="profile-link post_by_account"><a href="/account/view-profile/Imposter_GGG-1234">Imposter_GGG</a></span></div></td></tr>
        <tr><td class="thread"><div class="thread_title"><div class="title">
         <a href="https://www.pathofexile.com.evil.invalid/forum/view-thread/9999">Forged URL</a>
        </div></div><div class="postBy"><span class="profile-link staff post_by_account"><a href="/account/view-profile/Test_GGG-0000">Test_GGG</a></span></div></td></tr>
      </tbody></table>
      <div class="forumControls"><div class="pagination">
       <a class="current" href="/forum/view-forum/2212/page/1">1</a><a href="/forum/view-forum/2212/page/2">Next</a>
      </div></div>"#;
    const TOPIC: &str = r#"
      <div class="breadcrumb"><a href="&#x2F;forum&#x2F;view-forum&#x2F;2212">Forum</a><a href="/forum/view-thread/1234">View Thread</a></div>
      <h1 class="layoutBoxTitle">0.6.1b Patch &amp; Notes</h1>
      <table class="forumTable forumPostListTable">
       <tr class="staff"><td class="content-container">
         <div class="content">First line<br>Second line<a href="https://pathofexile2.com/community/post/777"> official post</a>
           <a href="https://pathofexile2.com.evil.invalid/community/post/555">not official</a>
           <script>never show</script></div><div class="signature">ignore signature</div>
       </td><td class="post_info"><div class="post_info_content"><div class="posted-by">
         <span class="profile-link staff post_by_account"><a href="/account/view-profile/Test_GGG-0000">Test_GGG</a></span>
         <span class="post_date"><time datetime="2026-12-08T00:01:35+02:00">Dec 8 appearance</time></span>
       </div></div></td></tr>
       <tr class="staff"><td class="content-container"><div class="content">ignore later staff post</div></td></tr>
      </table>"#;

    #[test]
    fn exact_staff_and_date_source_confines_metadata() {
        let p = parse_index(HTML.as_bytes(), 1).unwrap();
        assert_eq!(p.topics.len(), 1);
        assert_eq!(p.skipped_non_staff, 1);
        assert_eq!(p.ambiguous_rows, 1);
        assert_eq!(p.next_page, Some(2));
        assert!(p.pagination_verified);
        let t = &p.topics[0];
        assert_eq!(
            t.topic.to_string(),
            "https://www.pathofexile.com/forum/view-thread/1234"
        );
        assert_eq!(t.title, "0.6.1b Patch & Notes");
        assert_eq!(t.author, "Test_GGG");
        assert_eq!(t.title_version.unwrap().to_string(), "0.6.1b");
        assert_eq!(t.posted.display.as_deref(), Some("Dec 8, 2026, 2:49:05 AM"));
        assert!(t.posted.date_utc.is_none());
        let mismatch = parse_index(HTML.as_bytes(), 2).unwrap();
        assert!(!mismatch.pagination_verified && mismatch.next_page.is_none());
    }

    #[test]
    fn original_topic_only_and_explicit_offset_date() {
        let p = parse_index(HTML.as_bytes(), 1).unwrap();
        let a = parse_topic(TOPIC.as_bytes(), &p.topics[0]).unwrap();
        assert!(a.text.contains("First line\nSecond line"));
        assert!(
            !a.text.contains("never show")
                && !a.text.contains("ignore later")
                && !a.text.contains("signature")
        );
        assert_eq!(a.posted.date_utc.unwrap().to_string(), "2026-12-07");
        assert_eq!(
            a.community_links,
            vec!["https://pathofexile2.com/community/post/777"]
        );
        assert!(parse_topic(TOPIC.replace("1234", "1235").as_bytes(), &p.topics[0]).is_err());
        let wrong = TOPIC.replace("Test_GGG-0000", "Other_GGG-0000");
        assert_eq!(
            parse_topic(wrong.as_bytes(), &p.topics[0]),
            Err(Error::TopicMismatch)
        );
    }

    #[test]
    fn utc_only_from_a_valid_explicit_known_offset() {
        for (src, out) in [
            ("2028-03-01T04:59:59+05:00", "2028-02-29"),
            ("2026-12-31T23:59:59-05:00", "2027-01-01"),
            ("2026-12-31T22:59:59.124Z", "2026-12-31"),
        ] {
            assert_eq!(iso_utc(src).unwrap().to_string(), out);
        }
        for src in [
            "2026-12-31T05:30:59",
            "2026-12-31T05:30:59-00:00",
            "2027-02-29T02:23:59Z",
            "2026-12-31T05:30:61Z",
            "2026-12-31T05:30:59+24:00",
            "Dec 8, 2026, 2:49:05 AM",
        ] {
            assert!(iso_utc(src).is_none());
        }
    }

    #[test]
    fn published_timezone_resolves_exact_legacy_dates_but_not_dst_ambiguity() {
        let metadata = "<script>\nwindow.momentTimezone = 'Europe/Berlin';\nwindow.momentLocale = 'en_US';\n</script>";
        let sample = format!("{HTML}{metadata}");
        let verified = parse_index(sample.as_bytes(), 1).unwrap();
        assert_eq!(
            verified.topics[0].posted.explicit_datetime.as_deref(),
            Some("2026-12-08T02:49:05+01:00")
        );
        let instant = normalized_utc(
            verified.topics[0]
                .posted
                .explicit_datetime
                .as_ref()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(instant.1, "2026-12-08T01:49:05.000000000Z");
        let body = format!(
            "{}{metadata}",
            TOPIC.replace(
                r#"<time datetime="2026-12-08T00:01:35+02:00">Dec 8 appearance</time>"#,
                "Oct 25, 2026, 2:30:00 AM"
            )
        );
        let post = parse_topic(body.as_bytes(), &verified.topics[0]).unwrap();
        assert_eq!(post.posted.date_utc, None);
        assert!(local_to_iso("Mar 29, 2026, 2:30:00 AM", "Europe/Berlin").is_none());
        assert_eq!(
            local_to_iso("Apr 1, 2026, 2:30:00 AM", "Europe/Berlin").as_deref(),
            Some("2026-04-01T02:30:00+02:00")
        );
        assert_eq!(
            local_to_iso("Oct 25, 2026, 3:30:00 AM", "Europe/Berlin").as_deref(),
            Some("2026-10-25T03:30:00+01:00")
        );
        let contradictory = sample + "<script>\nwindow.momentTimezone = 'UTC';\n</script>";
        assert!(
            parse_index(contradictory.as_bytes(), 1).unwrap().topics[0]
                .posted
                .date_utc
                .is_none()
        );
    }

    #[test]
    #[ignore = "explicit anonymous request to the historical GGG archive"]
    fn official_legacy_index_and_first_post_live() {
        let page = fetch_index_page(1).unwrap();
        assert!(page.pagination_verified);
        assert_eq!(page.next_page, Some(2));
        let topic = page
            .topics
            .iter()
            .find(|t| t.topic == SourceTopic::LegacyForum(4023015))
            .unwrap();
        let post = fetch_topic(topic).unwrap();
        assert_eq!(
            post.posted.explicit_datetime,
            topic.posted.explicit_datetime
        );
        assert_eq!(post.posted.date_utc.unwrap().to_string(), "2026-12-07");
        assert!(!post.text.is_empty());

        let major = page
            .topics
            .iter()
            .find(|t| t.topic == SourceTopic::LegacyForum(4000864))
            .unwrap();
        let launch = fetch_topic(major).unwrap();
        assert_eq!(
            launch.posted.explicit_datetime,
            major.posted.explicit_datetime
        );
        assert!(launch.text.contains("The Forbidden Rites Event League"));
        // Public site currently renders contradictory pagination beyond the
        // launch-era pages. Whether fixed later or empty, identity must hold.
        let page_eleven = fetch_index_page(11).unwrap();
        assert!(page_eleven.pagination_verified);
    }
    #[test]
    fn news_layout_requires_exact_metadata_thread_and_adjacent_staff_byline() {
        let topic = parse_index(HTML.as_bytes(), 1).unwrap().topics.remove(0);
        let news = r#"<meta property="og:title" content="Early Access Patch Notes - 0.6.1b Patch &amp; Notes - Forum - Path of Exile">
            <table class="forumPostListTable"><tr class="newsPost"><td><div class="content">A major note.</div></td></tr>
            <tr class="newsPost newsPostInfo"><td><div class="posted-by">
           <span class="profile-link staff post_by_account"><a href="/account/view-profile/Test_GGG-0000">Test_GGG</a></span>
           <span class="post_date"><time datetime="2026-12-08T00:01:35+02:00">Dec 8 appearance</time></span>
           </div></td></tr>
           <tr><td>Reply not included</td></tr></table>
           <div class="forumControls"><a class="current" href="/forum/view-thread/1234/page/1">1</a></div>"#;
        let found = parse_topic(news.as_bytes(), &topic).unwrap();
        assert_eq!(found.text, "A major note.");
        assert_eq!(found.posted.date_utc.unwrap().to_string(), "2026-12-07");
        assert!(
            parse_topic(
                news.replace("/1234/page/1", "/1235/page/1").as_bytes(),
                &topic
            )
            .is_err()
        );
        assert!(
            parse_topic(
                news.replace("staff post_by_account", "post_by_account")
                    .as_bytes(),
                &topic
            )
            .is_err()
        );
        assert!(
            parse_topic(
                news.replace("Early Access Patch Notes", "Wrong forum")
                    .as_bytes(),
                &topic
            )
            .is_err()
        );
        assert_eq!(
            title_version("0.3.1.d Patch Notes").unwrap().to_string(),
            "0.3.1d"
        );
    }

    #[test]
    fn declared_no_threads_page_is_identified_without_admitting_bodyless_html() {
        let start = HTML
            .find(r#"<table id="view_forum_table" class="forumTable viewForumTable">"#)
            .unwrap();
        let end = HTML.rfind("</table>").unwrap() + "</table>".len();
        let empty = format!(
            "{}<h3 class='strip-heading centered'>No Threads</h3>{}",
            &HTML[..start],
            &HTML[end..]
        );
        let verified = parse_index(empty.as_bytes(), 1).unwrap();
        assert!(verified.pagination_verified);
        assert!(verified.topics.is_empty());
        assert_eq!(verified.next_page, Some(2));
        assert!(parse_index(empty.replace("No Threads", "Other page").as_bytes(), 1).is_err());
    }
    #[test]
    fn bounds_urls_sampling_and_ambiguity_without_live_io() {
        assert_eq!(
            parse_index(&vec![0; MAX_HTML_BYTES + 1], 1),
            Err(Error::TooLarge)
        );
        assert_eq!(parse_index(b"<html/>", 0), Err(Error::InvalidPage));
        assert_eq!(parse_index(b"<html/>", 1), Err(Error::NotOfficialForum));
        let deep = "<div>".repeat(1000);
        assert_eq!(parse_index(deep.as_bytes(), 1), Err(Error::TooLarge));
        for href in [
            "http://www.pathofexile.com/forum/view-thread/1",
            "https://www.pathofexile.com.evil/forum/view-thread/1",
            "//www.pathofexile.com/forum/view-thread/1",
            "/forum/view-thread/1#q",
            "/forum/view-thread/1/page/2",
            "/forum/view-thread/1?user=abc",
            "https://www.pathofexile.com:443/forum/view-thread/1",
        ] {
            assert!(topic_path(href).is_none(), "admitted {href}");
        }
        let page1 = parse_index(HTML.as_bytes(), 1).unwrap();
        let mut page2 = page1.clone();
        page2.page = 2;
        page2.topics[0].title = "Conflicting revision".into();
        page2.next_page = Some(3);
        let find = |n| Ok(if n == 1 { page1.clone() } else { page2.clone() });
        let limited = scan(1, 1, find).unwrap();
        assert_eq!(limited.resume_page, Some(2));
        assert!(!limited.reached_index_end);
        let history = scan(1, 2, find).unwrap();
        assert!(history.topics.is_empty());
        assert_eq!(history.ambiguous_topics, vec![page1.topics[0].topic]);
        assert_eq!(history.resume_page, Some(3));
        assert_eq!(
            scan(1, MAX_PAGES_PER_SCAN + 1, find),
            Err(Error::InvalidPage)
        );
    }
}

pub mod unique_templates;
