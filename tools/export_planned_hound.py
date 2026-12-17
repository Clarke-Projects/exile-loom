"""Export the reviewed native-only Hound setup from the pinned planner catalog."""
import base64
import gzip
import hashlib
import json
import pathlib
import sys

root = pathlib.Path(__file__).resolve().parents[1]
html = root.parent / 'My build'
sources = {}
def load(path, packed=False):
    data = (html / path).read_bytes()
    sources[path] = hashlib.sha256(data).hexdigest()
    return json.loads(gzip.decompress(base64.b64decode(data)) if packed else data)
gems = load('skill-editor/skills.base64', True)
tree = load('passive-tree/Demon-Magus-Endgame-Plant-Magus.json')
all_nodes = load('passive-tree/tree.base64', True)['nodes']
base = json.loads((root / 'assets/preview/planned-input.json').read_text())
assert gems['version'] == base['catalog'] == '1.0.0.4'
assert tree['revision'] == base['tree_revision']
assert any(str(n['id']) == '17754' and 'Grants Skill: Summon Infernal Hound' in n['stats']
           for n in all_nodes)
assert '17754' in {str(n) for n in tree['state']['asc']}
hound_id = 'Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound'
support_ids = [
    'Metadata/Items/Gems/SupportGemMeatShieldTwo',
    'Metadata/Items/Gem/SupportGemLastGasp',
    'Metadata/Items/Gems/SupportGemElementalArmy',
]
def record(i):
    return gems['rows'][gems['aliases'].get(i, i)]
def gem(i):
    r = record(i)
    art = r.get('a')
    assert art and (root / 'assets/catalog-art/poe2-gems' / art).is_file()
    return {'id': i, 'name': r['n'], 'lv': None, 'art': 'poe2-gems/' + art,
                'mult': r.get('mult'), 'stat': r.get('static', []), 'links': [], 'tags': r.get('tags', [])}
hound = record(hound_id)
valid_levels = [int(lv) for lv, row in hound['levels'].items() if row[3] <= base['level']]
level = max(valid_levels)
assert level == 20
assert base['level'] == hound['levels'][str(level)][3] == 90
families = set()
types = set(hound['tags'])
for i in support_ids:
    r = record(i)
    rule = r['rule']
    allowed = set(rule['allowed_types'])
    if 'AND' in allowed:
        assert (allowed - {'AND'}) <= types, i
    else:
        assert allowed & types, i
    assert not set(rule['excluded_types']) & types, i
    assert not families.intersection(r['f']), i
    families.update(r['f'])
    assert r['role'] == 'support' and r['mult'] == 100
    types.update(rule['added_types'])
g = gem(hound_id)
g.update(lv=level, cap=3, count=1, origin='ascendancy', links=[gem(i) for i in support_ids])
data = {'schema': 1, 'catalog': gems['version'], 'character_level': base['level'],
            'tree_revision': tree['revision'], 'grant_node': '17754', 'skill': g, 'source_sha256': sources}
p = root / 'assets/preview/planned-hound.json'
text = json.dumps(data,ensure_ascii=False,indent=2)+'\n'
if '--check' in sys.argv:
    assert text==p.read_text(), 'Planned Hound selection changed'
else:
    p.write_text(text)
print('Loyal Hellhound 17754: level 20 allowed; Meat Shield II, Last Gasp and Elemental Army pass pinned type, exclusion and family checks.')
