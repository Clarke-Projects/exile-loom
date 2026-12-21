# Equipment loadouts

The Equipment page has two editable sources: **Planned gear** and **In-game gear**.
Both use the same item picker, socket controls, crafting validation, and search
builder. Main-hand and off-hand are independent for Set I and Set II; all other
slots are shared across the two sets of the same source. An Overview slot opens
the matching source, set, and slot, not a third loadout.

The bundled build and game capture remain original evidence. Local edits to
these inventories are saved in the normal revision-checked workspace, in one
record per source. A socket-only edit keeps the original tooltip and affixes.
A replacement uses its own verified catalog or workbench record. A game capture
does not become a live character-sheet measurement after a manual edit.

Older separately entered loadouts are retained in build backups and not
silently merged over the planned or captured items. Historical imported builds
remain read-only. Manually entered gear is not sent to the game.

Copy actions use the displayed source and weapon set. When a presentation row
omits a searchable base name, the search builder can use its exact pinned
catalog ID and only if the resulting item class fits that slot. It does not
guess a base from a rare item's generated name or change the item. These
searches are for English vendor and stash search boxes, not the trade website.
