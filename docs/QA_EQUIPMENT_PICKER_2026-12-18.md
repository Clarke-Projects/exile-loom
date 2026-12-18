# Equipment picker and scratch feedback QA

Addresses Hermes usability findings F1 and F3. Internal `[DNT]` and
`[DNT-UNUSED]` item names are absent from new Equipment/Crafting choices, but
raw catalog lookups and old saved gear remain readable. Previously recorded
internal items receive an explicit notice in the selected-slot editor.

Run on the pinned catalog with a disposable XDG profile, Xvfb, GTK Cairo,
Breeze-Dark, `G_DEBUG=fatal-warnings`, and isolated stores:

- `player_picker_excludes_internal_names_but_raw_catalog_retains_them`:
  raw search retains an internal record; the player picker does not offer it.
- `native_use_item_reports_saved_selection_after_redraw` (ignored GTK test):
  internal query shows 0 eligible; Use item saves exact Bone Wand ID, keeps
  the success notice after redraw, and disables the redundant action.
- `native_open_base_reports_scratch_item_without_equipping` (ignored GTK test):
  rejects an internal search, shows progress, opens Bone Wand scratch state,
  and distinguishes that state from build equipment.

These are real GTK widget actions, not a packaged release or a live-profile
test. No installed preview or saved build was changed.
