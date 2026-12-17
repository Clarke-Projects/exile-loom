#!/usr/bin/env python3
"""Stage small read-only reference views. Never copy account IDs or absolute paths."""
import argparse
import hashlib
import json
from pathlib import Path

root=Path(__file__).resolve().parents[1]
base=root.parent/'My build'/'skill-editor'
out=root/'assets'/'preview'/'reference-observations.json'
source=('damage-benchmarks.json','upgrade-path.json')
data={}
digests={}
for name in source:
    payload=(base/name).read_bytes()
    digests[name]=hashlib.sha256(payload).hexdigest()
    data[name]=json.loads(payload)
bench,path=(data[name] for name in source)
visible=['skill', 'component', 'caster', 'level', 'weaponSet', 'tooltipDps', 'averageHit', 'count']
observations=[{k: row[k] for k in visible if k in row} for row in bench['observations']]
stages=[{k:v for k,v in row.items() if k not in ('variant',)} for row in path['stages']]
result={'schema':1,'sources':digests,'reported_on':bench['reportedOn'],
        'targets':bench['targets'],'target_metric':bench['metric'],'target_build':bench['build'],
        'observations':observations,'roadmap':{'metric':path['metric'],'stages':stages}}
text=json.dumps(result,ensure_ascii=False,indent=2,sort_keys=True)+'\n'
a=argparse.ArgumentParser()
a.add_argument('--check',action='store_true')
if a.parse_args().check:
    if out.read_text()!=text:
        raise SystemExit('Reference evidence has changed: review and regenerate.')
else:
    out.write_text(text)
