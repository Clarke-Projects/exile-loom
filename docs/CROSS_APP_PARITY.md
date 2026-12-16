# Side-by-side acceptance: native Exile Loom and the offline HTML planner

A surface is not equivalent just because both versions start. Use the same
source, selected weapon set, level, ruleset and conditions; keep observations
separate from modeled outputs. Run both apps with disposable data and leave
owner builds, the HTML reference and the current native release untouched
until the candidate passes.

## Replay

On the project workstation, run the seven checked-in HTML probes (four
Python/Chromium and three Node scripts in `../My build/poe2-data`).
Then use the packaged native release gate:

```sh
EXILE_RUN_HTML_PARITY=1 tools/release_check.sh /tmp/exile-qa-result
```

With the opt-in flag, promotion requires the paired checks against the
candidate package before changing the current launcher. That extra gate
needs Chromium, Python's websocket-client, and the sibling HTML workspace.
It uses offline browser networking and packaged local stdio. To check a
bundle without promoting anything:

```sh
python3 tools/cross_app_parity.py --html-root '../My build' \
  --bundle releases/current --output /tmp/exile-paired
```

## Acceptance matrix

| Comparable task | Browser evidence | Native evidence and scope |
|---|---|---|
| Overview and navigation | Real menu, focus, history, responsive widths and anchors in planner UI replay | GTK adaptive layout and navigation checks, not a pixel match. |
| Build library | CRUD, class filter, copy, backup round-trip, isolated reload | Native lifecycle/draft tests; cross-format imports are separately scoped. |
| Equipment and stats | Planned board; real Woe Bane hover; selected Horror Beads, Bones of Ullr, and unknown ring | Physical pointer and keyboard inspection; cross-app compares all 15 displayed item names, typed rolls in 10 calculated slots, level-90 resources and resistance caps. |
| Sockets and Gear Diff | Scoped edits, stacked effects, invalid import, read-only diff and reload | Reviewed socket projection, exact stat deltas and one-slot diff; unsupported sockets, imperfect historical captures and arbitrary input parity remain open. |
| Skill links and modeled damage | Planned gem links, condition ordering and displayed values | Paired stable IDs/levels for eight shared groups, selected Entangle tooltip and continuous Mana use. Native-only Infernal Hound remains a separately checked addition. |
| Passive planning | Exact allocation, search, refusal, editing, import, rendering, compare and reload | Paired 128 stable allocated IDs, native tree regressions and two perf gates. Marking, candidate route files, markers and alternate ascendancy front ends need their own interaction evidence; see EL-06. |
| Codex | Read actual item facts and the pinned Headhunter Heavy Belt template | Check detail panels, source status, item-type filter, artwork, and exact matching rows. The paired CLI does not substitute for checking native rendering. |
| Minion calculations | Isolated skill/minion/condition tests, distinct Magus socket hits | Native roster and pinned golden behavior, not all actor variants or sustained cadence. |
| Spectre catalog, crafting studio, patch audit, MCP, native integration | No equivalent HTML workflow for this scope | Use native-specific evidence; do not describe them as cross-app matches. |

See [the parity backlog](NATIVE_PARITY_TASKS.md) for missing coverage and
`../coordination` (project sibling) for release captures. App layout and
accessibility differences are actionable even when their data match.
