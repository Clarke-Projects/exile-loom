"""Extract raw minion basic actions and socketed spell curves, never DPS figures."""
import base64
import gzip
import hashlib
import json
import pathlib
import sys

root=pathlib.Path(__file__).resolve().parents[1]
src=root.parent/'My build'
sources={}
def read(path, compact=False):
    data=(src/path).read_bytes()
    sources[path]=hashlib.sha256(data).hexdigest()
    return json.loads(gzip.decompress(base64.b64decode(data)) if compact else data)
m=read('skill-editor/minion-data.json')
damage=read('skill-editor/skill-damage.json')
gems=read('skill-editor/skills.base64',True)
tree=read('passive-tree/Demon-Magus-Endgame-Plant-Magus.json')
plan=next(x for x in read('skill-editor/planned-skills.json')['variants'] if x['id']=='plant-crit-hybrid')
assert gems['version']==damage['version']=='1.0.0.4'
def canonical(i):return gems['aliases'].get(i,i)
def model(i):return gems['rows'][canonical(i)]
ids={model(g['id'])['n']: g['id'] for g in plan['groups']}
parent=next(g for g in plan['groups'] if model(g['id'])['n']=='Demon Magus')
meta=model(parent['id'])
assert all(s in meta['static'] for s in [
    "Spells cast by Minion cost 50% less",
    "Minion deals 15% more Damage per different socketed Skill"])
hound='Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound'
hound_row=model(hound)
hellhound_node='17754'
assert hellhound_node in tree['state']['asc']
hound_supports=[
    'Metadata/Items/Gem/SupportGemLastGasp',
    'Metadata/Items/Gems/SupportGemMeatShieldTwo',
    'Metadata/Items/Gems/SupportGemElementalArmy',
]
# The pinned browser model explicitly treats this free tree grant as zero base
# reservation, not as an ordinary spirit-reserving minion gem.
editor=(src/'skill-editor/editor.js').read_bytes()
assert b"const freeBase=['Heart of Ice','Summon Infernal Hound'].includes(gem?.n);" in editor
sources['skill-editor/editor.js (hound free-base rule)']=hashlib.sha256(next(l for l in editor.splitlines() if b'const freeBase=' in l)).hexdigest()
for s in hound_supports:
    support=model(s)
    assert support['role']=='support' and support['mult']==100
    assert all(v[1] is None or v[1]==0 for v in support['levels'].values())
    rule=support['rule']; types=set(hound_row['tags'])
    allowed=set(rule['allowed_types'])
    compatible = (allowed - {"AND"} <= types if "AND" in allowed else bool(types & allowed))
    assert compatible, (s, rule, types)
    assert not types.intersection(rule['excluded_types'])
basic={canonical(ids[n]):{'name':n,'row':m['rows'][n]} for n in ('Skeletal Frost Mage','Skeletal Brute')}
basic[hound]={'name':hound_row['n'],'row':m['rows'][hound_row['n']]}
spells={}
for g in parent['links']:
    if not g or model(g['id'])['role']!='skill':continue
    i=canonical(g['id']); d=damage['rows'].get(i) or damage['rows'][g['id']]
    spells[i]={'name': d['name'],'parts': [{'label': p['label'],'type': p['type'],'area': p.get('area',False),'crit': p.get('hitCritChance',(p.get('tooltip') or {}).get('critChance')),'levels': p['levels']} for p in d['parts']],'mana': m['mana'].get(d['skill'])}
out={'schema':1,'catalog':gems['version'],'tree_revision':tree['revision'],'source_sha256':sources,
     'basic':basic,'spells':spells,
     'hound':{'id': hound,'grant_node': hellhound_node,'base_reservation': 0,'count': 1,
                  'required_levels': {lv: fields[3] for lv,fields in hound_row['levels'].items()},
                  'approved_support_reservations': {i:0 for i in hound_supports}},
     'magus':{'id': canonical(parent['id']),'less_mana': 50,'more_per_spell': 15}}
dest=root/'assets/preview/minion-inputs.json'; text=json.dumps(out,ensure_ascii=False,separators=(',',':'))+'\n'
if '--check' in sys.argv:assert dest.read_text()==text,'Pinned native minion inputs have drifted'
else:dest.write_text(text)
