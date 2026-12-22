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

**Copy loadout search** in Equipment and Overview copies one single-line
query, including its quotation marks. In the compact search, each occupied
slot contributes at least one wanted modifier, exact unique, or base-only
target, and every slot is then deepened with its remaining modifiers
round-robin while the box allows. Alternative stats are ORed, so it is a broad shortlisting search,
not one exact item query per slot. Ordinary stat-only loadouts also constrain
item class and rarity; a mixed loadout cannot use a global magic/rare filter
without masking its named uniques. Extra modifiers are omitted only to fit
the 250-character game limit, and omissions are reported. If even one
criterion per slot does not fit, the app leaves the clipboard unchanged.
The per-slot buttons and separate detailed stat scan retain stricter searches.
