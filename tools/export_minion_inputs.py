"""Extract raw minion basic actions and socketed spell curves, never DPS figures."""
import base64, gzip, hashlib, json, pathlib, sys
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
ids=dict((model(g['id'])['n'],g['id']) for g in plan['groups'])
parent=next(g for g in plan['groups'] if model(g['id'])['n']=='Demon Magus')
meta=model(parent['id'])
assert all(s in meta['static'] for s in [
    "Spells cast by Minion cost 50% less",
    "Minion deals 15% more Damage per different socketed Skill"])
basic={canonical(ids[n]):{'name':n,'row':m['rows'][n]} for n in ('Skeletal Frost Mage','Skeletal Brute')}
spells={}
for g in parent['links']:
    if not g or model(g['id'])['role']!='skill':continue
    i=canonical(g['id']); d=damage['rows'].get(i) or damage['rows'][g['id']]
    spells[i]=dict(name=d['name'],parts=[dict(label=p['label'],type=p['type'],area=p.get('area',False),crit=p.get('hitCritChance',(p.get('tooltip') or {}).get('critChance')),levels=p['levels']) for p in d['parts']],mana=m['mana'].get(d['skill']))
out={'schema':1,'catalog':gems['version'],'tree_revision':tree['revision'],'source_sha256':sources,
     'basic':basic,'spells':spells,'magus':dict(id=canonical(parent['id']),less_mana=50,more_per_spell=15)}
dest=root/'assets/preview/minion-inputs.json'; text=json.dumps(out,ensure_ascii=False,separators=(',',':'))+'\n'
if '--check' in sys.argv:assert dest.read_text()==text,'Pinned native minion inputs have drifted'
else:dest.write_text(text)
