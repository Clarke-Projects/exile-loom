# Loot Filter file-portal round-trip

Run `tools/filter_portal_qa.sh OUTPUT_DIRECTORY`, or enable
`EXILE_RUN_PORTAL_QA=1` for `tools/native_qa.sh`. This gate requires Xvfb
(`XVFB` may select another executable), xdotool, D-Bus tools,
`xdg-desktop-portal` with its GTK file-chooser backend, GTK4 with portal
support, the project’s pinned catalog and its offline Cargo inputs.

The test drives the actual Loot Filters page and selects an input file
under a disposable Steam/Proton-shaped documents directory. It exports
a separate file, reopens it, checks the editor’s status and lint, and
compares exact BOM/CRLF bytes while asserting the input was unchanged.
A private bus trace must contain two successful public `OpenFile`
requests and one successful `SaveFile` request, so direct file-dialog
fallback cannot silently pass. Home, XDG profile, bus, display, and
chooser paths are disposable. No installed filter or game files are
opened.

Set `EXILE_FILTER_LARGE_FIXTURE=1` for the large case (also run by the
opt-in native QA gate). Its 5,700 lines exercise the visible spinner and
loading message, disabled export while loading, 475 missing-catalog
warnings, restored controls after completion, and the same exact export
round-trip.

This is a desktop portal functional fixture, not a Flatpak permission
acceptance, in-game parser verification, or a Steam Deck/controller
performance claim. Those require the corresponding packaging and Deck
acceptance runs defined in the project plan.

## Reviewable build overlay

In **Loot Filters**, choose **Review build bases**. The **Build overlay** tab
shows the exact current managed rule block and the proposed one without
changing the editor. The generated Show rules apply to exact eligible
equipment base names from the active build. They do not predict affixes,
item level, or unique drops. Applying is a separate draft edit, and if the
text or target bases change after preview, the app requires a fresh review.

**Preview removal** shows what will be removed. Applying that review
removes only the managed block, leaving unrelated rules and their original
line endings intact. Ambiguous marker pairs are refused. Export remains
explicit and writes a new copy, never the installed filter.
