# bboxy450-singularity · Credit reuse accurately
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Bounded evidence from release ancestors and the public Den snapshot."""
from collections import Counter, defaultdict
import io, re, tarfile
from pathlib import Path

KB = '2aab6c513b02791030d08a15d14c4336020131a6'
ORG = 'https://github.com/bboxy450/'
BLOB = ORG+'.bboxy-bboxy450-singularity/blob/'+KB+'/'
D8 = '371f45545344392931af7c537281777f3ba75271'
KINDS = ('task', 'spec', 'decision', 'invariant')
PATH = re.compile(r'(?<![\w./-])(?:crates|verification)/[\w.-]+(?:/[\w.-]+)*/?(?![\w./-])')
PRIVATE = re.compile(r'@|/Users/|/home/|https?://|[0-9A-Z]{26}|[0-9a-f]{32}', re.I)


def records(git, root):
    kb = root / '.bboxy'
    snapshot = git(kb, 'show', '-s', '--format=%cs', KB).decode().strip()
    archive = git(kb, 'archive', KB, *(k+'s' for k in KINDS))
    info, mentions, links = {}, defaultdict(set), defaultdict(dict)
    with tarfile.open(fileobj=io.BytesIO(archive)) as tree:
        for member in tree:
            path = member.name
            if not member.isfile() or not path.endswith(('.md', '.den')) or Path(path).stem == 'README':
                continue
            text = tree.extractfile(member).read().decode()
            title = re.search(r'(?m)^  title "(.+)"$|^title: (.+)$', text)
            if not title:
                continue
            title = (title[1] or title[2]).strip("'").strip('"')
            if PRIVATE.search(title):
                continue
            kind = path.split('/')[0][:-1]
            created = re.search(r"(?m)^created: '?(\d{4}-\d{2}-\d{2})", text)
            dated = re.match(r'tasks/(\d{4}-\d{2}-\d{2})-', path)
            stamp = created or dated
            date = stamp[1] if stamp else None
            info[path] = (date, kind, title[:160], 'created' if created else 'filename' if dated else 'snapshot')
            # Ignore migration metadata, signed event logs and appended task reports.
            text = re.split(r'(?m)^  (?:managed|metadata|extra|extensions) |^ *## Report from |^  """$', text)[0]
            for source in PATH.findall(text):
                mentions[source.rstrip('/.')].add(path)
            for line, content in enumerate(text.splitlines(), 1):
                for ref in re.findall(r'\[\[([\w./-]+)(?=[|#\]])', content):
                    links[path].setdefault(ref, line)
    aliases = defaultdict(set)
    for path in info:
        for name in (path, path.rsplit('.', 1)[0], Path(path).stem):
            aliases[name].add(path)
    counts = dict(missing=0, ambiguous=0, absent=len(info)-len(links))
    examples, connected = [], {}
    for path in sorted(info):
        targets = set()
        for ref, line in links[path].items():
            matches = aliases.get(ref, ())
            if len(matches) == 1:
                targets.update(matches)
                continue
            reason = 'ambiguous' if matches else 'missing'
            counts[reason] += 1
            if counts[reason] <= 10:
                examples.append(dict(source=path, line=line, reason=reason, matches=len(matches)))
        connected[path] = sorted(targets)
    return info, mentions, connected, dict(counts=counts, examples=examples), snapshot


def changes(git, folder, sha, rust):
    log = git(folder, 'log', '--no-renames', '--diff-filter=AM', '--name-only',
              '--format=%x00%cs %H %s%x01%(trailers:key=Task,valueonly,separator=%x2C)',
              sha, '--', '*.rs')
    touched = defaultdict(list)
    for block in log.decode().split('\0')[1:]:
        header, *files = block.splitlines()
        subject, trailers = header.split('\x01')
        date, commit, title = subject.split(' ', 2)
        if PRIVATE.search(title):
            title = 'Source change'
        for file in rust.intersection(files):
            touched[file].append((date, commit, title[:160], trailers.split(',')))
    return touched


def history(repo, path, component, commits, kb):
    info, mentions, connected, _, snapshot = kb
    candidates = defaultdict(set)
    rows, selected = [], {}
    for _, commit, _, tasks in commits:
        candidates['commit'].add(commit)
        for task in tasks:
            if task in info and info[task][1] == 'task':
                candidates['task'].add(task)
                if len(selected) >= 2:
                    continue
                selected.setdefault(task, 'Task trailer · '+commit)
    endpoints = commits[:1]
    if len(candidates['commit']) > 1:
        endpoints += commits[-1:]
    for date, commit, title, _ in endpoints:
        rows.append(dict(date=date, kind='commit', dateBasis='commit', title=title,
                         url=ORG+'bboxy450-'+repo+'/commit/'+commit, via='Changed '+path))
    prefix = 'crates/bboxy450-harness/' if repo == 'harness' else ''
    file = prefix + path
    directory = (prefix + component).rstrip('/.')
    # This commit cites a specific decision within a much older, multi-topic spec.
    if D8 in candidates['commit']:
        candidates['decision'].add(D8)
        rows.append(dict(date='2026-11-12', kind='decision', dateBasis='decision', via='Spec: terminal-core D8 · '+D8,
                         url=BLOB+'specs/terminal-core.md#L125-L135',
                         title='Draw inline in any pane using Kitty graphics. Keep up to 32 images of 16 Mpx each, outside scrollback.'))
    for source in (file, directory):
        if not source:
            continue
        for record in sorted(mentions.get(source, ())):
            kind = info[record][1]
            if source == directory and kind == 'task':
                continue
            if not candidates[kind]:
                selected[record] = 'Names '+source
            candidates[kind].add(record)
    for parent in list(selected):
        if info[parent][1] != 'task':
            continue
        for record in connected[parent]:
            kind = info[record][1]
            if kind == 'task':
                continue
            if not candidates[kind]:
                selected[record] = 'Linked from '+parent
            candidates[kind].add(record)
    for record, via in selected.items():
        date, kind, title, basis = info[record]
        rows.append(dict(date=date, kind=kind, title=title,
                         url=BLOB+record, via=via, dateBasis=basis))
    visible = Counter(row['kind'] for row in rows)
    for row in rows:
        kind = row['kind']
        row.update(snapshotDate=snapshot, omitted=len(candidates[kind])-visible[kind])
    return sorted(rows, key=lambda row: (row['date'] or '9999-12-31', row['url']))
