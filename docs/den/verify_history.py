# bboxy450-singularity · Credit reuse accurately
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Check the public map against the offline package and its pinned witnesses."""
from collections import Counter
from datetime import date
from graphlib import TopologicalSorter
import io, tarfile, json, os, re, subprocess, sys, zipfile
from pathlib import Path
import history

base = Path(__file__).resolve().parent
root = base.parents[1]
dest = base / 'public/architecture'


def build(seed):
    subprocess.run([sys.executable, '-B', base/'atlas.py'], check=True,
                   env=dict(os.environ, PYTHONHASHSEED=str(seed)))
    return (dest/'map.json').read_bytes(), (dest/'Singularity.zip').read_bytes()


def synthetic(snapshot):
    archive = io.BytesIO()
    with tarfile.open(fileobj=archive, mode='w') as tree:
        for name, body in {
            'tasks/a.den': '[[same]] [[same]] [[secret-missing]] [[secret-missing]]',
            'tasks/b.den': '[[specs/same]] [[specs/same.den]] [[specs/other]]',
            'tasks/c.den': 'crates/x/lib.rs',
            'specs/same.den': 'crates/x/lib.rs',
            'specs/other.md': 'crates/x',
            'decisions/same.md': '',
        }.items():
            member = tarfile.TarInfo(name)
            data = ('title: Public\n'+body).encode()
            member.size = len(data)
            tree.addfile(member, io.BytesIO(data))
    return history.records(lambda _, cmd, *args: snapshot.encode() if cmd == 'show' else archive.getvalue(), root)


captures = []
for snapshot in ('2026-01-01', '2026-02-01'):
    kb = synthetic(snapshot)
    assert kb[2]['tasks/a.den'] == []
    assert kb[2]['tasks/b.den'] == ['specs/other.md', 'specs/same.den']
    assert kb[3]['counts'] == {'missing': 1, 'ambiguous': 1, 'absent': 4}
    assert [x['matches'] for x in kb[3]['examples']] == [2,0]
    assert all(x['line']==2 and x['source']=='tasks/a.den' for x in kb[3]['examples'])
    commits = [('2025-01-01', str(i)*40, 'Change', ['tasks/'+t+'.den']*2)
               for i,t in enumerate('abcc')]
    rows = history.history('singularity', 'crates/x/lib.rs', 'crates/x', commits, kb)
    assert 'secret-missing' not in json.dumps(rows)
    assert [r['url'] for r in rows[2:]] == [history.BLOB+p for p in ('specs/same.den','tasks/a.den','tasks/b.den')]
    assert [r['omitted'] for r in rows] == [2,2,1,1,1]
    assert all(r['snapshotDate']==snapshot for r in rows)
    assert all(r['date'] is None and r['dateBasis']=='snapshot' for r in rows[2:])
    captures.append([{k:v for k,v in r.items() if k!='snapshotDate'} for r in rows])
assert captures[0] == captures[1]


if not (root/'target/debug/bboxy450-den').exists():
    subprocess.run(['make', 'test-den'], cwd=root, check=True)
data, package = build(1)
local = root/'target/den-citations.json'
diagnostics = local.read_bytes()
assert (data, package) == build(2)
assert diagnostics == local.read_bytes()
atlas = json.loads(data)
assert set(atlas)=={'parts','prompt','pins','edges'}
snapshot = subprocess.check_output(['git','show','-s','--format=%cs',history.KB], cwd=root/'.bboxy').decode().strip()
parts = atlas['parts']
counts = Counter()
with zipfile.ZipFile(dest/'Singularity.zip') as bundle:
    assert len(atlas['edges']) == 174
    assert len(list(TopologicalSorter({k:p['deps'] for k,p in parts.items()}).static_order())) == 56
    edges = Counter()
    for key, part in parts.items():
        source = bundle.read(key+'.den').decode()
        for private in ('/Users/', '/home/', '/tmp/', '/var/folders/', 'secret-missing'):
            assert private not in source and private.encode() not in data
        expected = []
        for line, text in enumerate(source.splitlines(), 1):
            match = re.fullmatch(r'  (link |include den)"(\w+\.den)"', text)
            if match:
                mode = 'link' if match[1]=='link ' else 'den'
                dst = match[2]
                assert dst in bundle.namelist()
                expected.append({'from':key+'.den','line':line,'mode':mode,'request':dst,'to':dst})
                edges[key,Path(dst).stem,mode] += 1
        assert part['relations'] == expected
        if not part['files']:
            continue
        body = json.loads(source.split('\n  body ')[1].splitlines()[0])
        ledger = body.split('Rust source ledger [path,sha256,module notes,public names,test examples,history]\n')[1]
        assert list(part['history']) == part['files']
        for line in ledger.splitlines():
            path, digest, notes, api, tests, trail = json.loads(line)
            assert trail == part['history'][path] and 1 <= len(trail) <= 7
            assert trail == sorted(trail, key=lambda r: (r['date'] or '9999-12-31', r['url']))
            assert len({r['url'] for r in trail}) == len(trail)
            kinds = {r['kind'] for r in trail}
            assert 'commit' in kinds and kinds <= {*history.KINDS, 'commit'}
            counts.update(kinds)
            for row in trail:
                assert set(row) == {'date','kind','title','url','via','snapshotDate','dateBasis','omitted'}
                assert all(isinstance(row[k], str) and row[k] for k in ('title','url','via'))
                assert row['snapshotDate']==snapshot
                assert type(row['omitted']) is int and row['omitted'] >= 0
                assert row['dateBasis'] in ('commit','created','filename','decision','snapshot')
                assert (row['dateBasis']=='commit') == (row['kind']=='commit')
                if row['dateBasis']=='snapshot':
                    assert row['date'] is None
                else:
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
assert edges == Counter(map(tuple, atlas['edges']))
assert counts == dict(KB=1235, commit=1389, decision=157, invariant=13, linked=76,
                      spec=1167, task=462, trailer=269, **{'commit only':154})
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
assert any(r['kind']=='decision' and r['dateBasis']=='decision' and r['date']=='2026-11-12' and commit in r['via']
           and r['url'].endswith('specs/terminal-core.md#L125-L135') and '32 images' in r['title']
           for r in kitty)

# A title, shared basename or missing trailer must never supply a KB edge.
path = 'crates/other/src/lib.rs'
fake = [('2026-11-12', '0'*40, 'Kitty graphics', ['tasks/not-in-snapshot.den'])]
kb = history.records(lambda folder, *args: subprocess.check_output(['git', *args], cwd=folder), root)
assert json.loads(diagnostics)==kb[3] and len(kb[3]['examples']) <= 20
fallback = history.history('singularity', path, 'crates/other', fake, kb)
assert [r['kind'] for r in fallback] == ['commit']
assert 'crates/other' not in history.PATH.findall('crates/other-extra crates/other/src/lib.rs')
assert all(history.PRIVATE.search(s) for s in ('user@example.org', '/Users/example/src', 'seat:'+'A'*26))
print('Map and ZIP byte-identical across seeds. D8, unrelated names, missing trailer and privacy checks held.')
