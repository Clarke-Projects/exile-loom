# Linked active skills in the skill editor

A released Meta host is eligible only when its exact native linking effect
supplies a checked trigger or proxy rule. Linked active skills occupy the
same five planned sockets as supports, but do not consume a top-level skill
slot. The picker verifies child type and natural base level with the shared
resolver. It cannot create nested Meta hosts, duplicate children, or treat a
linked child as a self-cast skill. Replacing the host clears its old links.

Only a draft containing a linked active skill uses loadout schema 2; empty and
ordinary draft layouts still use schema 1. Old release binaries do not read
schema 2. Schema 2 retains each exact child ID, order and recorded base level.

The displayed base Energy reference is the linked spells' verified listed
cast times divided by the exact host link's milliseconds-per-Energy stat.
It is not the final Energy requirement if TotalCastTime modifiers apply.
Trigger or proxy frequency, minion summoning behaviour, actual hit overlap and
DPS are not inferred. Unsupported or incomplete children have no aggregate.
[PoB2 v0.26.0 calculation](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcTriggers.lua#L43-L92)

For automatic threshold links, an optional scenario counts qualifying events
until the first trigger using the actual maximum, current Energy and gain
per event supplied by the user. It stores no scenario in the build. Values
are kept in exact hundredths; no default event success, per-second rate,
or subsequent trigger scheduling is assumed.
