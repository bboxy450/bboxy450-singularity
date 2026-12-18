// Public site layer over the showcase: a Download action in the title bar and a launcher-style panel for it.
// Credit reuse per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
(function () {
  const VERSION = '0.3.11';
  const ZIP = 'bboxy450-singularity-' + VERSION + '-macos-arm64.zip';
  const REL = 'https://github.com/bboxy450/releases/releases/download/singularity-v' + VERSION + '/';
  const el = Lab.el;

  function copyRow(label, cmd) {
    const note = el('span', { class: 'note' }, 'copy');
    const row = el('button', { class: 'opt', type: 'button', onclick: () => {
      const done = () => { note.textContent = 'copied'; setTimeout(() => { note.textContent = 'copy'; }, 1600); };
      const failed = () => { note.textContent = 'select to copy'; };
      if (navigator.clipboard) navigator.clipboard.writeText(cmd).then(done, failed); else failed();
    } }, el('span', { class: 'what' }, el('b', {}, label), el('code', {}, cmd)), note);
    return row;
  }

  function panel() {
    const close = el('button', { class: 'x', type: 'button', title: 'close (esc)', onclick: hide }, C.kbd('esc'));
    return el('div', { class: 'dl', role: 'dialog', 'aria-label': 'Download Singularity' },
      el('div', { class: 'head' }, C.logo(40), el('div', {}, el('b', {}, 'Singularity'), el('small', {}, 'macOS · Apple silicon')), close),
      el('a', { class: 'opt sel', href: REL + ZIP }, el('span', { class: 'what' }, el('b', {}, 'Download for macOS'), el('code', {}, ZIP)), C.kbd('↵')),
      copyRow('Homebrew', 'brew tap bboxy450/tap && brew trust --tap bboxy450/tap && brew install --cask bboxy450/tap/singularity'),
      el('p', { class: 'sig' }, 'Signed with an Apple Development certificate and GPG key 844ECC0587DE7AB0. Not notarized. ',
        el('a', { href: REL + ZIP + '.asc' }, 'Signature'), ' · ',
        el('a', { href: REL + ZIP + '.sha256' }, 'SHA-256'), ' · ',
        el('a', { href: 'https://github.com/bboxy450/releases' }, 'Releases')));
  }

  const scrim = el('div', { class: 'dl-scrim', hidden: '', onclick: e => { if (e.target === scrim) hide(); } });
  document.body.append(scrim);
  function show() { scrim.innerHTML = ''; scrim.append(panel()); scrim.hidden = false; scrim.querySelector('.opt.sel').focus(); }
  function hide() { scrim.hidden = true; if (location.hash === '#download') history.replaceState(null, '', location.pathname + location.search); }
  addEventListener('keydown', e => { if (!scrim.hidden && e.key === 'Escape') { e.stopPropagation(); hide(); } }, true);

  const bar = document.querySelector('.titlebar.app-bar');
  const app = document.getElementById('app');
  const pause = el('button', { type: 'button', class: 'playback' });
  function setPaused(value) {
    REAL.pause(value);
    pause.title = value ? 'Resume replay' : 'Pause replay';
    pause.setAttribute('aria-label', pause.title);
  }
  setPaused(matchMedia('(prefers-reduced-motion: reduce)').matches);
  pause.onclick = () => setPaused(!app.classList.contains('paused'));
  bar.querySelector('.spacer').after(pause,
    el('a', { class: 'source', href: 'https://github.com/bboxy450/bboxy450-singularity#install' }, 'GitHub'),
    el('button', { class: 'dl-btn', type: 'button', onclick: show }, 'Download'));
  if (location.hash === '#download') show();
})();
