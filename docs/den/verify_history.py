# bboxy450-singularity · Credit reuse accurately
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Check the public map against the offline package and its pinned witnesses."""
from collections import Counter
from datetime import date
import json, os, re, subprocess, sys, zipfile
from pathlib import Path
import history

base = Path(__file__).resolve().parent
root = base.parents[1]
dest = base / 'public/architecture'


def build(seed):
    subprocess.run([sys.executable, '-B', base/'atlas.py'], check=True,
                   env=dict(os.environ, PYTHONHASHSEED=str(seed)))
    return (dest/'map.json').read_bytes(), (dest/'Singularity.zip').read_bytes()


if not (root/'target/debug/bboxy450-den').exists():
    subprocess.run(['make', 'test-den'], cwd=root, check=True)
data, package = build(1)
assert (data, package) == build(2)
atlas = json.loads(data)
parts = atlas['parts']
counts = Counter()
with zipfile.ZipFile(dest/'Singularity.zip') as bundle:
    for key, part in parts.items():
        if not part['files']:
            continue
        source = bundle.read(key+'.den').decode()
        body = json.loads(source.split('\n  body ')[1].splitlines()[0])
        ledger = body.split('Rust source ledger [path,sha256,module notes,public names,test examples,history]\n')[1]
        assert list(part['history']) == part['files']
        for line in ledger.splitlines():
            path, digest, notes, api, tests, trail = json.loads(line)
            assert trail == part['history'][path] and 1 <= len(trail) <= 7
            assert trail == sorted(trail, key=lambda r: (r['date'], r['url']))
            assert len({r['url'] for r in trail}) == len(trail)
            kinds = {r['kind'] for r in trail}
            assert 'commit' in kinds and kinds <= {*history.KINDS, 'commit'}
            counts.update(kinds)
            for row in trail:
                assert set(row) == {'date','kind','title','url','via'}
                assert all(isinstance(v, str) and v for v in row.values())
                date.fromisoformat(row['date'])
                assert not history.PRIVATE.search(row['title'])
                if row['kind'] == 'commit':
                    prefix = history.ORG+'bboxy450-'+part['repo']+'/commit/'
                    assert re.fullmatch(re.escape(prefix)+r'[0-9a-f]{40}', row['url'])
                else:
                    assert row['url'].startswith(history.BLOB+row['kind']+'s/') or (
                        row['kind']=='decision' and row['url']==history.BLOB+'specs/terminal-core.md#L125-L135')
            counts['KB' if len(kinds)>1 else 'commit only'] += 1
            counts['linked'] += any(r['via'].startswith('Linked from ') for r in trail)
            counts['trailer'] += any(r['via'].startswith('Task trailer') for r in trail)
assert counts['commit'] == 1389 and all(counts[k] for k in (*history.KINDS, 'linked', 'trailer', 'commit only'))
print('Files by evidence (overlapping)', dict(sorted(counts.items())))

kitty = parts['KittyGraphics']['history']['crates/bboxy450-kitty-graphics/src/lib.rs']
assert any(r['url']==history.BLOB+'specs/terminal-core.md' for r in kitty)
assert not any('keyboard' in r['title'].lower() for r in kitty)
commit = '371f45545344392931af7c537281777f3ba75271'
message = subprocess.check_output(['git','show','-s','--format=%B',commit], cwd=root)
assert b'Spec: terminal-core D8 (KB)' in message
spec = subprocess.check_output(['git','show',history.KB+':specs/terminal-core.md'], cwd=root/'.bboxy')
lines = spec.decode().splitlines()[124:135]
assert 'D8' in lines[0] and '2026-11-12' in lines[0] and '32 images' in lines[8]
assert any(r['kind']=='decision' and r['date']=='2026-11-12' and commit in r['via']
           and r['url'].endswith('specs/terminal-core.md#L125-L135') and '32 images' in r['title']
           for r in kitty)

# A title, shared basename or missing trailer must never supply a KB edge.
path = 'crates/other/src/lib.rs'
fake = [('2026-11-12', '0'*40, 'Kitty graphics', ['tasks/not-in-snapshot.den'])]
kb = history.records(lambda folder, *args: subprocess.check_output(['git', *args], cwd=folder), root)
fallback = history.history('singularity', path, 'crates/other', fake, kb)
assert [r['kind'] for r in fallback] == ['commit']
assert 'crates/other' not in history.PATH.findall('crates/other-extra crates/other/src/lib.rs')
assert all(history.PRIVATE.search(s) for s in ('user@example.org', '/Users/example/src', 'seat:'+'A'*26))
print('Map and ZIP byte-identical across seeds. D8, unrelated names, missing trailer and privacy checks held.')
