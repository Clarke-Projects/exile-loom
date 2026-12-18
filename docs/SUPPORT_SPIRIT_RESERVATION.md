# Spirit reservation multipliers on support gems

The pinned RePoE 1.0.0.4 support rows have separate spell costs but do not
carry all of the Spirit percentages. For example, Essence Harvest and
Hulking Minions show a neutral Mana cost multiplier; that does not make
their reservation effects neutral.

`export_support_reservation.py` joins every non-neutral
`reservationMultiplier` in the pinned PoB2 v0.26.0 int/dex/str support
tables to the exact released native gem ID and its only linking action.
It checks three source file hashes, the native database checksum, the
level-invariant support row, and all eight one-to-one action identities.
The checked overlay is shared by the standalone resource projection,
the saved Character Stats Spirit plan, and its native skill inspector.
The audit gate regenerates it exactly, rather than parsing display text.

[PoB2 CalcActiveSkill](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcActiveSkill.lua#L731-L752)
treats Mana cost, the Spirit multiplier, and added flat Spirit separately.
[PoB2 CalcDefence](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcDefence.lua#L185-L278)
floors the product to four decimals and applies it to base plus flat
linked Spirit, then applies the relevant reservation efficiency. It
rounds each entity before multiplying by the explicitly recorded count.
This slice leaves existing character efficiency and saved scopes intact.

For two rank-20 Brutes at no reservation efficiency: 48 base each is 96
total; Essence Harvest ×1.10 costs 53 each (106 total); adding Hulking
Minions ×1.30 costs 69 each (138 total). The combined linked value is
68.6400 before efficiency and rounding, not the amount of Spirit spent
per entity. On a separate rank-30 example with verified +30% efficiency,
Essence Harvest is 45×1.10÷1.30 → 38 each; it would cost 456 for 12, rather
than 420 without that support. This does not verify a specific unique roll.

An ambiguous reservation action, mismatched source identity, or
unsupported linked reservation stays unavailable. Percent reservation,
unverified efficiency from gear/passives, conditional effects, proxy
activation, minion death frequency, and unrelated action costs are not
changed by this rule.
