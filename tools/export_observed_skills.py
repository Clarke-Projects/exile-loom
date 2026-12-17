#!/usr/bin/env python3
"""Stage observed/creator gem layouts from the HTML planner, without inferring rolls."""
import argparse
import hashlib
import json
import sqlite3
from pathlib import Path

root = Path(__file__).resolve().parents[1]
src = root.parent / 'My build' / 'skill-editor'
out = root / 'assets' / 'preview' / 'skills-observed.json'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--check', action='store_true')
args = parser.parse_args()
sources = {}


def read(name):
    data = (src / name).read_bytes()
    sources['skill-editor/' + name] = hashlib.sha256(data).hexdigest()
    return json.loads(data)


observed = read('equipped-skills.json')
archived = read('equipped-skills-0514.archive.json')
refs = read('planned-skills.json')['references']
benchmarks = read('damage-benchmarks.json')
art_sources = read('art_sources.json')
catalog = {}
content = root / 'data' / ('poe2-' + observed['version'] + '-native-seed-v1')
for kind, filename in [('skill', 'skill-gems.sqlite'), ('support', 'support-gems.sqlite')]:
    with sqlite3.connect((content / filename).as_uri() + '?mode=ro&immutable=1', uri=True) as db:
        for id_, name, detail in db.execute('SELECT id,name,detail_json FROM entries'):
            catalog[id_] = (kind, name, json.loads(detail))

asset_root = root / 'assets' / 'catalog-art'


def binding(path, source=None):
    if path is None:
        return {}
    name = Path(path).name
    if not name or Path(path).as_posix() not in {name, 'assets/poe2-gems/' + name}:
        raise ValueError(f'Unexpected gem artwork binding: {path}')
    manifest = art_sources[name]
    if source and manifest['url'] != source:
        raise ValueError(f'Disagreement in pinned artwork URL: {name}')
    art = 'poe2-gems/' + name
    if hashlib.sha256((asset_root / art).read_bytes()).hexdigest() != manifest['sha256']:
        raise ValueError(f'Artwork hash mismatch: {art}')
    return {'art': art, 'artSource': manifest['url']}


def link(row):
    if row is None:
        return None  # explicitly visible empty socket
    if row.get('unknown'):
        return {**row, 'kind': 'unknown', 'name': row.get('label', 'Unidentified socket contents'),
                **binding(row.get('art'))}
    kind, name, details = catalog[row['id']]
    return {**row, 'name': name, 'kind': 'socketed_spell' if kind == 'skill' else kind,
            **binding(details.get('art'), details.get('artSource'))}


def group(row, *, captured=False):
    base = {k: v for k, v in row.items() if k != 'recordedSets'}
    id_ = row['id']
    kind, name, details = catalog[id_]
    short = id_.split('/')[-1]
    if kind != 'skill':
        raise ValueError(f'Group parent is not a skill: {id_}')
    if short in ('SkillGemHeartOfIce', 'SkillGemPowerSiphon', 'SkillGemSkeletalWarriorWeaponSkill'):
        origin = 'item_granted'
    elif short.startswith('SkillGemAscendancy') or short == 'SkillGemDemonMagus':
        origin = 'ascendancy'
    else:
        origin = 'gem'
    if len(row['links']) > row['cap']:
        raise ValueError(f'Overfilled recorded group: {id_}')
    # An unrecorded suffix is not a visible empty socket. A cropped row does
    # not establish capacity even when the legacy JSON uses zero.
    return {**base, 'name': row.get('displayName') or name, 'origin': origin,
            'levelKind': 'displayed_effective' if captured else 'reference',
            'capacityKnown': not row.get('socketsObscured', False),
            'links': [link(l) for l in row['links']],
            **binding(details.get('art'), details.get('artSource'))}


def group_for_set(row, set_):
    original = row.get('badge')
    override = row.get('recordedSets', {}).get(set_)
    if override is not None:
        # Exactly as in the HTML projection: the alternate header does not
        # overwrite socket evidence unless its record supplies links.
        g = group({**row, **override, 'badge': set_}, captured=True)
        g.update(captureSet=set_, socketCaptureSet=set_ if 'links' in override else original,
                 inheritedSockets='links' not in override and original != set_)
        if g['inheritedSockets']:
            g['socketEvidence'] = row.get('evidence')
        return g
    if original != set_ and (row['id'].endswith('/SkillGemSkeletalWarriorWeaponSkill')
                              and set_ == 'II'):
        # The archive has an explicit historical header for this weapon skill;
        # never display the Set I socket row as its historical socket layout.
        earlier = next(g for g in archived['groups'] if g['id'] == row['id'])
        g = group({**earlier, 'evidence': row['evidence']}, captured=True)
        return {**g, 'captureSet': 'II', 'socketCaptureSet': None,
                'captureSource': 'skill-editor/equipped-skills-0514.archive.json'}
    return {**group(row, captured=True), 'captureSet': original,
            'socketCaptureSet': original, 'recordedOutsideSet': bool(original and original != set_)}


screenshot = 'Sentinel_3b3cff92fa8c8191b8f4e31543554aa5'
readings = list(benchmarks['observations'])
for skill, component, level, metric, value in [
    ('Entangle', 'Skill-list badge', 20, 'rounded_tooltip_dps', 1835),
    ('Power Siphon', 'Skill-list badge', 20, 'rounded_tooltip_dps', 1537),
    ('Heart of Ice', 'Skill-list DMG badge', 15, 'damage_badge_not_dps', 9128),
    ('Skeletal Frost Mage', 'Command: Ice Armour row', 16, 'rounded_tooltip_dps', 246),
    ('Essence Drain', 'Skill-list badge', 16, 'rounded_tooltip_dps', 889),
]:
    readings.append({'skill': skill, 'component': component, 'level': level, 'weaponSet': 'I',
                         'metric': metric, 'value': value, 'source': {'messageId': screenshot}})
readings.append({'skill': 'Entangle', 'component': 'Owner-reported damage (tooltip field not confirmed)',
                     'weaponSet': 'I', 'metric': 'unspecified_damage', 'value': 2879,
                     'source': {'messageId': 'Sentinel_5a7b753edd0c8191aa17f64a5ccce830'}})
result = {**observed, 'sources': sources,
          'views': {s: {'groups': [group_for_set(g, s) for g in observed['groups']]}
                    for s in ('I', 'II')},
          'references': [{**ref, 'groups': [group(g) for g in ref['groups']]} for ref in refs],
          'readings': readings}
encoded = json.dumps(result, indent=2, ensure_ascii=False) + '\n'
if args.check:
    if out.read_text() != encoded:
        raise SystemExit('Observed gem fixture drifted; regenerate after reviewing source changes.')
else:
    out.write_text(encoded)
print(f"Verified {len(observed['groups'])} rows per weapon set, "
      f"{sum(len(x['groups']) for x in refs)} creator rows and {len(readings)} historical readings.")
