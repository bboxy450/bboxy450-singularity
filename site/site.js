// Public site layer over the showcase: a Download action in the title bar and a launcher-style panel for it.
// Credit reuse per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
(function () {
  const VERSION = '0.3.17';
  const ZIP = 'bboxy450-singularity-' + VERSION + '-macos-arm64.zip';
  const REL = 'https://github.com/bboxy450/releases/releases/download/singularity-v' + VERSION + '/';
  const el = Lab.el;

  // Copy the same instruction even on a slow connection.
  const prompt = 'Read https://bboxy450.lol/install.md and help me set up Singularity on this Mac. Check what I already have. Verify the app, reuse my existing agent, and explain any missing dependency before installing it. Leave sign-in and permissions to me. Open the app and show me the next action.';
  const MAIL = 'singularity@bboxy450.lol';

  // `shown` is what the row displays; `text` is what it copies (the same by default).
  function copyRow(label, shown, text) {
    const note = el('span', { class: 'note' }, 'copy');
    const row = el('button', { class: 'opt', type: 'button', onclick: () => {
      const done = () => { note.textContent = 'copied'; setTimeout(() => { note.textContent = 'copy'; }, 1600); };
      const failed = () => { note.textContent = 'select to copy'; };
      const value = text ? text() : shown;
      if (navigator.clipboard) navigator.clipboard.writeText(value).then(done, failed); else failed();
    } }, el('span', { class: 'what' }, el('b', {}, label), el(text ? 'small' : 'code', {}, shown)), note);
    return row;
  }

  function panel() {
    const close = el('button', { class: 'x', type: 'button', title: 'close (esc)', onclick: hide }, C.kbd('esc'));
    return el('div', { class: 'dl', role: 'dialog', 'aria-label': 'Download Singularity' },
      el('div', { class: 'head' }, C.logo(40), el('div', {}, el('b', {}, 'Singularity'), el('small', {}, 'macOS · Apple silicon')), close),
      el('a', { class: 'opt sel', href: REL + ZIP }, el('span', { class: 'what' }, el('b', {}, 'Download for macOS'), el('code', {}, ZIP)), C.kbd('↵')),
      el('a', { class: 'opt', href: 'first-stroke.html' }, el('span', {class: 'what'}, el('b', {}, 'Try a canvas'), el('small', {}, 'Change a brush and draw. No account or installation.'))),
      copyRow('Homebrew', 'brew tap bboxy450/tap && brew trust --tap bboxy450/tap && brew install --cask bboxy450/tap/singularity'),
      copyRow('Copy install prompt', 'Paste into your coding agent. It checks this Mac and helps connect one agent. You handle sign-in.', () => prompt),
      el('a', { class: 'opt', href: 'mailto:' + MAIL + '?subject=Mobile%20early%20access&body=I%27d%20like%20early%20access%20to%20the%20Singularity%20iPhone%20app.%0A%0AApple%20ID%20email%20for%20TestFlight%3A%20' },
        el('span', { class: 'what' }, el('b', {}, 'iPhone app, early access'), el('small', {}, 'Email ' + MAIL + ' to ask for a TestFlight invite.')), el('span', { class: 'note' }, 'email')),
      el('p', { class: 'sig' }, 'Install not working, or any feedback? Email ', el('a', { href: 'mailto:' + MAIL + '?subject=Singularity%20feedback' }, MAIL), '. ',
        el('a', { href: 'install.md' }, 'Read the prompt'), '. Not on Apple silicon? ',
        el('a', { href: 'https://github.com/bboxy450/bboxy450-singularity' }, 'Build from source'), '; pull requests and emailed patches are welcome.'),
      el('p', { class: 'sig' }, 'Developer ID signed and notarized by Apple; GPG key 844ECC0587DE7AB0. ',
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
    el('a', { class: 'source', href: 'first-stroke.html' }, 'Try canvas'),
    el('a', { class: 'source', href: 'https://github.com/bboxy450/bboxy450-singularity#install' }, 'GitHub'),
    el('button', { class: 'dl-btn', type: 'button', onclick: show }, 'Download'));
  if (location.hash === '#download') show();
})();
