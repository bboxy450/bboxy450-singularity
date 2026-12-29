// Singularity · https://github.com/bboxy450/bboxy450-singularity
// Views inspired by bboxy450-movement-lab (window, tab-field and tab-wild).
(() => {
  const { el } = Lab;
  const random = C.rng('movement');
  const kinds = ['step', 'commit', 'report', 'failed', 'needs you'];
  const colors = ['accent', 'c-ok', 'role-creativity', 'c-errored', 'c-waiting'];
  const lanes = [];
  const totals = el('div', { class: 'mv-counts' });
  const mini = el('div', { class: 'mv-chart' });
  const panel = el('div', { class: 'mv-mini' }, totals, mini);
  const chart = el('div', { class: 'mv-chart' });
  const legend = el('div', { class: 'mv-key' }, kinds.map((name, i) =>
    el('span', { style: '--ink:var(--' + colors[i] + ')' }, name)));
  let view = 'Field';
  const tabs = el('div', { class: 'seg' }, ['Field', 'Score'].map(name =>
    el('button', { onclick: () => { view = name; draw(); } }, name)));
  const pane = el('section', { class: 'pane movement', 'aria-label': 'Movement' },
    el('div', { class: 'mv-bar' }, tabs, legend), chart);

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
    const moving = lanes.filter(l => l.active).length;
    const waiting = lanes.filter(l => l.waiting).length;
    const done = lanes.reduce((n, l) => n + l.cells.filter(k => k === 2).length, 0);
    totals.replaceChildren(el('span', {}, moving + ' moving'), done + ' done 24h', el('span', {}, waiting + ' need you'));
    for (const button of tabs.children) {
      const selected = button.textContent === view;
      button.classList.toggle('on', selected);
      button.setAttribute('aria-pressed', selected);
    }
    const score = view === 'Score';
    chart.classList.toggle('score', score);
    chart.replaceChildren();
    mini.replaceChildren();
    for (const { name, cells, active, waiting } of lanes) {
      const status = name + ' · ' + (waiting ? 'needs you' : active ? 'moving' : 'idle');
      const row = el('div', { class: 'mv-track' + (active ? ' moving' : ''), title: status });
      const small = row.cloneNode();
      const counts = kinds.map(() => 0);
      cells.forEach((k, i) => {
        if (k === null) return;
        counts[k]++;
        const title = name + ' · ' + kinds[k] + ' · ' + (i === 95 ? 'now' : (95 - i) * 15 + 'm ago');
        if (i >= 48) small.append(cell(k, title, i - 47));
        if (!score) row.append(cell(k, title, i + 1));
      });
      if (score) {
        counts.forEach((count, k) => {
          for (let i = 0; i < count; i++) row.append(cell(k, name + ' · ' + kinds[k] + ' × ' + count, 'auto'));
        });
      }
      mini.append(small);
      chart.append(el('span', { title: name }, C.firstName(name) + (score ? ' · ' + counts[2] + ' done' : '')), row);
    }
    const axis = score ? ['0', '24', '48', '72', '96'] : ['−24h', '−18h', '−12h', '−6h', 'now'];
    chart.append(el('span', {}, score ? 'events' : ''), el('div', { class: 'mv-axis' },
      axis.map(t => el('span', {}, t))));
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
    }
    const node = sidebar(model, opts);
    node.prepend(panel);
    return node;
  };
  C.splitView = (tree, opts) => el('div', { class: 'mv-stack' }, pane, splitView(tree, opts));
  setInterval(() => {
    if (document.hidden || document.getElementById('app').classList.contains('paused')) return;
    advance();
    draw();
  }, 1200);
})();
