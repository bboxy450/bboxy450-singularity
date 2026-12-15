// Singularity · https://github.com/bboxy450/bboxy450-singularity
// Credit reuse per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// Scripted turns for the public replay. No local logs, model access or command execution.
(() => {
  const ask = text => ({ kind: 'user_message', blocks: [{ type: 'text', text }] });
  const say = markdown => ({ kind: 'agent_message', markdown });
  const tool = (name, tool_kind, input, text) => ({
    kind: 'tool_call', name, tool_kind, input_raw: JSON.stringify(input), output: [{ type: 'text', text }]
  });
  const run = (command, output) => tool('bash', 'execute', { command }, output);
  const python = (source, output) => tool('mcp__bboxy__python_execute', 'execute', { source }, output);

  function scene(id, profile, ...items) {
    const turn = id + '-turn';
    const events = [
      { type: 'session_started', meta: { session: id, cwd: '~/src/singularity', profile } },
      { type: 'profile_changed', profile, model: 'acp:' + profile },
      { type: 'turn_started', turn }
    ];
    items.forEach((body, item) => {
      const { kind, name, tool_kind } = body;
      events.push({ type: 'item_started', item: String(item), turn, kind, head: { name, tool_kind } },
        { type: 'item_completed', item: String(item), status: { status: 'completed' }, body });
    });
    events.push({ type: 'turn_ended', turn, reason: { reason: 'end_turn' } });
    HARNESS_SESSIONS[id] = events.map(event => ({ event }));
  }

  scene('frame budget', 'claude-acp',
    ask('Which part of the frame is slow?'),
    run('tail -n 240 frames.csv', 'layout,draw,encode,present\n0.8,1.5,21.2,0.9'),
    say('The cursor moves every frame. The rest of the pane stays still. I’ll count how many rows get rebuilt.'),
    python('rows = sh("cat dirty-rows.csv").out.splitlines()\nrows[-3:]', '["118,1", "118,1", "118,1"]'),
    say('**118 rows rebuilt** for one changing row. The cursor invalidates the whole pane.'),
    tool('grep', 'search', { pattern: 'invalidate', path: 'src/render' }, 'src/render/cursor.rs:84: pane.invalidate()'),
    say('I’ll isolate the cursor and compare the same trace again.'));

  scene('orbit.wasm', 'codex-acp',
    ask('Keep the orbit running while I change the trail color.'),
    python('orbit = servitor.new("orbit", kit="game")\nstore["orbit"] = str(orbit)', 'orbit/src/lib.rs'),
    say('I’ll keep position and velocity in the running document. Only the renderer needs to change.'),
    run('git diff -- orbit/src/lib.rs', '- const TRAIL: u32 = 0x6699ff;\n+ const TRAIL: u32 = 0xffb649;'),
    run('cargo test -p orbit', 'test orbit::keeps_velocity ... ok\ntest orbit::keeps_phase ... ok'),
    say('**2 tests passed.** The trail is amber and the orbit continues from the same point.'));

  scene('build events', 'claude-acp',
    ask('Wake me for builds. Keep project chat in the digest.'),
    python('attention.get()', 'conversation: wake · event: inbox'),
    say('I’ll change the two rules on this seat.'),
    python('attention.watch("#builds", kind="event")\nattention.set("#project", "digest")', '2 overrides'),
    python('attention.list()', 'channels/builds    event           wake\nchannels/project   conversation    digest'),
    say('Build events wake this seat. Project chat goes to the digest.'));

  scene('canvas tests', 'codex-acp',
    ask('Check the canvas on iPhone after rotation.'),
    python('ios.up()\nios.screen()', 'Canvas · Layers · Export'),
    say('I’ll draw a diagonal and compare its endpoints before and after rotating.'),
    python('ios.flow("rotate-canvas.yml")', 'portrait → landscape → portrait\n3 checks passed'),
    say('The points still line up at **(24, 84)** and **(256, 412)**.'));

  const scenes = ['frame budget', 'glyph-atlas', 'canvas tests', 'orbit.wasm', 'build events'];
  window.REAL = {
    harnessFor(seat, index) {
      if (seat.harness === 'zsh') return;
      const hx = scenes[index % scenes.length];
      if (index === 1) seat.pal = 4;
      Object.assign(seat, { hx, harness: 'bboxy450-harness', title: hx === 'glyph-atlas' ? 'glyph flicker' : hx, state: 'active' });
    }
  };
})();
