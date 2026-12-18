# PoB 2 v0.26.0 default weapon replay inputs

`pob-v0.26.0-default-weapon.tar.gz` is a deterministic archive of unmodified
files from the [upstream v0.26.0 tag](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/tree/v0.26.0).
Only the audit uses it; it is not included in the running application's
asset bundle or loaded by an end user. It permits offline verification
without trusting a fetched or patched Lua installation.

Original paths: `src/Data/{Gems,CharacterMeleeSkills}.lua`,
`src/Data/Bases/{bow,mace,staff}.lua`, `src/Modules/{CalcSetup,ItemTools}.lua`,
and `LICENSE.md`. The archive contains only these eight named regular files.
Build with USTAR, normalized uid/gid/mode and timestamp zero, and `gzip -n`;
see `tools/export_default_weapon.py` for the whole archive and each source
file's SHA-256. The seven source files are parsed as data, never executed.

Upstream license notices and third-party acknowledgments are included
unmodified. Generated tables retain the Grinding Gear Games attribution;
the archive is dependency evidence, not a transfer of upstream game-data
copyright to this project.
