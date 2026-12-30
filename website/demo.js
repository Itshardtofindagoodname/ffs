// The parts of the website that run: the terminal, the effects, the themes and the shared shell.
const hex = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
const mix = (a, b, amount) => `rgb(${hex(a).map((v, i) => Math.round(v + (hex(b)[i] - v) * amount)).join(' ')})`;
const bright = (c) => { const [r, g, b] = hex(c).map((v) => (v / 255) ** 2.2); return 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05; };
const isLight = (t) => bright(t.bg) / 0.05 > 1.05 / bright(t.bg);
// The first look of the terminal, in the ink of the page. Not a theme of ffs, any other is.
const INK = { name: 'ink', bg: '#ffffff', fg: '#2b6777', dim: '#527f8c', accent: '#52ab98', selection: '#c8d8e4', ansi: Array(16).fill('#2b6777') };
const theme = (name) => (name === 'ink' ? INK : THEMES.find((t) => t.name === name));
// The shades around the panes, like Theme::ui in src/theme.rs.
function paint(el, t) {
  const up = (n) => mix(t.bg, t.fg, n), light = isLight(t), black = hex(t.bg).every((v) => v < 26);
  const [desk, field, tab] = t.name === 'ffs-light' ? ['#e7e5e0', '#ffffff', '#ffffff'] : t.name === 'ffs-dark' ? ['#10100f', '#242321', '#2c2b29']
    : light ? [up(0.1), mix(t.bg, '#ffffff', 0.75), mix(t.bg, '#ffffff', 0.75)] : black ? [up(0.08), up(0.06), up(0.18)] : [mix(t.bg, '#000000', 0.38), up(0.05), up(0.1)];
  const all = { bg: t.bg, ink: t.fg, dim: t.dim, accent: t.accent, selection: t.selection, line: up(0.14), desk, field, tab };
  for (const [k, v] of Object.entries(all)) el.style.setProperty(`--${k}`, v);
  t.ansi.forEach((c, i) => el.style.setProperty(`--a${i}`, c));
  el.classList.toggle('light', light);
}

// Without a word of the visitor in it, so it can be HTML.
const LOG = ['<b class="a3">20a54e1</b> (<b class="a6">HEAD -></b> <b class="a2">main</b>) a page for the status', '<b class="a3">2d19966</b> say what this is', '<b class="a3">c97b01d</b> serve the map', '<b class="a3">57771fa</b> first tests', '<b class="a3">a62ccf3</b> work out the height of an orbit'];
const TESTS = ['parses orbits', 'finds the next pass', 'survives a lost signal', 'draws the map', 'speaks metric'].map((t) => `  <b class="a2">✓</b> ${t}`);
const WALLS = ['northern-lights', 'canyon', 'summer-meadow', 'night-city', 'dunes', 'drift', 'synthwave'];

