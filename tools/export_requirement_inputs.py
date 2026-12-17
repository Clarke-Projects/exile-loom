"""Export raw native gem requirement rows and relevant base implicits, not UI totals."""
import base64
import gzip
import hashlib
import io
import json
import pathlib
import sys
import tarfile

from source_archive import read_member

root=pathlib.Path(__file__).resolve().parents[1]
src=root.parent/'My build'
sources={}
def read(path, compact=False, binary=False):
    data=(src/path).read_bytes()
    sources[path]=hashlib.sha256(data).hexdigest()
    if binary:return data
    return json.loads(gzip.decompress(base64.b64decode(data)) if compact else data)
gems=read('skill-editor/skills.base64',True)
with tarfile.open(fileobj=io.BytesIO(read('poe2-data/source_snapshot.tar.gz',binary=True))) as pinned:
    raw_gems=json.loads(read_member(pinned, 'rep-skill_gems.min.json'))
tree=read('passive-tree/Demon-Magus-Endgame-Plant-Magus.json')
classes=read('passive-tree/class-graphs.json')
gear=read('gear-editor/gear_catalog.base64',True)
assert gems['version']==gear['version']=='1.0.0.4'
# These supplemental inputs intentionally cover only the fixture's reviewed equipment.
fixture=json.loads((root/'assets/preview/planned-input.json').read_text())
def row(data, id):return data.get('aliases',{}).get(id,id)
hound_path=root/'assets/preview/planned-hound.json'
hound_bytes=hound_path.read_bytes()
sources['native:planned-hound.json']=hashlib.sha256(hound_bytes).hexdigest()
hound=json.loads(hound_bytes)['skill']
ids={row(gems,g['id']) for e in [*fixture['gems'],hound] for g in [e,*e['links']]}
entries={}
for id in sorted(ids):
    g=gems['rows'][id]
    native=raw_gems.get(id) or raw_gems.get(id.replace('/Items/Gem/','/Items/Gems/'))
    if native:
        assert native['color']==g['color'],id
    if g.get('reqWeights') is not None:
        assert native and native['requirement_weights']==g['reqWeights'],id
    entries[id]={'role':g['role'],'color':g['color'],'weights':g.get('reqWeights'),
        'levels':{lv:r[3] for lv,r in g['levels'].items() if len(r)>3 and r[3] is not None}}
for alias,id in gems['aliases'].items():
    if id in entries:entries[alias]=entries[id]
known_gears={i['id']:gear['rows'][i['id']].get('imStats',[]) for i in fixture['items']}
out={'schema': 1,'catalog': gems['version'],'tree_revision': tree['revision'],'source_sha256': sources,
         'attributes': tree['state']['attributes'],'base_attributes': classes['classes']['Witch']['attributes'],
         'skills': entries,'base_implicits': known_gears}
dest=root/'assets/preview/requirement-inputs.json'
text=json.dumps(out,ensure_ascii=False,separators=(',',':'))+'\n'
if '--check' in sys.argv:assert dest.read_text()==text,'Pinned requirement input tables have drifted'
else:dest.write_text(text)
