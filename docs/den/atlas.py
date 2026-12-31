# bboxy450-singularity · Credit reuse accurately
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Build an offline Den graph and a light index from the two immutable release trees."""
import hashlib, io, json, re, subprocess, tarfile, tempfile, tomllib, zipfile
from pathlib import Path
from intent import intent
import history

base = Path(__file__).resolve().parent
root = base.parents[1]
dest = base / 'public/architecture'
dest.mkdir(exist_ok=True)
den = root / 'target/debug/bboxy450-den'
pin = 'f2e2ee2360fca5ce1dabfe6a83932b8e8e9866a6'
host = 'https://github.com/bboxy450/bboxy450-'
sub = 'crates/bboxy450-harness'
def git(path,*args):
    return subprocess.check_output(['git','-C',path,*args])
rev = git(root,'ls-tree',pin,sub).decode().split()[2]
pins = {'singularity':pin,'harness':rev}
quote = lambda s: json.dumps(s,ensure_ascii=False)
credit = '// bboxy450-singularity · Credit reuse accurately https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md\n'
records, parts, owned, expected = {}, {}, set(), set()
titles = {}
def record(name, title, body, deps=()):
    titles[name] = title
    return (credit+f'module recipes.{name}\nrecipe {name} {{\n  title {quote(title)}\n'
            + f'  intent {quote(intent[name][0])}\n  constraint {quote(intent[name][1])}\n'
            + ''.join(f'  link "{dep}.den"\n' for dep in deps)
            + '  body '+quote(body)+'\n}\n')

kb = history.records(git, root)
(root/'target/den-citations.json').write_text(quote(kb[3]))
print('Citation diagnostics', kb[3]['counts'])
for repo,sha in pins.items():
    folder = root if repo=='singularity' else root/sub
    paths = git(folder,'ls-tree','-r','--name-only',sha).decode().splitlines()
    rust = {p for p in paths if p.endswith('.rs')}
    changes = history.changes(git, folder, sha, rust)
    expected.update((repo,p) for p in rust)
    data = {}
    archive = git(folder,'archive',sha,'*.rs','*Cargo.toml','verification/coverage.toml','verification/contracts.toml')
    with tarfile.open(fileobj=io.BytesIO(archive)) as t:
        for f in t:
            if f.isfile():
                data[f.name] = t.extractfile(f).read().decode()
    manifests = {str(Path(p).parent):tomllib.loads(s) for p,s in data.items() if p.endswith('Cargo.toml')}
    coverage = tomllib.loads(data['verification/coverage.toml'])['crate']
    contracts = tomllib.loads(data['verification/contracts.toml'])['contract']
    for path,m in manifests.items():
        pkg = m.get('package')
        if not pkg: continue
        name = pkg['name']
        key = ''.join(x.capitalize() for x in re.split('[-_]',name.removeprefix('bboxy450-')))
        assert key not in parts,key
        dependencies = {}
        for target,config in [('all',m),*m.get('target',{}).items()]:
            for role in ('dependencies','build-dependencies','dev-dependencies'):
                for alias,dep in config.get(role,{}).items():
                    if isinstance(dep,dict) and dep.get('workspace'):
                        dep = manifests['.']['workspace']['dependencies'][alias]
                    package = dep.get('package',alias) if isinstance(dep,dict) else alias
                    dependencies.setdefault(package,[]).append(target+' '+role)
        parts[key] = dict(repo=repo,path=path,name=name,summary=pkg.get('description') or name,
                          files=[],deps=dependencies,coverage=[c for c in coverage if c['name']==name],contracts=[])
    extra = 'Verification' if repo=='singularity' else 'HarnessChecks'
    parts[extra]=dict(repo=repo,path='',name=extra,summary='Independent implementation witnesses and model checks',files=[],deps={},coverage=[],contracts=[])
    for p in sorted(rust):
        key=max((k for k,v in parts.items() if v['repo']==repo and (v['path']=='.' or p.startswith(v['path']+'/'))),key=lambda k:len(parts[k]['path']),default=extra)
        if p.startswith('verification/'): key=extra
        owned.add((repo,p))
        source=data[p]
        api=re.findall(r'(?m)^\s*pub\s+(?:async\s+|unsafe\s+)?(?:fn|struct|enum|trait|type|mod|const)\s+(\w+)',source)
        tests=re.findall(r'#\[(?:\w+::)?test(?:\(.*?\))?\]\s*(?:#\[.*?\]\s*)*(?:async )?fn (\w+)',source)
        doc=' '.join(re.findall(r'(?m)^//! (.+)',source)[:2])[:220]
        trail = history.history(repo, p, parts[key]['path'], changes[p], kb)
        parts[key]['files'].append([p,hashlib.sha256(source.encode()).hexdigest(),doc,sorted(set(api)),tests,trail])
    for c in contracts:
        matches=[(len({f[0] for f in v['files']}.intersection(c.get('sources',[]))),k) for k,v in parts.items() if v['repo']==repo]
        n,k=max(matches)
        parts[k if n else extra]['contracts'].append(c)

assert expected==owned and sum(len(v['files']) for v in parts.values())==len(expected)
assert len(expected)==1389
names={v['name']:k for k,v in parts.items()}
assert set(intent)==set(parts)|{'System','Prompt'}
ledger_header = 'Rust source ledger [path,sha256,module notes,public names,test examples,history]\n'
index={}
for k,v in parts.items():
    deps=sorted({names[x] for x in v['deps'] if x in names and names[x]!=k})
    repo=v['repo']
    url=host+repo+'/blob/'+pins[repo]+'/'
    body='Source '+url+v['path']+'\nDeclared dependencies by target and use\n'+quote(v['deps'])
    body+='\nCoverage and limits\n'+quote(v['coverage'])+'\nContracts grouped by strongest source overlap\n'
    body+='\n'.join(map(quote,v['contracts']))+'\n'+ledger_header
    body+='\n'.join(map(quote,v['files']))
    records[k]=record(k,v['summary'],body,deps)
    index[k]=dict(name=v['name'],summary=v['summary'],deps=deps,repo=repo,url=url,path=v["path"],
                  history={f[0]:f[5] for f in v['files']},
                  files=[f[0] for f in v['files']],models=sorted(set(m for c in v['coverage'] for m in c['models'])),
                  laws=[c.get('title',c['name']) for c in v['contracts']])
print(len(parts),'components,',len(expected),'pinned Rust files')

prompt=f"""Rebuild Singularity and its harness in one private, empty workspace. Start with Rebuild.den, then read System.den and follow the component records. Use the attached bundle as the architecture and test plan. For exact source fidelity fetch https://github.com/bboxy450/bboxy450-singularity at {pin}, initialize its pinned submodules recursively and verify crates/bboxy450-harness is at {rev}. Fetch the public knowledge checkout https://github.com/bboxy450/.bboxy-bboxy450-singularity at {history.KB} into the empty .bboxy path for test inputs. Read the sixth ledger field for dated evidence. Follow Task trailers, exact file or component mentions and one hop from selected tasks. Sample up to two distinct matching trailer tasks in Git log order. Prefer exact file references to component directories, breaking ties by record path. Mentions and links give context without proving causation. dateBasis identifies commit, created, filename or decision dates. A snapshot basis means an unknown event date (null). snapshotDate dates the KB capture. omitted counts additional distinct eligible sources of this kind for the file, repeated on each visible row. Expect at most the first and last changes at each exact path, two tasks and one record per other kind. Missing or renamed records and prior paths can leave only source commits. Verify every Rust file against the SHA-256 ledgers before building. If source is unavailable, implement from the interfaces and properties, marking every inferred decision. Keep attribution and license terms. Inspect build instructions first. Build with make build, then run make test and make smoke in an isolated environment. Run the broken controls as expected failures. Exercise a two-seat message, a restart and a stale grimoire handoff. Report revisions, test exits, missing dependencies and differences. Do not install globally, deploy, access credentials or claim equivalence from a bounded model."""
records['Prompt']=record('Prompt','One request to reconstitute the system',prompt)
records['System']=record('System','An agent is a file that thinks.',"""Read in three passes. Den states intent. Harness IR records the interaction. The host joins the two through granted operations.

Manifestation. Parse a role and its instructions into the prompt. Resolve Den includes from a fixed snapshot, retain hashes and keep links inert. Reject cycles before dispatch. A grimoire binds checked outputs to named inputs. Replacing a revision invalidates downstream acceptance even when bytes return to their first value.

Invocation. A frontend enters Harness through its protocol. Context and policy shape the request before provider dispatch. Record observable turns and tool outcomes in the store. Rebuild a view by replaying records. Never repeat a committed effect during replay. On an uncertain result, inspect the original operation id. Python execution is a client of granted tools. Expose SQL for inspection, with unavailable sources named explicitly.

Correspondence. TermMux owns sessions and the boundary between seats, tasks, knowledge and message delivery. Storage, delivery and acknowledgement are different observations. Carry the seat generation across asynchronous work. A late reply for a previous owner cannot mutate the replacement. Disconnecting a view leaves the PTY owner alive. Recover the view from a checkpoint and subsequent output.

Embodiment. TermProto carries typed changes to the UI model. Feed terminal bytes through TermCore, shape visible content in Render, and translate input back through the session owner. Keep platform services behind the desktop boundary. Load WASM through the host with explicit ports. A servitor can outlive its authoring turn and must have a visible stop path.

Evidence. Follow each component's declared dependencies, module notes, API names and real test names. Read contract bounds and assumptions before interpreting a model verdict. Exercise the implementation witnesses separately. TLA+ exploration is finite. Lean proofs cover their stated propositions. Neither establishes full application equivalence. The ledger covers tracked Rust files, including tests and fixtures. Fetch pinned sources for exact implementation, non-Rust assets and build inputs.""",['Den','Harness','TermMux','TermProto','TermCore','Render','Wasm','Verification'])
records['Rebuild']=credit+'module grimoire.Rebuild\ngrimoire Rebuild {\n  intent "Reconstitute Singularity from checked inputs."\n'+''.join(f'  include den"{k}.den"\n' for k in sorted(records))+'''  step Source {
    run "read Prompt.den and materialize both pins"
    gives "snapshot"
    check "compare all file hashes"
  }
  step Build {
    run "make build"
    needs "Source.snapshot"
    gives "binary"
    check "build exits zero"
  }
  step Witness {
    run "make test && make smoke"
    needs "Build.binary"
    gives "evidence"
    check "review test exits and negative controls"
  }
}
'''
def pack(path,docs):
    with zipfile.ZipFile(path,'w') as z:
        for name,text in sorted(docs.items()):
            z.writestr(zipfile.ZipInfo(name),text.encode(),compress_type=zipfile.ZIP_DEFLATED)
