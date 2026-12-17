# Passive tree centre artwork

Grinding Gear Games’ Path of Exile 2 artwork, used for the offline fan planner; Exile Loom is not affiliated with GGG. The pinned passive graph and ordinary node atlas remain unchanged.

These byte-for-byte copies are from the game's published, extracted WebP centre sprites (the mirror's [attribution](https://github.com/rajtik76/exile2exile/blob/main/resources/poe2/ATTRIBUTION.md) and [extractor](https://github.com/rajtik76/poe2-toolkit/blob/main/packages/poe2-tree-extractor/src/buildCentre.ts) identify the original GGG asset names). No external requests occur at app runtime.

| Vendored name | Source under `https://poe2.rajtik.com/tree/current/assets/centre/` | SHA-256 |
| --- | --- | --- |
| hub-frame.webp | ring-static.webp · `PassiveTreeMainCircle` | `9402abfe7d6b614560130d94dd3a3bcd7b889b84fa1b1a2c4c1259a183972467` |
| hub-active.webp | ring-active.webp · `PassiveTreeMainCircleActive2` | `31f53dd01a6af60a21aa359f6e7fa4b1ca99abe70ca73e33f295408450cc6b8e` |
| hub-infernalist.webp | ascendancy-infernalist.webp | `2339e905f908e21a8923f2f3e923b1953cece8ea83f3c14250738efa32a1287f` |

Both 4008px rim sheets keep their native size ratio to the 3000-world-unit portrait. Runtime decoding is capped at 2200px per rim for bounded memory. The 1500px portraits retain their original resolution. The 10 class portraits and 27 ascendancy portraits match the pinned build choices by their stable IDs, with per-file attribution and hashes in [hub-portraits.json](hub-portraits.json). Classes without a selected ascendancy use their own verified class portrait; an unknown/excluded class is not assigned substitute art. Reward positions follow the supplied 1.0 game screenshot, but unmapped rewards remain neutral rather than guessing which rewards the screenshot shows.

The reward ring resolves matching quest items from the packaged Codex by game ID (no new image files or network fetches). A recorded choice adds a number in the corner without replacing the socket’s artwork. The supplied Gemcrust Skull screenshot identifies the upper west socket (+40 Spirit); making that identity visible does not record a claim. Non-item emblems and uncertain positions retain a neutral marker rather than borrowing a quest item.

### Original quest reward sprites

The ring uses original 168px transparent GGG bonus sprites extracted read-only
from the current Steam client (build 27464856). They were decoded losslessly
from the client DDS textures to WebP. The [manifest](bonus/manifest.json) records
the client namespace and per-file hashes. No network request or game files
are needed at runtime. The native grey, claimed and mutually exclusive
left/right or colour variants reflect only explicitly recorded claims.
Eye of Hinekora uses the actual eye texture, never the Tattoo icon.