class Shell {
  constructor(el) {
    this.el = el;
    this.out = $('.sh-out', el);
    this.field = $('input', el);
    this.look = { typing: 'glitch', backspace: 'dissolve', all: 'scramble' };
    this.line = FX.line($('.sh-letters', el));
    this.caret = make('i', { className: 'caret' });
    this.hint = make('span', { className: 'hint' });
    $('.sh-letters', el).prepend(this.caret, this.hint);
    this.past = ['git log --oneline', './test.sh', 'ffs typing particles', 'ffs theme tokyostorm', 'ffs wallpaper canyon', 'help'];
    this.at = this.past.length;
    this.work = 0;
    this.theme(el.dataset.theme);
    if (el.dataset.wall) this.wall(el.dataset.wall);
    this.field.addEventListener('input', () => { this.stop(); this.show(this.field.value); });
    this.field.addEventListener('focus', () => { this.stop(); if (this.typing) this.typing = false, this.set(''); });
    this.field.addEventListener('keydown', (e) => this.key(e));
    ['select', 'keyup', 'pointerup'].forEach((k) => this.field.addEventListener(k, () => this.move()));
    el.addEventListener('pointerup', (e) => { if (!getSelection().toString() && !e.target.closest('button')) this.field.focus({ preventScroll: true }); });
    $('form', el).onsubmit = (e) => { e.preventDefault(); this.enter(); };
    document.fonts.ready.then(() => this.move());
    addEventListener('resize', () => this.move());
  }
  theme(name) {
    const t = theme(name);
    if (!t) return false;
    this.el.dataset.theme = name;
    paint(this.el, t);
    dispatchEvent(new CustomEvent('theme', { detail: name }));
    return true;
  }
  wall(name) {
    $('video', this.el)?.remove();
    this.el.classList.toggle('walled', name !== 'off');
    if (name === 'off') return;
    const video = make('video', { src: `loops/${name}.mp4`, poster: `loops/${name}.jpg`, muted: true, loop: true, playsInline: true });
    this.el.prepend(video);
    if (!still && !this.held) new IntersectionObserver(([seen]) => (seen.isIntersecting && !this.held ? video.play().catch(() => {}) : video.pause())).observe(video);
  }
  hold(on) {
    this.held = on;
    const video = $('video', this.el);
    if (on) this.stop(), video?.pause();
    else if (video) video.play().catch(() => {});
  }
  guess() {
    const now = this.line.text;
    return now ? [...this.past].reverse().find((p) => p.startsWith(now) && p !== now)?.slice(now.length) ?? '' : '';
  }
  show(text, look) {
    this.line.put(text, { ...this.look, ...look });
    this.hint.textContent = this.guess();
    this.move();
  }
  move() {
    const at = this.field.value === this.line.text && document.activeElement === this.field ? this.field.selectionStart : this.line.text.length;
    const step = this.line.box.firstElementChild?.offsetWidth || 0;
    this.caret.style.translate = `${at * step}px 0`;
    this.hint.style.left = `${this.line.text.length * step}px`;
  }
  set(text, look) {
    this.field.value = text;
    this.show(text, look);
  }
  key(e) {
    const more = this.guess(), end = this.field.selectionStart === this.field.value.length;
    if ((e.key === 'Tab' && !e.shiftKey && more) || ((e.key === 'ArrowRight' || e.key === 'End') && more && end)) {
      e.preventDefault();
      return this.set(this.line.text + more);
    }
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      this.at = Math.min(this.past.length, Math.max(0, this.at + (e.key === 'ArrowUp' ? -1 : 1)));
      this.set(this.past[this.at] ?? '', { all: 'wipe' });
    }
  }
  print(text, lines, ms) {
    const block = make('div', { className: 'block' }, make('p', { className: 'cmd-line' }, make('span', { textContent: text }), make('small', { textContent: ms })));
    for (const l of lines) {
      const p = make('p');
      typeof l === 'string' ? (p.innerHTML = l) : (p.textContent = l.text);
      block.append(p);
    }
    this.out.append(block);
    while (this.out.children.length > 12) this.out.firstElementChild.remove();
    this.out.scrollTop = this.out.scrollHeight;
  }
  enter() {
    const text = this.line.text.trim();
    this.set('', { backspace: 'blur' });
    if (!text) return;
    if (this.past.at(-1) !== text) this.past.push(text);
    this.at = this.past.length;
    this.run(text);
  }
  run(text) {
    if (text === 'clear') return this.out.replaceChildren();
    const [name, what, value] = text.split(/\s+/), took = `${20 + Math.floor(Math.random() * 60)}ms`;
    const say = (...lines) => this.print(text, lines, took);
    if (name === 'ffs' && what === 'theme') return this.theme(value) ? say(`theme is now ${value}`) : say({ text: value ? `there is no theme named "${value}"` : THEMES.slice(0, 30).map((t) => t.name).join('  ') + '  and 58 more' });
    if (name === 'ffs' && what === 'typing') {
      if (!FX.TYPING.includes(value)) return say({ text: FX.TYPING.join('  ') });
      this.look.typing = value;
      if (FX.COMPLETION.includes(value)) this.look.all = value;
      if (FX.BACKSPACE.includes(value)) this.look.backspace = value;
      return say(`typing is now ${value}, type something`);
    }
    if (name === 'ffs' && what === 'wallpaper') {
      if (![...WALLS, 'off'].includes(value)) return say({ text: [...WALLS, 'off'].join('  ') });
      this.wall(value);
      return say(value === 'off' ? 'the background is plain' : `${value} plays behind the text`);
    }
    if (name === 'echo') return say({ text: text.slice(5).replace(/^(["'])(.*)\1$/, '$2') });
    if (/^git log/.test(text)) return say(...LOG);
    if (text === './test.sh') return this.print(text, [...TESTS, '', '<b class="a2">5 passed</b> in 0.6s'], '814ms');
    if (name === 'ls') return say('<b class="a4">src</b>  README.md  report.pdf  serve.sh  test.sh');
    if (name === 'ffs' && what === '--version') return say(`ffs ${this.el.dataset.version}`);
    if (name === 'help') return say('ffs theme dracula        <i>one of 88</i>', 'ffs typing neon          <i>one of 16 for typing</i>', 'ffs wallpaper canyon     <i>one of 7 videos, or off</i>', 'ls, git log, ./test.sh, echo, clear');
    say({ text: `${name}: not in this window. It is a small copy of ffs, try help` });
  }
  stop() { this.work++; }
  // Types for the visitor, until they type themselves.
  async play(steps) {
    const mine = ++this.work, wait = (ms) => new Promise((done) => setTimeout(done, still ? 0 : ms));
    for (const text of steps) {
      if (this.line.text) this.set('');
      this.typing = true;
      for (let n = 1; n <= text.length; n++) {
        if (mine !== this.work) return;
        this.set(text.slice(0, n));
        await wait(48 + Math.random() * 45);
      }
      await wait(420);
      if (mine !== this.work) return;
      this.typing = false;
      this.enter();
      await wait(1100);
    }
  }
}

const shell = $('#shell') && new Shell($('#shell'));
if (shell) {
  shell.run('git log --oneline');
  shell.run('./test.sh');
  if (shell.el.dataset.play && !still) setTimeout(() => shell.work || shell.play(shell.el.dataset.play.split('|')), 900);
  for (const b of $$('[data-run]')) b.onclick = () => { shell.el.scrollIntoView({ block: 'center', behavior: still ? 'auto' : 'smooth' }); shell.play([b.dataset.run]); };
}

// All themes, to choose from.
const gallery = $('[data-themes]');
if (gallery) {
  const cards = THEMES.map((t) => {
    const card = make('button', { type: 'button', className: 'theme' });
    card.dataset.name = t.name;
    card.innerHTML = '<span class="mini" aria-hidden="true"><b class="a3">20a54e1</b> serve the map\n<b class="a2">5 passed</b> in 0.6s\n<b class="a4">src</b> <b class="a1">2 failed</b> <b class="a5">main</b>\n<em>&gt;</em> <u></u></span>';
    card.append(make('span', { className: 'name', textContent: t.name }));
    paint($('.mini', card), t);
    card.onclick = () => shell.play([`ffs theme ${t.name}`]);
    return card;
  });
  gallery.append(...cards);
  const find = $('#theme-find'), count = $('#theme-count');
  let kind = 'all';
  const sift = () => {
    let n = 0;
    THEMES.forEach((t, i) => {
      const fits = t.name.includes(find.value.trim().toLowerCase()) && (kind === 'all' || (kind === 'glass' ? t.name.startsWith('glass') : (kind === 'light') === isLight(t)));
      cards[i].hidden = !fits;
      n += fits;
    });
    count.textContent = n ? `${n} ${n === 1 ? 'theme' : 'themes'}` : 'No theme has that in its name';
  };
  find.oninput = sift;
  const kinds = $$('[data-kind]');
  for (const b of kinds) b.onclick = () => {
    kind = b.dataset.kind;
    kinds.forEach((k) => k.setAttribute('aria-pressed', k === b));
    sift();
  };
  const chosen = () => cards.forEach((c) => c.setAttribute('aria-pressed', c.dataset.name === shell.el.dataset.theme));
  addEventListener('theme', chosen);
  const wish = decodeURIComponent(location.hash.slice(1));
  if (theme(wish)) shell.theme(wish);
  chosen();
  sift();
}

// Each effect writes its own name, now and then, or when the mouse is on it.
for (const wall of $$('.wall')) {
  const words = FX.STYLES.map((name) => {
    const box = make('span', { className: 'word' }), letters = make('span');
    box.append(letters);
    wall.append(box);
    const line = FX.line(letters);
    const play = () => {
      if (still) return line.put(name, { all: 'none' });
      const leaves = !FX.TYPING.includes(name) && !FX.COMPLETION.includes(name) && !FX.HISTORY.includes(name);
      // Those that only delete start with the word.
      line.put(leaves ? name : '', { all: 'none', backspace: 'none' });
      line.put(leaves ? '' : name, { all: name, backspace: name, speed: 0.6 });
      if (leaves) setTimeout(() => line.put(name, { all: 'fade' }), 1100);
    };
    line.put(name, { all: 'none' });
    box.onpointerenter = play;
    return play;
  });
  // Each arrives once. After that they wait for the mouse.
  const once = new IntersectionObserver(([seen]) => {
    if (seen.isIntersecting) once.disconnect(), words.forEach((play, i) => setTimeout(play, i * 60));
  }, { threshold: 0.3 });
  if (!still) once.observe(wall);
}

// One letter, as the drawings it is made of.
function strip(row, style, char, count, leaves = false) {
  $$('.frame', row).forEach((f) => f.remove());
  for (let i = 0; i < count; i++) {
    const cell = make('div', { className: 'frame' });
    row.append(cell);
    for (const [name, at] of i ? [['was', i - 1], ['', i]] : [['', 0]]) {
      const el = make('span', { className: name, textContent: char });
      cell.append(el);
      // The first and the last drawing are close to the ends, so none is an empty sheet.
      const t = 0.06 + (at / (count - 1)) * (leaves ? 0.86 : 0.94), size = parseFloat(getComputedStyle(el).fontSize);
      FX.draw({ el, char, w: el.offsetWidth, h: el.offsetHeight, scale: size / 26 }, { ...FX.motion(style, leaves, 0, 1, t, 7 + at, 0.55), flash: 0 });
      if (name) el.style.opacity *= 0.45;
      if (style === 'particles' && name) el.remove(), $$('.dust', cell).forEach((d) => d.remove());
    }
  }
}

// The face in all themes, in one ink. The one that is pointed at has its own colors.
const coats = $('.coats');
if (coats) {
  const name = $('.coat-name');
  const shade = (c) => mix('#2b6777', '#ffffff', Math.min(1, bright(c) ** 0.5));
  const all = THEMES.map((t) => {
    const a = make('a', { href: `themes.html#${t.name}`, ariaLabel: `Theme ${t.name}` });
    [t.bg, t.ansi[4], t.ansi[5], t.accent].forEach((c, i) => (a.style.setProperty(`--c${i}`, c), a.style.setProperty(`--m${i}`, shade(c))));
    a.innerHTML = '<svg viewBox="0 0 64 64" aria-hidden="true"><rect x="1" y="1" width="62" height="62" rx="15"/><path class="eye" d="M16 12H24V28H16Z"/><path class="wink" d="M40 20H52V28H40Z"/><path class="wide" d="M40 12H48V28H40Z"/><path class="smile" d="M12 36H20A12 9 0 0 0 44 36H52A20 17 0 0 1 12 36Z"/></svg>';
    a.onpointerenter = a.onfocus = () => (name.textContent = `ffs theme ${t.name}`);
    return a;
  });
  coats.append(...all);
}

// The teletype. What is typed, on its keys or on real ones, is printed on its paper.
const tty = $('.teletype');
if (tty) {
  const field = $('input', tty), box = $('.typed', tty), carriage = $('.carriage', tty), WIDE = 24;
  const keys = new Map($$('.key', tty).map((k) => [k.dataset.key, k]));
  let row = make('p');
  box.append(row);
  const place = () => (carriage.style.translate = `${272 + (row.textContent.length / WIDE) * 352}px 0`);
  const type = (c) => {
    c = c === "'" ? '’' : c.toUpperCase();
    const key = keys.get(c);
    if (c !== '\n' && !key) return;
    key?.animate([{ transform: 'translateY(5px)' }, { transform: 'none' }], 220);
    key?.classList.add('down');
    setTimeout(() => key?.classList.remove('down'), 220);
    if (c !== '\n') row.append(make('span', { textContent: c }));
    if (c === '\n' || row.textContent.length >= WIDE) box.append(row = make('p'));
    while (box.children.length > 5) box.firstElementChild.remove();
    place();
  };
  place();
  let mine = false;
  const own = () => { if (!mine) mine = true, box.replaceChildren(row = make('p')), place(); };
  field.oninput = () => { own(); [...field.value].forEach(type); field.value = ''; };
  field.onkeydown = (e) => { if (e.key === 'Enter') own(), type('\n'); };
  tty.onclick = (e) => { const key = e.target.closest('.key'); if (key) own(), type(key.dataset.key === '’' ? "'" : key.dataset.key); field.focus({ preventScroll: true }); };
  const demo = async () => {
    for (const c of "hello.\nfor fun's sake") {
      if (mine) return;
      type(c);
      await new Promise((done) => setTimeout(done, still ? 0 : 130));
    }
  };
  const seen = new IntersectionObserver(([s]) => { if (s.isIntersecting) seen.disconnect(), setTimeout(demo, still ? 0 : 1500); }, { threshold: 0.4 });
  seen.observe(tty);
}

// The effects, one moment at a time.
const lab = $('.lab');
if (lab) {
  const MOMENTS = {
    typing: [FX.TYPING, 'for fun\'s sake'],
    backspace: [FX.BACKSPACE, 'git push --force'],
    completion: [FX.COMPLETION, 'cd Documents'],
    history: [FX.HISTORY, 'cargo test --all'],
  };
  const field = $('input[type=text]', lab), line = FX.line($('.lab-letters', lab)), list = $('.styles', lab), command = $('.lab-command code', lab), speed = $('input[type=range]', lab);
  const look = { typing: 'glitch', backspace: 'dissolve', completion: 'scramble', history: 'wipe' };
  let moment = 'typing', turn = 0;
  const put = (text, all) => line.put(text, { typing: look.typing, backspace: look.backspace, all: all ?? look.completion, speed: +speed.value });
  const show = (text, all) => ((field.value = text), put(text, all));
  const wait = (ms) => new Promise((done) => setTimeout(done, ms / speed.value));
  async function play() {
    const mine = ++turn, sample = MOMENTS[moment][1];
    if (moment === 'typing') {
      show('', undefined);
      await wait(350);
      for (let n = 1; n <= sample.length && mine === turn; n++) show(sample.slice(0, n)), await wait(90);
    } else if (moment === 'backspace') {
      show(sample, 'none');
      await wait(700);
      if (mine === turn) show('git ');
      await wait(900);
      if (mine === turn) show(sample, 'none');
    } else {
      show(moment === 'completion' ? 'cd Do' : '', 'none');
      await wait(700);
      if (mine === turn) show(sample, look[moment]);
    }
  }
  const pick = (style, go = true) => {
    look[moment] = style;
    $$('button', list).forEach((b) => b.setAttribute('aria-pressed', b.textContent === style));
    command.textContent = `ffs ${moment} ${style}`;
    strip($('.frame-row', lab), style, moment === 'backspace' ? 'x' : 'f', 12, moment === 'backspace');
    if (go) play();
  };
  const enter = (name, go) => {
    moment = name;
    $$('[data-moment]', lab).forEach((b) => b.setAttribute('aria-pressed', b.dataset.moment === name));
    list.replaceChildren(...MOMENTS[name][0].map((s) => make('button', { type: 'button', textContent: s, onclick: () => pick(s) })));
    pick(look[name], go);
  };
  $$('[data-moment]', lab).forEach((b) => (b.onclick = () => enter(b.dataset.moment, true)));
  $('.again', lab).onclick = play;
  speed.oninput = () => ($('output', lab).textContent = `${speed.value}×`);
  speed.onchange = play;
  field.oninput = () => { turn++; put(field.value); };
  document.fonts.ready.then(() => enter('typing', true));
}

// Two terminals with one shell.
const desks = $('.desks');
if (desks) {
  const NOTES = ['# Notes', 'ffs stands for "for fun\'s sake".'];
  const answers = { ls: ['notes.md  report.pdf  src'], 'git log': ['5911b58 a release no longer waits for the Mac', '1016ff9 pins in the font of the terminal'], 'cat notes.md': NOTES, help: ['ls, git log, cat notes.md, clear'] };
  const outs = $$('.out', desks), status = $('.desks-status'), sides = $$('.term', desks);
  const lines = sides.map((s) => FX.line($('.term-letters', s))), fields = sides.map((s) => $('input', s));
  const print = (text, by) => outs.forEach((out) => {
    out.append(make('p', { className: by ? 'ran' : '' }, ...(by ? [make('small', { textContent: by })] : []), by ? `> ${text}` : text));
    out.scrollTop = out.scrollHeight;
  });
  const both = (text) => (fields.forEach((f) => (f.value = text)), lines.forEach((l) => l.put(text)));
  const run = (text, by) => {
    if (text === 'clear') return outs.forEach((out) => out.replaceChildren());
    print(text, by);
    (answers[text] ?? [`${text.split(' ')[0]}: not in this demo, try help`]).forEach((l) => print(l));
  };
  sides.forEach((side, i) => {
    // One shell has one line to type in.
    fields[i].oninput = () => both(fields[i].value);
    $('form', side).onsubmit = (e) => {
      e.preventDefault();
      const text = fields[i].value.trim();
      both('');
      if (text) run(text, i ? 'Maya' : 'you');
    };
  });
  run('ls', 'you');
  run('git log', 'Maya');
  const files = $('.files', desks);
  files.onclick = () => {
    const on = files.getAttribute('aria-pressed') !== 'true';
    files.setAttribute('aria-pressed', on);
    $('span', files).textContent = on ? 'Files on' : 'Files off';
    status.textContent = on ? "Maya's laptop can open files now." : "Maya's laptop can no longer open files. The shared shell goes on.";
  };
  $('.get-file', desks).onclick = () => (status.textContent = files.getAttribute('aria-pressed') === 'true' ? "notes.md is on Maya's laptop." : 'This device may not open files. Turn on the switch in the middle first.');
}