pack(dest/'Singularity.zip',{k+'.den':v for k,v in records.items()})
with tempfile.TemporaryDirectory() as tmp:
    with zipfile.ZipFile(dest/'Singularity.zip') as z:
        z.extractall(tmp)
    paths=sorted(Path(tmp).glob('*.den'))
    args=[arg for p in paths if p.stem!='Rebuild' for arg in ('--bind',p.name,p)]
    graph=json.loads(subprocess.check_output([den,'graph',Path(tmp)/'Rebuild.den',*args]))
    assert len(graph['nodes'])==len(records)
    # Only the CLI root is absolute. All bindings are exact package names.
    ids = {p.name if p.stem!='Rebuild' else str(p): p.name for p in paths}
    assert sorted(n['id'] for n in graph['nodes']) == sorted(ids)
    edges = []
    relations = {k: [] for k in records}
    for edge in graph['edges']:
        src, dst = ids[edge['from']], ids[edge['to']]
        assert edge['request'] == dst
        a, b = Path(src).stem, Path(dst).stem
        edges.append([a, b, edge['mode']])
        relations[a].append({**edge, 'from':src, 'to':dst})
    assert [s['name'] for s in graph['nodes'][-1]['steps']]==['Source','Build','Witness']
    for node in graph['nodes']:
        key=Path(ids[node['id']]).stem
        assert node['source']==records[key]
        assert '  intent "' in node['source']
        if key in intent:
            for field,value in zip(('intent','constraint'),intent[key]):
                assert value and f'  {field} {quote(value)}' in node['source'].splitlines()
        if key in parts:
            body=json.loads(node['source'].split('\n  body ')[1].splitlines()[0])
            assert [json.loads(row) for row in body.split(ledger_header)[1].splitlines()]==parts[key]['files']
