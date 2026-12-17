# PoE2 official patch-note archive

Source index: [Grinding Gear Games’ PoE2 Early Access Patch Notes](https://www.pathofexile.com/forum/view-forum/2212). This forum contains multiple official posts per release version (including separate hotfixes) and can contain user posts. An allowed forum URL establishes a reasonable source address, **not** GGG authorship, exact UTC publication date, completeness, or body authenticity. A human checks those facts on the official index/topic before accepting a note. Network pulls are explicit. The archive is local; no prose directly becomes a catalog value or changes the active build.

## Local text import

Use UTF-8. Example with synthetic address and body (not a real official note):

```text
poe2-patch-note-v1
Version: 1.0.0.4
Date-UTC: 2026-12-16
Source: https://www.pathofexile.com/forum/view-thread/1234

Local transcript of the note body.
```

Versions have three or four numeric 16-bit components with no leading zeroes, optionally ending in one lowercase letter, e.g. `0.5.5e`. A separately posted numbered hotfix has the same patch version but its own topic to disambiguate. There is no implicit semantic mapping of hotfix order. Source accepts strict HTTPS first-page topic URLs on `www.pathofexile.com` or `pathofexile.com`; the latter and a terminal slash normalize to the former. It deliberately refuses query strings, anchors, pagination, percent escapes, other hosts, ports and credentials. If the UTC calendar date cannot be established, leave the entry out of the verified coverage plan or hold its review.

`Note::parse_local(&str)` parses fixed headers and retains exact body bytes. `Note::new(version,date,topic,body)` accepts equivalent typed metadata. `Note::to_local_text()` emits canonical headers and exact body. `canonical_hash()` is SHA-256 over domain tag, version, date, canonical topic URL and normalized body, each prefixed by its 8-byte big-endian byte length. Body canonicalization converts line endings to LF, strips only trailing ASCII spaces/tabs on each line and removes trailing empty lines. It does not fold internal whitespace, punctuation, Unicode or paragraph order. A genuine text or provenance edit changes the digest. The limits are 2 MiB per import and at most 2,048 entries or 64 MiB retained bodies per in-memory archive.

## Staging and coverage

- `Archive::stage(note)` returns `Stage::{Staged,Duplicate,Conflict}`. Duplicate normalized content is idempotent. Nonidentical submissions claiming the same topic are retained as conflicting evidence; they never overwrite stored data. Distinct topics may legitimately share a version.
- `Archive::review(&hash, Review { decision, reviewer, rationale, reviewed_on })` explicitly accepts or rejects a candidate. Reviews are final within this ledger. A second accepted submission cannot claim the same topic. Conflicting candidates need a rejection before the accepted candidate counts.
- `CoveragePlan::new(Vec<Expected { version, source }>, Option<(DateUtc,DateUtc)>)` supplies explicit, authoritative replay order and an optional inclusive UTC window. If several topics of one version are expected, specify the exact topics; a version-only row with multiple unresolved alternatives is a conflict. The planner **does not guess** patches from numerical jumps or infer a complete history from a date range.
- `Archive::coverage(&plan)` returns `rows()`, `extras()` and `window()`. Rows distinguish missing notes, unreviewed notes, rejection, conflict, wrong version, date outside window and out-of-order date. `Coverage::manifest()` yields a domain-separated digest and ordered note hashes only if every expected row is covered. This is coverage *of the supplied explicit plan*, not proof that all GGG announcements are archived or that a stat dataset should change.

Persistence belongs to the caller; rebuild in-memory state by storing immutable archived note text and review evidence keyed by canonical hash. This crate ships no copyrighted official note bodies. Tests use synthetic notes, unrelated to official balance changes.

## Optional official historical discovery

`patches::discovery::parse_index(html, page)` is an offline parser for the
[official GGG Early Access index](https://www.pathofexile.com/forum/view-forum/2212).
It requires the recognized forum breadcrumb, controls and table. It extracts
the unpaginated topic ID, visible title, profile and staff marker from the
original author cell, never the latest reply or a generic “has staff replies”
flag. Invalid staff-row evidence is counted; a localized posted date is kept
verbatim and stays **UTC unknown** unless a machine-readable datetime has an
explicit valid offset. Two local renderers showed different times for the
same post, so no renderer/proxy clock is used for conversion.

`discover_index(max_pages)`, `discover_index_from(start, max_pages)` and
`fetch_topic(&discovered_topic)` are explicit, read-only network actions
using the system `/usr/bin/curl` on Linux. They never run automatically.
Only the fixed GGG legacy HTTPS origin and constructed index/topic paths
are fetched, with no redirects, cookies, proxies, caller URL or startup
configuration. Response bytes, connect/read duration, topic IDs and the
per-scan page budget (eight maximum) are bounded. The topic parser validates
forum, topic, title and original-author profile before returning the first
staff post's inert text; replies and scripts are not returned. HTML found
offline is structural evidence, not proof of network origin.

Pagination advances only from matching current/next controls; conflicting
cross-page topic records are excluded and reported. The report's end flag
means **end of the sampled historical source’s index pagination**, not full
published coverage. The legacy
[1.0.0 staff topic](https://www.pathofexile.com/forum/view-thread/4023062)
points readers to the
[new official PoE2 community post](https://pathofexile2.com/community/post/683).
Those exact official modern-post links are returned as inert metadata only.
No modern-source completeness, publication dates, edits or hotfix sequence
are inferred. This feature stages nothing and cannot apply patch prose to a
dataset. Review and pinned-data validation above still apply.

Tests use synthetic markup for staff/reply separation, syntax and URL bounds,
pagination conflicts and explicit UTC offsets. A separate live smoke used
two legacy pages and fetched the original migration post; no note text was
saved to the project.

## Bulk official history and verified record replay

**Codex → Patch archive → Pull official patch history** offers the current
English GGG patch feed or both the current feed and the Early Access forum.
It reads the official indexes oldest-to-newest for presentation after fetching
their pages and matches original staff-authored notes, not the last reply.
Publication time and full hotfix title persist separately from the evidence
digest. This is publication, not a deployment-order guess. Staging is atomic;
duplicates do not overwrite existing text or reviews. Missing, inconsistent,
or ambiguous pages/notes are reported instead of declaring the archive complete.
Full history does not promise that GGG published a separate note for every
deployed hotfix. The archive supports up to 2,048 notes and 64 MiB retained bodies.

An explicitly reviewed recipe can apply typed before/after changes to a
separate candidate, not the active catalog. A removal records its exact
source patch as a tombstone; only an explicit, reviewed restoration may
bring back the same stable ID. The initial candidate scope and real examples
are documented in [Integrations](../../docs/INTEGRATIONS.md).
