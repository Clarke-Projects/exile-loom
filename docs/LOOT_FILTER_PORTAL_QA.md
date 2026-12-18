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

This is a desktop portal functional fixture, not a Flatpak permission
acceptance, in-game parser verification, or a Steam Deck/controller
performance claim. Those require the corresponding packaging and Deck
acceptance runs defined in the project plan.