for key,title in {'System':'Architecture and operating principles','Prompt':'Rebuild the two pinned source trees','Rebuild':'Materialize the snapshot, build, and verify'}.items():
    index[key]=dict(name=key,summary=title,deps=[],repo='singularity',url=host+'singularity/tree/'+pin+'/',path='',files=[],models=[],laws=[])
for key,item in index.items():
    item['relations'] = relations[key]
    if key in intent:
        item["purpose"]=intent[key][0]
        item["title"]=titles[key]
        item["summary"]=" ".join(intent[key])
    links=[b for a,b,mode in edges if a==key]
    if key in parts: assert sorted(links)==item['deps']
    else: item['deps']=links
assert len(index)==56 and all(v['files'] for k,v in index.items() if k in parts)
print('Verified',len(records),'Den nodes and',len(graph['edges']),'edges')
for k,v in records.items():
    (dest/(k+'.den')).write_text(v)
(dest/'map.json').write_text(quote(dict(parts=index,prompt=prompt,pins=pins,edges=edges)))

light=credit+'''module recipes.Light
recipe Light {
  title "Two mouths. One Moon."
  attachment "refs/rhythm.svg"
  body "Inspired by the operator’s Eternis Finance poster reference. Original cobalt study for Den. Borrow the changing width of the bars and the silence between them."
}
'''
import math
art='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 360"><rect width="800" height="360" fill="#124aff"/><g stroke="white">'
for x in range(5,800,10):
    r=12+140*abs(math.sin(x/125))
    art+=f'<path d="M{x} 0V360M{x} {180-r}v{2*r}"/><path stroke-width="6" d="M{x} {180-r}v{2*r}"/>'
pack(dest.parent/'inspiration.zip',{'Light.den':light,'refs/rhythm.svg':art+'</g></svg>'})
with tempfile.TemporaryDirectory() as tmp:
    with zipfile.ZipFile(dest.parent/'inspiration.zip') as z:
        z.extractall(tmp)
    cmd=[den,'graph',Path(tmp)/'Light.den']
    ref=Path(tmp)/'refs/rhythm.svg'
    node=json.loads(subprocess.check_output(cmd))['nodes'][0]
    assert node['sha256']==hashlib.sha256(ref.read_bytes()).hexdigest()
    ref.unlink()
    assert subprocess.run(cmd,capture_output=True).returncode==1
    ref.symlink_to(den)
    bad=subprocess.run(cmd,capture_output=True)
    assert bad.returncode==1 and b'within bundle' in bad.stderr
print('Attachment digest, missing file and escaping symlink checked')

(dest/'index.html').write_text((root/'crates/bboxy450-den/atlas.html').read_text())
