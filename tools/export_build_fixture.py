"""Produce a pinned, read-only canonical input snapshot; no totals are imported."""
import base64
import gzip
import hashlib
import json
import pathlib
import re
import shutil
import sys

root=pathlib.Path(__file__).resolve().parents[1]
src=root.parent/'My build'
files={}
def read(path, compact=False):
    data=(src/path).read_bytes()
    files[path]=hashlib.sha256(data).hexdigest()
    return json.loads(gzip.decompress(base64.b64decode(data)) if compact else data)
def art(row, assets, prefix):
    name=row.get('a')
    if not name or name not in assets:return None
    scoped=prefix+'-'+name
    path=src/'assets'/('poe2-gear' if prefix=='gear' else 'poe2-gems')/name
    if not path.is_file():return None
    if '--check' not in sys.argv:shutil.copyfile(path,root/'assets/preview'/scoped)
    else:assert path.read_bytes()==(root/'assets/preview'/scoped).read_bytes(),scoped
    return scoped
gear=read('gear-editor/hybrid-rings.json')
gear_db=read('gear-editor/gear_catalog.base64',True)
tree=read('passive-tree/Demon-Magus-Endgame-Plant-Magus.json')
tree_db=read('passive-tree/tree.base64',True)
gem_db=read('skill-editor/skills.base64',True)
plan=next(x for x in read('skill-editor/planned-skills.json')['variants'] if x['id']=='plant-crit-hybrid')
damage=read('skill-editor/skill-damage.json')
mana=read('skill-editor/minion-data.json')
ullr=read('gear-editor/owned-ullr.json')
assert gear['version']==damage['version']==gem_db['version']=='1.0.0.4'
assert tree['revision']==tree_db['revision']=='73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18'
items=[]
roll_rules=[]
def roll_text(text,values):
    it=iter(values)
    return re.sub(r'\((-?\d+)[-–—](-?\d+)\)', lambda m:str(next(it,m[0])),text)
for slot,x in gear['slots'].items():
    row=gear_db['rows'][x['id']]
    item={'slot': slot,'id': x['id'],'name': row['n'],'rarity': x['rarity'],'ilvl': x['ilvl'],'category': row['c'],
      'properties': row.get('p',{}),'requirements': row.get('r',{}),'lines': list(row.get('i',[])),
      'art': art(row,gear_db['art'],'gear'), 'stats': [],'sockets': x.get('sockets'), 'granted': row.get('g',[])}
    if x.get('capture')==ullr['capture']:
        item.update(properties=ullr['properties'],lines=ullr['innate']+ullr['lines'],stats=ullr['rolls'],sockets=ullr['sockets'])
    elif row.get('u'):item['lines']+=row.get('f',[])
    for m in x['mods']:
        key=m['id']; vals=m['rolls']; special=gear['special']
        if key==special['id']: schema=[(z['min'],z['max'],z['id']) for z in special['stats']]; text=special['text']
        else:text,schema,*_=gear_db['mods'][key]
        assert len(schema)==len(vals) and all(lo<=v<=hi for (lo,hi,_),v in zip(schema,vals)),(slot,key)
        label=roll_text(text,vals)
        # Expose only lines whose display numbers map 1:1 to known ranges.
        # An affix with game-value scaling or composite output remains readonly.
        matches=list(re.finditer(r'\((-?\d+)[-–—](-?\d+)\)',text))
        exact_ranges=len(matches)==len(schema) and all((int(m[1]),int(m[2]))==(lo,hi) for m,(lo,hi,_) in zip(matches,schema))
        if exact_ranges and any(lo<hi for lo,hi,_ in schema):
            parts=[];end=0
            for match in matches:
                parts.append(text[end:match.start()]);end=match.end()
            parts.append(text[end:])
            roll_rules.append({'slot': slot,'item': x['id'],'mod': key,'label': text,'parts': parts,
                'stat_index': len(item['stats']),'line_index': len(item['lines']),
                'fields': [{'min': lo,'max': hi,'id': stat} for lo,hi,stat in schema]})
        item['lines'].append(label)
        item['stats'] += [[sid,value,label] for (_,_,sid),value in zip(schema,vals)]
    if x.get('instill')==gear['instill']['id']:item['lines'].append('Allocates '+gear['instill']['name'])
    items.append(item)
def gem(x):
    ident=x['id'];r=gem_db['rows'].get(ident) or gem_db['rows'][gem_db['aliases'][ident]]
    return {'id': ident,'name': r['n'],'lv': x.get('lv'),'art': art(r,gem_db['art'],'gem'),
        'mult': r.get('mult'),'stat': list(r.get('static') or []),'links': [gem(l) for l in x.get('links',[]) if l],'tags': r.get('tags',[])}
gems=[gem(g) for g in plan['groups']]
nodes={str(n['id']):n for n in tree_db['nodes']}
route=[{**nodes[str(x)],'allocation':side} for side in ('witch','asc') for x in tree['state'][side]]
assert len(route)==128
output={'schema': 1,'name': plan['label'],'character_class': 'Witch','ascendancy': 'Infernalist','level': 90,
  'catalog': gear['version'],'tree_revision': tree['revision'],'source_sha256': files,'items': items,'gems': gems,
  'tree': [{'id': x['id'],'name': x['n'],'kind': x['kind'],'allocation': x['allocation'],'stats': x['stats']} for x in route],
  'instill': gear['instill'], 'entangle': damage['rows']['Metadata/Items/Gem/SkillGemEntangle']['parts'][0],
  'entangle_mana': mana['mana']['EntanglePlayer']}
out=root/'assets/preview/planned-input.json'
text=json.dumps(output,ensure_ascii=False,indent=2)+'\n'
if '--check' in sys.argv:
 assert out.read_text()==text,'Fixture differs from canonical source'
else:out.write_text(text)

out_rules=root/'assets/preview/gear-roll-rules.json'
rules_text=json.dumps(roll_rules,ensure_ascii=False,indent=2)+'\n'
if '--check' in sys.argv:assert out_rules.read_text()==rules_text,'Roll rules differ from canonical source'
else:out_rules.write_text(rules_text)
