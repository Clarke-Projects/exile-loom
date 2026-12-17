#!/usr/bin/env python3
"""Stage existing exact pinned art bindings. No network or generated substitutes."""
import hashlib
import json
import re
import shutil
import sqlite3
import sys
from pathlib import Path

root=Path(__file__).resolve().parents[1]
source=root.parent/'My build'
release=root/'data'/'poe2-1.0.0.4-native-seed-v1'
out=root/'assets'/'catalog-art'
art_url='https://repoe-fork.github.io/poe2/'
name_regex=re.compile(r'assets/(poe2-(?:gear|gems|codex))/([a-f0-9]{19,20}\.webp)\Z')
files={}
missing=0
for db_name in ('base-items.sqlite','uniques.sqlite','skill-gems.sqlite','support-gems.sqlite','augments.sqlite','reference.sqlite'):
    with sqlite3.connect((release/db_name).resolve().as_uri()+'?mode=ro&immutable=1',uri=True) as db:
        for i,j in db.execute('SELECT id,detail_json FROM entries'):
            d=json.loads(j)
            binding=d.get('art')
            if not isinstance(binding,str):continue
            match=name_regex.fullmatch(binding)
            url=d.get('artSource')
            if not (match and isinstance(url,str) and url.startswith(art_url)):
                missing+=1
                continue
            origin=source/binding
            if (not origin.is_file()) or origin.is_symlink():
                missing+=1
                continue
            relative=Path(match.group(1))/match.group(2)
            payload=origin.read_bytes()
            if payload[:4]!=b'RIFF' or payload[8:12]!=b'WEBP':
                raise ValueError(f'Invalid bound art: {binding}')
            digest=hashlib.sha256(payload).hexdigest()
            if relative.as_posix() in files:
                assert files[relative.as_posix()]['sha256']==digest
            else:
                files[relative.as_posix()]={'sha256':digest,'source':url}
            target=out/relative
            if '--check' in sys.argv:
                if target.read_bytes()!=payload:raise ValueError(f'Staged artwork does not match {relative}')
            elif not target.is_file() or target.read_bytes()!=payload:
                target.parent.mkdir(parents=True,exist_ok=True)
                shutil.copyfile(origin,target)
document=(json.dumps({'schema':1,'verified_bindings':dict(sorted(files.items())),'unavailable_records':missing},indent=2,ensure_ascii=False)+'\n')
if '--check' in sys.argv:
    if (out/'manifest.json').read_text()!=document:raise ValueError('Catalog art manifest changed')
else:
    (out/'manifest.json').write_text(document)
print(f'{len(files)} distinct verified art files · {missing} bound records unavailable locally')
