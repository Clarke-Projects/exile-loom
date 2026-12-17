#!/usr/bin/env python3
"""Stage named socket rules from the audited RePoE/PoB input, not display text."""
import base64
import gzip
import hashlib
import json
import sys
from pathlib import Path

root=Path(__file__).resolve().parents[1]
src=root.parent/'My build'/'skill-editor'/'skills.base64'
raw=src.read_bytes()
v=json.loads(gzip.decompress(base64.b64decode(raw)))
assert v['version']=='1.0.0.4'
keys=('role','meta','tags','rule','f','refOnly')
records={i:{k:g[k] for k in keys} for i,g in v['rows'].items()}
out=root/'assets/preview/gem-layout-rules.json'
s=json.dumps({'schema':1,'catalog':v['version'],'source_sha256':hashlib.sha256(raw).hexdigest(),
              'rows':records},ensure_ascii=False,sort_keys=True,separators=(',',':'))+'\n'
if '--check' in sys.argv:
    if out.read_text()!=s:raise RuntimeError('Pinned layout rule summary differs')
else:out.write_text(s)
