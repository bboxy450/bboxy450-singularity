// Singularity · https://github.com/bboxy450/bboxy450-singularity
// The site's stand-in for the records a Movement tab reads in the app. Every value is invented:
// movementData(now) is a pure function of the clock, so two visitors see the same swarm at the same minute
// and a reload a minute later shows it one minute further on. Nothing here comes from a real machine.
(function (root) {
  'use strict';
  const MIN = 60000, H = 60 * MIN, DAY = 24 * H, WIN = 7 * DAY, SLOT = 30 * MIN, BIN = 10 * MIN, ROOT = 'demo';

  function rnd() {
    const s = Array.prototype.join.call(arguments, '|');
    let h = 2166136261;
    for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
    h ^= h >>> 15; h = Math.imul(h, 0x2c1b3c6d); h ^= h >>> 12; h = Math.imul(h, 0x297a2d39); h ^= h >>> 15;
    return (h >>> 0) / 4294967296;
  }
  const int = (lo, hi, ...k) => lo + Math.floor(rnd(...k) * (hi - lo + 1));
  const pick = (list, ...k) => list[Math.floor(rnd(...k) * list.length)];
  const chars = (alphabet, n, k) => { let s = ''; for (let i = 0; i < n; i++) s += alphabet[Math.floor(rnd(...k, i) * alphabet.length)]; return s; };
  const ulid = (...k) => '01' + chars('0123456789ABCDEFGHJKMNPQRSTVWXYZ', 24, k);
  const sha = (...k) => chars('0123456789abcdef', 40, k);
  const iso = ms => new Date(ms).toISOString();

  const WORKERS = ['Nyx Copperwing', 'Rook Ashwhisper', 'Sable Thornquill', 'Aster Vale', 'Kestrel Dunmore', 'Velvet Marsh', 'Orrin Hale', 'Ione Lark'];
  const MUSES = ['Pip Wrenfield', 'Marrow Finch'];
  const VERBS = ['fix', 'trim', 'prove', 'port', 'measure', 'split', 'retire', 'wire', 'bound', 'replay'];
  const NOUNS = ['glyph-atlas', 'ring-buffer', 'pane-focus', 'seat-wake', 'task-ledger', 'scroll-anchor', 'cursor-blink', 'wasm-stage', 'inbox-order', 'frame-budget', 'split-tree', 'receipt-ladder'];
  const AREAS = {
    'bboxy450-singularity': ['crates/bbt-mux', 'crates/bbt-mux', 'crates/bbt-mux', 'crates/bboxy450-term', 'crates/bboxy450-term', 'scripts', 'verification', 'Makefile', 'plugins/wasm', 'crates/bbt-ui', 'crates/bbt-proto', 'site', 'lab/web', 'README.md', 'crates/bboxybook', 'crates/bbt-doc'],
    'bboxy450-harness': ['src', 'src', 'src', 'plugins', 'verification']
  };
  const FILES = ['lib.rs', 'model.rs', 'layout.rs', 'store.rs', 'tests.rs', 'wire.rs', 'README.md'];
  const COMMANDS = ['cargo nextest run -p bbt-mux', 'make test-formal', 'git push origin HEAD:main', 'cargo clippy -p bboxy450-term', 'sh scripts/land-fast.sh'];
  const TOOLS = ['bboxy.knowledge_fetch', 'bboxy.knowledge_write', 'bboxy.task_status', 'bboxy.task_report', 'bboxy.message_ack', 'bboxy.seat_get', 'bboxy.browser_cdp', 'bboxy.browser_open', 'bboxy.task_delegate', 'bboxy.task_accept', 'bboxy.seat_close', 'bboxy.workspace_audit'];
  const ASKS = ['Push the release tag now?', 'Two layouts pass. Which one ships?', 'The gate needs 30 GiB free. Clear the cache?', 'Rename the public crate?'];

  const oracle = { id: ulid('seat', 'oracle'), name: 'Vesper Greywind', role: 'oracle', profile: 'claude' };
  const solo = { id: ulid('seat', 'solo'), name: 'Lumen Foxglove', role: 'solo', profile: 'claude' };

  // One task from brief to verdict, laid out whole. `now` later hides whatever has not happened yet.
  function plan(s, j) {
    const k = s + ':' + j, t0 = s * SLOT + Math.floor(rnd('t0', k) * SLOT);
    const slug = pick(VERBS, 'verb', k) + '-' + pick(NOUNS, 'noun', k) + '-' + chars('abcdefghjkmnpqrstvwxyz', 2, ['slug', k]);
    const day = iso(t0).slice(0, 10);
    const p = { k, t0, id: ulid('task', k), slug, path: 'tasks/' + day + '-' + slug + '.den', link: '[[tasks/' + day + '-' + slug + ']]',
      title: slug.replace(/-..$/, '').replace(/-/g, ' ').replace(/^./, c => c.toUpperCase()), events: [], commits: [] };
    if (rnd('kind', k) < .12) { p.imported = true; p.events.push([t0, null, 'done']); return p; }
    const r = rnd('role', k);
    p.role = r < .12 ? 'creativity' : r < .22 ? 'solo' : 'executor';
    p.seat = p.role === 'solo' ? solo : { id: ulid('seat', k), name: pick(p.role === 'creativity' ? MUSES : WORKERS, 'name', k), role: p.role, profile: p.role === 'creativity' ? 'claude' : 'codex', born: t0 };
    p.session = ulid('session', k);
    p.claim = t0 + int(20, 240, 'claim', k) * 1000;
    let work = (p.role === 'creativity' ? int(5, 25, 'work', k) : int(8, 75, 'work', k)) * MIN;
    if (rnd('ask', k) < .07) { p.ask = p.claim + Math.floor(work * .4); p.answer = p.ask + int(3, 45, 'answer', k) * MIN; work += p.answer - p.ask; }
    p.exit = rnd('exit', k) < .9 ? 0 : 1;
    p.events.push([t0, null, 'open'], [p.claim, 'open', 'claimed']);
    if (rnd('stale', k) < .03) { p.quit = p.claim + work; p.end = Infinity; return p; }  // claimed, then silence
    p.report = p.claim + work;
    p.events.push([p.report, 'claimed', 'reported']);
    if (p.exit === 0 && rnd('verdict', k) < .95) {
      p.end = p.report + int(1, 14, 'accept', k) * MIN;
      p.events.push([p.end, 'reported', 'accepted'], [p.end + 5000, 'accepted', 'done']);
    } else {
      p.end = p.report + int(2, 20, 'reject', k) * MIN;
      p.events.push([p.end, 'reported', 'rejected']);
    }
    const n = p.role === 'creativity' ? 0 : p.exit === 0 ? pick([0, 1, 1, 1, 2, 3], 'commits', k) : pick([0, 0, 1], 'commits', k);
    for (let i = 0; i < n; i++) p.commits.push(commit(k + ':' + i, p.claim + Math.floor(work * (i + 1) / (n + .2)), p));
    p.hasReport = rnd('report-doc', k) < .9;
    return p;
  }

  function commit(k, ts, p) {
    const repo = rnd('repo', k) < .84 ? 'bboxy450-singularity' : 'bboxy450-harness', areas = {};
    for (let i = int(1, 3, 'areas', k); i > 0; i--) { const a = pick(AREAS[repo], 'area', k, i); areas[a] = (areas[a] || 0) + int(1, 4, 'files', k, i); }
    return { repo, sha: sha('commit', k), ts_ms: ts, author: 'Boxy', signature: 'G',
      subject: p ? p.title : pick(['Tighten', 'Document', 'Rename', 'Pin'], 'subject', k) + ' ' + pick(NOUNS, 'what', k).replace(/-/g, ' '),
      task: p ? p.path : null, asked: !p || rnd('asked', k) < .08 ? 'operator ' + iso(ts).slice(0, 10) : null,
      files: Object.values(areas).reduce((a, b) => a + b, 0), insertions: Math.floor(Math.exp(rnd('ins', k) * 6.5)), deletions: Math.floor(Math.exp(rnd('del', k) * 5)) - 1, areas };
  }

  function movementData(now) {
    const from = now - WIN, plans = [], loose = [];
    for (let s = Math.floor(from / SLOT) - 6; s <= Math.floor(now / SLOT); s++) {
      const mood = rnd('mood', Math.floor(s / 8)), n = Math.floor((mood < .4 ? .04 : .25 + mood * .9) + rnd('n', s));
      for (let j = 0; j < n; j++) { const p = plan(s, j); if (p.t0 <= now) plans.push(p); }
      if (mood >= .4 && rnd('loose', s) < .07) loose.push(commit('loose:' + s, s * SLOT + int(0, SLOT - 1, 'loose-at', s), null));
    }
    const inWindow = t => t > from && t <= now;
    const M = { meta: { generated_ms: now, window_ms: WIN, knowledge_root_id: ROOT, live: true, errors: {},
      note: 'Invented data for bboxy450.lol. No value here was recorded on a real machine.' },
      seats: [], seat_spawns: [], seat_states: [], tasks: [], task_events: [], reports: [], commits: [], artifacts_recent: [],
      provenance_events: [], doc_writes: [], docs_by_type: [], pulse_10m: [], session_pulse_1h: [], sessions: [], turns: [],
      runs_1h: [], failed_commands: [], tool_calls_24h: [], questions: [], receipts: [], session_raster_10m: [],
      machines: { machines: [{ id: 'ssh:forge', kind: 'ssh', route: '', directory: '~/work' }] }, workspaces: [] };
    const seat = (who, p) => ({ id: who.id, name: who.name, role: who.role, class: who.role === 'oracle' ? 'oracle' : 'worker', harness: 'bboxy450-harness',
      session: p ? p.session : ulid('session', who.id, Math.floor(now / DAY)), where: 'local', tasks: [], state: 'active', grade: 'reported',
      detail: 'acp:' + who.profile + '-acp · Thinking', waiting_kind: p && p.ask <= now && p.answer > now ? 'question' : null, turn_open: true, observed_ms: now - int(1, 40, 'seen', who.id, Math.floor(now / MIN)) * 1000, process: 'running' });
    const rasterFrom = Math.floor((now - 26 * H) / H) * H, hours = new Map();
    const bin = (session, t, k, first, asked) => {
      const row = { session, t, tool_calls: int(2, 30, 'calls', k, t), agent_messages: int(0, 4, 'said', k, t), user_messages: first ? 1 : 0, questions: asked ? 1 : 0, failed: rnd('failed', k, t) < .1 ? int(1, 3, 'failures', k, t) : 0 };
      M.session_raster_10m.push(row);
      const h = Math.floor(t / H) * H, sum = hours.get(h) || hours.set(h, { n: 0, calls: 0, failed: 0 }).get(h);
      sum.n += Math.ceil(row.tool_calls / 6); sum.calls += row.tool_calls; sum.failed += row.failed;
      if (row.failed) M.failed_commands.push({ started_ms: t + int(0, BIN - 1, 'failed-at', k, t), session, label: pick(COMMANDS, 'command', k, t), status: 'failed', exit_code: pick([1, 1, 2, 101], 'exit-code', k, t), duration_ms: int(400, 90000, 'took', k, t) });
      return row;
    };
    const receipt = (ts, sender, recipient, rungs, wake, cls) => rungs.forEach((evidence, i) => { if (inWindow(ts)) M.receipts.push({ ts_ms: ts + i * 400, recipient, sender, evidence, wake, class: cls }); });

    M.seats.push(seat(oracle));
    for (const p of plans) {
      const events = p.events.filter(e => e[0] <= now), last = events[events.length - 1];
      for (const [ts, a, b] of events) if (inWindow(ts)) { M.task_events.push({ ts_ms: ts, task: p.id, from: a, to: b, path: p.path, knowledge_root_id: ROOT }); M.doc_writes.push({ ts_ms: ts, doc: p.id }); }
      const commits = p.commits.filter(c => c.ts_ms <= now), reported = p.report <= now;
      M.commits.push(...commits.filter(c => inWindow(c.ts_ms)));
      const verify = 'make test-' + p.slug.split('-')[1];
      M.tasks.push({ path: p.path, id: p.id, status: last[2], title: p.title, assignee: p.seat ? 'seat:' + p.seat.id : null, delegated_by: 'seat:' + oracle.id, role: p.role || null,
        created: iso(p.t0), updated: iso(last[0]), verify, verify_exit: reported ? p.exit : null, report: reported ? 'reports/' + p.path.slice(6) : null,
        report_commit: reported && commits.length ? commits[commits.length - 1].sha : null, summary: null, produced_by: null });
      if (p.imported) continue;
      if (reported && p.hasReport) { M.reports.push({ path: 'reports/' + p.path.slice(6), created: iso(p.report), task: p.link, author: 'seat:' + p.seat.id, commits: commits.map(c => c.sha), verify: { command: verify, exit_code: p.exit } }); if (inWindow(p.report)) M.doc_writes.push({ ts_ms: p.report, doc: ulid('report', p.k) }); }
      if (p.seat.born && inWindow(p.seat.born)) M.seat_spawns.push({ ts_ms: p.seat.born + 5000, seat: p.seat.id });
      if (p.claim > now) continue;
      const rungs = ['sender-stored', 'recipient-stored'].concat(rnd('queued', p.k) < .8 ? ['native-queued'] : [], rnd('hinted', p.k) < .5 ? ['hinted'] : [], rnd('acked', p.k) < .12 ? ['application-acknowledged'] : []);
      receipt(p.claim, oracle.id, p.seat.id, rungs, 'now', 'oracle');
      if (reported) receipt(p.report, p.seat.id, oracle.id, rnd('report-hint', p.k) < .4 ? ['sender-stored', 'recipient-stored', 'hinted'] : ['sender-stored', 'recipient-stored'], 'now', 'worker');
      if (p.end <= now) receipt(p.end, oracle.id, p.seat.id, ['sender-stored', 'recipient-stored'], 'none', 'oracle');
      const stop = Math.min(p.report || p.quit, now), live = stop === now;
      if (live && p.seat !== solo) M.seats.push(seat(p.seat, p));
      if (stop <= rasterFrom) continue;
      M.sessions.push({ session: p.session, started_ms: p.claim, cwd: '~/work/singularity', profile: p.seat.profile, branch: null, commit: null, last_ms: stop, turns: 1 + (p.ask <= now ? 1 : 0) });
      M.turns.push({ session: p.session, turn: ulid('turn', p.k), started_ms: p.claim, ended_ms: live ? null : p.report || null, reason: 'end_turn', input_tokens: null, output_tokens: null, cost_micros_usd: null });
      if (p.ask <= now) M.questions.push({ session: p.session, started_ms: p.ask, ended_ms: p.answer <= now ? p.answer : null, status: p.answer <= now ? 'completed' : 'pending', body: '{"message":"' + pick(ASKS, 'question', p.k) + '","schema":{}}' });
      for (let t = Math.max(rasterFrom, Math.floor(p.claim / BIN) * BIN); t <= stop; t += BIN) {
        if (p.ask <= t && p.answer > t + BIN) continue;
        bin(p.session, t, p.k, t <= p.claim, p.ask >= t && p.ask < t + BIN);
        if (t > now - DAY) M.seat_states.push({ ts_ms: Math.min(now, t + int(0, BIN - 1, 'state', p.k, t)), seat: p.seat.id, state: 'active', grade: 'reported', detail: 'acp:' + p.seat.profile + '-acp · Thinking', waiting_kind: null });
      }
      if (!live && stop > now - DAY) M.seat_states.push({ ts_ms: stop, seat: p.seat.id, state: 'idle', grade: 'reported', detail: null, waiting_kind: null });
    }
    M.seats.push(seat(solo, plans.find(p => p.seat === solo && p.claim <= now && !(p.report <= now))));
    // The supervising seat works whenever the swarm does.
    const watch = M.seats[0].session;
    M.sessions.push({ session: watch, started_ms: Math.floor(now / DAY) * DAY - 3 * H, cwd: '~/work/singularity', profile: 'claude', branch: null, commit: null, last_ms: now - int(1, 50, 'watch', Math.floor(now / MIN)) * 1000, turns: 12 });
    for (let t = rasterFrom; t <= now; t += BIN) if (rnd('mood', Math.floor(t / SLOT / 8)) >= .4 && rnd('watching', t) < .6) bin(watch, t, 'watch', false, false);

    M.commits.push(...loose.filter(c => inWindow(c.ts_ms)));
    M.commits.sort((a, b) => b.ts_ms - a.ts_ms);
    // Provenance trails the work by most of a day, as it does on the machine these views were drawn from.
    const fed = now - 19 * H, perDay = new Map();
    for (const c of M.commits) if (c.ts_ms <= fed) {
      const area = Object.keys(c.areas)[0];
      for (let i = 0; i < Math.min(3, c.files); i++) {
        const k = [c.sha, i], grade = rnd('grade', ...k) < .28 ? 'reported' : 'inferred', held = rnd('claimed', ...k), name = area.includes('.') || area === 'Makefile' ? area : area + '/' + pick(FILES, 'file', ...k);
        M.artifacts_recent.push({ id: ulid('artifact', ...k), kind: pick(['file', 'file', 'file', 'other', 'markdown', 'image'], 'kind', ...k), grade, digest_grade: 'observed', claimed: held < .05 ? true : held < .12 ? null : false,
          custody: null, attribution_reason: grade === 'inferred' ? 'no-active-seat' : null, created: iso(c.ts_ms), updated: iso(c.ts_ms + i * 1000), name,
          last: { kind: 'committed', ref: i ? name : 'git:commit/' + c.sha, seat: grade === 'reported' ? oracle.id : null, reason: null, ts: String(c.ts_ms) }, history_len: int(1, 4, 'history', ...k) });
        const d = iso(c.ts_ms).slice(0, 10); perDay.set(d, (perDay.get(d) || 0) + 1);
      }
    }
    const today = Math.floor(now / DAY), byDay = [];
    for (let d = today; d > today - 44; d--) {
      const key = iso(d * DAY).slice(0, 10), n = perDay.get(key) || (d < today - 7 && rnd('old-day', d) < .45 ? Math.floor(Math.exp(rnd('old-n', d) * 6)) + 1 : 0);
      if (n) byDay.push({ day: key, n });
    }
    byDay.push({ day: iso((today - 44) * DAY).slice(0, 10), n: 40 });
    const total = byDay.reduce((n, d) => n + d.n, 0), kept = M.artifacts_recent.filter(a => a.claimed).length;
    M.artifact_totals = { by_day: byDay, claimed: [{ claimed: 0, n: total - kept }, { claimed: 1, n: kept }],
      by_grade_kind: [{ grade: 'inferred', kind: 'file', n: Math.round(total * .72) }, { grade: 'reported', kind: 'file', n: total - Math.round(total * .72) }] };
    for (let d = today; d > today - 7; d--) if (rnd('gap', d) < .5) {
      const ts = d * DAY + int(0, DAY - 1, 'gap-at', d);
      if (ts <= now) M.provenance_events.push({ ts_ms: ts, subject: 'activity/provenance/gap', source: 'provenance', payload: JSON.stringify({ root: ROOT, owner: 'seat:' + oracle.id, operation: 'write', request: ulid('gap', d), origin: 'git', producer: null, revision: int(2, 900, 'revision', d) }) });
    }
    for (const [t, sum] of hours) { M.runs_1h.push({ t, status: 'completed', n: sum.n, calls: sum.calls }); if (sum.failed) M.runs_1h.push({ t, status: 'failed', n: sum.failed, calls: sum.failed }); }
    const calls = M.session_raster_10m.reduce((n, r) => n + r.tool_calls, 0);
    M.tool_calls_24h = TOOLS.map((label, i) => { const n = Math.max(1, Math.round(calls / (i + 2) / 3)); return { label, n, failed: Math.round(n * rnd('tool-failed', label) * .25) }; });
    const newest = key => (a, b) => (b[key] > a[key]) - (b[key] < a[key]);
    M.tasks.sort(newest('updated')); M.reports.sort(newest('created')); M.artifacts_recent.sort(newest('updated')); M.artifacts_recent.length = Math.min(250, M.artifacts_recent.length);
    M.receipts.sort(newest('ts_ms')); M.receipts.length = Math.min(500, M.receipts.length);
    M.seat_states.sort(newest('ts_ms')); M.seat_states.length = Math.min(400, M.seat_states.length);
    M.failed_commands = M.failed_commands.filter(f => f.started_ms > now - DAY && f.started_ms <= now).sort(newest('started_ms'));
    M.sessions.sort(newest('started_ms')); M.questions.sort(newest('started_ms')); M.provenance_events.sort(newest('ts_ms'));
    for (const list of [M.task_events, M.doc_writes, M.seat_spawns, M.session_raster_10m, M.runs_1h]) list.sort((a, b) => (a.ts_ms ?? a.t) - (b.ts_ms ?? b.t));
    M.meta.counts = Object.fromEntries(Object.entries(M).filter(e => Array.isArray(e[1])).map(([k, v]) => [k, v.length]));
    return M;
  }

  root.movementData = movementData;
  if (root.document) root.MOVEMENT = movementData(Date.now());
})(globalThis);
