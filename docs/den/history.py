# bboxy450-singularity · Credit reuse accurately
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Bounded evidence from release ancestors and the public Den snapshot."""
from collections import defaultdict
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
    info, mentions, links = {}, defaultdict(set), defaultdict(set)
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
            date = stamp[1] if stamp else snapshot
            info[path] = (date, kind, title[:160], '' if stamp else ' · snapshot date')
            # Ignore migration metadata, signed event logs and appended task reports.
            text = re.split(r'(?m)^  (?:managed|metadata|extra|extensions) |^ *## Report from |^  """$', text)[0]
            for source in PATH.findall(text):
                mentions[source.rstrip('/.')].add(path)
            links[path].update(re.findall(r'\[\[([\w./-]+)(?=[|#\]])', text))
    aliases = defaultdict(list)
    for path in info:
        for name in (path, path.rsplit('.', 1)[0], Path(path).stem):
            aliases[name].append(path)
    connected = {p: sorted({aliases[x][0] for x in refs if len(aliases[x]) == 1})
                 for p, refs in links.items()}
    return info, mentions, connected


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
    info, mentions, connected = kb
    rows, selected = [], {}
    for _, commit, _, tasks in commits:
        for task in tasks:
            if len(selected) < 2 and task in info and info[task][1] == 'task':
                selected.setdefault(task, 'Task trailer · '+commit)
        if len(selected) == 2:
            break
    endpoints = commits[:1] + commits[-1:] if len(commits) > 1 else commits
    for date, commit, title, _ in endpoints:
        rows.append(dict(date=date, kind='commit', title=title,
                         url=ORG+'bboxy450-'+repo+'/commit/'+commit, via='Changed '+path))
    prefix = 'crates/bboxy450-harness/' if repo == 'harness' else ''
    file = prefix + path
    directory = (prefix + component).rstrip('/.')
    kinds = {info[p][1] for p in selected}
    # This commit cites a specific decision within a much older, multi-topic spec.
    if any(c[1] == D8 for c in commits):
        kinds.add('decision')
        rows.append(dict(date='2026-11-12', kind='decision', via='Spec: terminal-core D8 · '+D8,
                         url=BLOB+'specs/terminal-core.md#L125-L135',
                         title='Draw inline in any pane using Kitty graphics. Keep up to 32 images of 16 Mpx each, outside scrollback.'))
    for source in (file, directory):
        if not source:
            continue
        for record in sorted(mentions.get(source, ())):
            kind = info[record][1]
            if source == directory and kind == 'task':
                continue
            if kind not in kinds:
                kinds.add(kind)
                selected[record] = 'Names '+source
    for parent in list(selected):
        if info[parent][1] != 'task':
            continue
        for record in connected[parent]:
            kind = info[record][1]
            if kind != 'task' and kind not in kinds:
                kinds.add(kind)
                selected[record] = 'Linked from '+parent
    for record, via in selected.items():
        date, kind, title, note = info[record]
        rows.append(dict(date=date, kind=kind, title=title,
                         url=BLOB+record, via=via+note))
    return sorted(rows, key=lambda row: (row['date'], row['url']))
