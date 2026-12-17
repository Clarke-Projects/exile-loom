"""Generate supplemental native resource inputs; never import calculated totals."""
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
gear=read('gear-editor/hybrid-rings.json')
gear_db=read('gear-editor/gear_catalog.base64',True)
tree=read('passive-tree/Demon-Magus-Endgame-Plant-Magus.json')
gem_db=read('skill-editor/skills.base64',True)
plan=next(x for x in read('skill-editor/planned-skills.json')['variants'] if x['id']=='plant-crit-hybrid')
curves=read('skill-editor/minion-data.json')
assert gear['version']==gem_db['version']=='1.0.0.4'
assert tree['revision']=='73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18'
def key(s):return s.replace('/Items/Gem/','/Items/Gems/')
def lookup(s):return gem_db['rows'].get(s) or gem_db['rows'][gem_db['aliases'][s]]
skills={}
for g in plan['groups']:
    s=g['id']; r=lookup(s)
    if 'HasReservation' not in r.get('tags',[]):continue
    tbl=curves['reservation'].get(key(s))
    if tbl:model='effective'
    elif r['n']=='Heart of Ice':model='item_granted'
    else:
        model='base'
        tbl={lv:v[1] for lv,v in r['levels'].items() if v[1] is not None}
    skills[key(s)]={'model':model,'by_level':tbl or {},'count':g.get('count',1)}
supports={}
for g in plan['groups']:
    for l in filter(None,g.get('links',[])):
        r=lookup(l['id'])
        if r['role']=='support':supports[key(l['id'])]=0
for s,pct in [('Metadata/Items/Gems/SupportGemClarity',30),('Metadata/Items/Gems/SupportGemClarityTwo',50)]:
    r=lookup(s); vals={v[1] for v in r['levels'].values()}
    assert len(vals)==1 and None not in vals
    supports[key(s)]={'spirit':vals.pop(),'mana_regen_increased':pct}
out={'schema':1,'catalog':gear['version'],'tree_revision':tree['revision'],'source_sha256':sources,
     'attributes':tree['state']['attributes'],'skills':skills,'supports':supports,
     'base_implicit_stats':{x['id']:gear_db['rows'][x['id']]['imStats'] for x in gear['slots'].values() if gear_db['rows'][x['id']].get('imStats')}}
path=root/'assets/preview/recovery-inputs.json'; text=json.dumps(out,ensure_ascii=False,indent=2)+'\n'
if '--check' in sys.argv:assert path.read_text()==text,'Resource input tables have drifted'
else:path.write_text(text)
