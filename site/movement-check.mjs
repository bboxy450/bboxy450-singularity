// Loads the site's Movement generator without a browser. Fails when a view would have nothing to draw,
// when the same clock gives two answers, or when a day later nothing new has happened (an hour can be quiet).
import './movement-data.js';
const now = Date.UTC(2026, 11, 28, 18, 0, 0), M = movementData(now);
const need = ['seats', 'seat_spawns', 'seat_states', 'tasks', 'task_events', 'reports', 'commits', 'artifacts_recent', 'provenance_events',
  'doc_writes', 'sessions', 'turns', 'runs_1h', 'failed_commands', 'tool_calls_24h', 'questions', 'receipts', 'session_raster_10m'];
const empty = need.filter(k => !M[k].length);
if (empty.length) throw new Error('empty: ' + empty);
if (JSON.stringify(M) !== JSON.stringify(movementData(now))) throw new Error('same clock, different data');
const later = movementData(now + 86400000);
if (later.task_events.at(-1).ts_ms <= M.task_events.at(-1).ts_ms) throw new Error('a day later, nothing new');
const from = now - M.meta.window_ms;
for (const c of M.commits) if (!(c.ts_ms > from && c.ts_ms <= now)) throw new Error('commit outside the window');
for (const e of M.task_events) if (e.ts_ms > now) throw new Error('event from the future');
console.log(JSON.stringify(M.meta.counts));
