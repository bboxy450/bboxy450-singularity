// Singularity · https://github.com/bboxy450/bboxy450-singularity
// The sidebar panel and the Movement pane. The six views are the pages in site/movement/.
(() => {
  const { el } = Lab;
  const random = C.rng('movement');
  const kinds = ['step', 'commit', 'report', 'failed', 'needs you'];
  const colors = ['accent', 'c-ok', 'role-creativity', 'c-errored', 'c-waiting'];
  const lanes = [];
  const totals = el('div', { class: 'mv-counts' });
  const mini = el('div', { class: 'mv-chart' });
  const panel = el('div', { class: 'mv-mini' }, totals, mini);
  // The title bar line and the panel totals are counted from the same generated records the tabs read.
  const status = el('span', { class: 'mv-status' });
  function count() {
    const M = movementData(Date.now()), now = M.meta.generated_ms, claimed = new Set();
    let day = 0, week = 0, last = 0;
    for (const e of M.task_events) {
      last = Math.max(last, e.ts_ms);
      if (e.to === 'claimed') claimed.add(e.task);
      if (e.to === 'done' && claimed.has(e.task)) { week++; if (e.ts_ms > now - 86400000) day++; }
    }
    const need = M.questions.filter(q => !q.ended_ms).length + M.tasks.filter(t => t.status === 'reported').length;
    const quiet = Math.floor((now - last) / 60000), working = M.seats.length - 1;
    const pace = quiet < 2 ? 'Moving now' : quiet < 60 ? 'Moving ' + quiet + ' min' : 'Quiet ' + Math.floor(quiet / 60) + ' h';
    status.replaceChildren(el('b', { class: quiet < 60 ? 'go' : '' }, pace), ' · ' + day + ' done/24h · ' + week + ' done/7d · ', el('b', { class: 'ask' }, need + ' need you'));
    totals.replaceChildren(el('span', {}, working + ' moving'), day + ' done 24h', el('span', {}, need + ' need you'));
    const title = document.querySelector('.titlebar.app-bar .ttl');
    if (title && !status.isConnected) title.after(status);
  }
  // Each view is its own page reading window.MOVEMENT, the way a tab in the app reads the records tap.
  // Two frames: the hidden one loads the next minute of data, then they swap, so a refresh never blanks the pane.
  const views = ['Field', 'Chains', 'Provenance', 'Code', 'Sessions', 'Score'];
  const frames = [0, 1].map(() => el('iframe', { class: 'mv-frame', title: 'Movement' }));
  let view = 'Field', front = 0, hover = false;
  function load() {
    const back = frames[1 - front];
    back.onload = () => { frames[front].classList.remove('on'); back.classList.add('on'); front = 1 - front; };
    back.src = 'movement/' + view.toLowerCase() + '.html';
  }
  const tabs = el('div', { class: 'seg' }, views.map(name =>
    el('button', { onclick: () => { view = name; draw(); load(); } }, name)));
  const pane = el('section', { class: 'pane movement', 'aria-label': 'Movement',
    onpointerenter: () => { hover = true; }, onpointerleave: () => { hover = false; } },
    el('div', { class: 'mv-bar' }, tabs), el('div', { class: 'mv-views' }, frames));

  // One column per simulated quarter hour. Reports end a burst, questions hold it.
  function advance() {
    for (const lane of lanes) {
      if (lane.waiting && random() < .18) lane.waiting = false;
      if (!lane.waiting && !lane.active && random() < .11) lane.active = true;
      let event = null;
      if (lane.active) {
        const r = random();
        event = r < .025 ? 4 : r < .075 ? 3 : r < .24 ? 2 : r < .46 ? 1 : 0;
        lane.waiting = event === 4;
        lane.active = event < 2;
      }
      lane.cells.push(event);
      if (lane.cells.length > 96) lane.cells.shift();
    }
  }

  function cell(kind, title, column) {
    return el('i', { title, style: 'background:var(--' + colors[kind] + ');grid-column:' + column });
  }

  function draw() {
    for (const button of tabs.children) {
      const selected = button.textContent === view;
      button.classList.toggle('on', selected);
      button.setAttribute('aria-pressed', selected);
    }
    mini.replaceChildren();
    for (const { name, cells, active, waiting } of lanes) {
      const row = el('div', { class: 'mv-track' + (active ? ' moving' : ''), title: name + ' · ' + (waiting ? 'needs you' : active ? 'moving' : 'idle') });
      cells.forEach((k, i) => {
        if (k !== null && i >= 48) row.append(cell(k, name + ' · ' + kinds[k] + ' · ' + (i === 95 ? 'now' : (95 - i) * 15 + 'm ago'), i - 47));
      });
      mini.append(row);
    }
  }

  // Compose before the showcase measures its glow rectangles on each render.
  const { sidebar, splitView } = C;
  C.sidebar = (model, opts) => {
    if (!lanes.length) {
      for (const space of model.spaces) for (const tab of space.tabs) {
        for (const seat of tab.seats) if (seat.hx) lanes.push({ name: seat.name, cells: [] });
      }
      for (let i = 0; i < 96; i++) advance();
      draw();
      load();
      count();
    }
    const node = sidebar(model, opts);
    node.prepend(panel);
    return node;
  };
  C.splitView = (tree, opts) => el('div', { class: 'mv-stack' }, pane, splitView(tree, opts));
  let beat = 0;
  setInterval(() => {
    if (document.hidden || document.getElementById('app').classList.contains('paused')) return;
    advance();
    draw();
    if (++beat % 25 === 0) { count(); if (!hover) load(); }
    if (!status.isConnected) count();
  }, 1200);
})();
