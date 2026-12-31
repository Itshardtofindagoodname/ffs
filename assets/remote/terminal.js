// A session on the phone. ffs keeps the real terminal, this one shows what it is told.

import { Terminal } from '/xterm.mjs';
import { Unicode11Addon } from '/addon-unicode11.mjs';
import { app, close, h, icon, lost, open, openAddress, openFile, pasted, short, toast, tool } from '/app.js';

const COLORS = {
  light: ['#1f1e1c', '#b23428', '#3c6e2f', '#835c0c', '#325c9c', '#8a3d80', '#226769', '#6a675f'],
  dark: ['#3a3936', '#e87b6f', '#93c583', '#e0b863', '#8cafdd', '#cc9bc6', '#88c2bd', '#c9c5bc'],
};
const NAMES = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'];
const dark = matchMedia('(prefers-color-scheme: dark)');

function theme() {
  const colors = dark.matches
    ? { background: '#1b1b1a', foreground: '#e6e3dc', cursor: '#f2efe8', cursorAccent: '#1b1b1a', selectionBackground: '#403e3a' }
    : { background: '#f8f7f4', foreground: '#1f1e1c', cursor: '#1f1e1c', cursorAccent: '#f8f7f4', selectionBackground: '#d9d6cd' };
  COLORS[dark.matches ? 'dark' : 'light'].forEach((color, i) => {
    colors[NAMES[i]] = color;
    colors['bright' + NAMES[i][0].toUpperCase() + NAMES[i].slice(1)] = color;
  });
  return colors;
}

const control = (c) => {
  const code = c.toUpperCase().charCodeAt(0);
  if (code >= 64 && code < 96) return String.fromCharCode(code - 64);
  return { ' ': '\0', '?': '\x7f', '/': '\x1f', '-': '\x1f' }[c] ?? c;
};

let shown;
export function retitle(sessions) {
  const now = sessions.find((one) => one.id === shown?.id);
  if (now) shown.retitle(now);
}

export function openTerminal({ id, name, folder }) {
  // One at a time: each of them sets the size of its session.
  if (shown) shown.leave();
  const place = h('div', { class: 'console' });
  const keys = h('div', { class: 'keys' });
  const title = h('b', { class: 'cut' }, name);
  const under = h('span', { class: 'cut small dim', style: 'display:block' }, short(folder));
  const fit = h('button', { class: 'fit', hidden: true, onclick: () => refit() });
  const screen = h('div', { class: 'screen' },
    h('div', { class: 'bar' }, tool('back', 'Back to all sessions', () => close()), h('span', { class: 'grow' }, title, under), fit),
    place, keys);

  const term = new Terminal({
    allowProposedApi: true, theme: theme(), fontFamily: 'Mono, Boxes, Signs, Symbols, monospace', fontWeightBold: '600',
    fontSize: Number(localStorage.size) || 13, lineHeight: 1.15, scrollback: 10000, cursorBlink: false,
    minimumContrastRatio: 1, screenReaderMode: false,
  });
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = '11';

  let socket;
  let gone = false;
  let ended = false;
  let retry;
  const send = (what) => socket?.readyState === 1 && socket.send(what);
  const say = (what) => send(JSON.stringify(what));
  const bytes = new TextEncoder();

  // What the user does. xterm.js also answers questions of programs, but ffs has done that already.
  let byUser = false;
  let ctrl = false;
  term._core.coreService.onUserInput(() => (byUser = true));
  term.onData((data) => {
    if (!byUser) return;
    byUser = false;
    if (ctrl && data.length === 1) {
      data = control(data);
      press(false);
    }
    typed(data);
  });
  term.onBinary((data) => send(Uint8Array.from(data, (c) => c.charCodeAt(0))));
  function typed(data) {
    if (socket?.readyState !== 1) return ended || lost(true);
    follow = true;
    send(bytes.encode(data));
  }

  // The size. A window at the computer keeps its own, and this shows a part of it, unless the user wants it to fit.
  // Programs cut what they print to the size they find, so a smaller one loses text for good, on both screens.
  let whole = true;
  let fitted = false;
  let wanted = [0, 0];
  const cell = () => term._core._renderService.dimensions.css.cell;
  function room() {
    const { width, height } = cell();
    if (!width || !place.clientWidth) return;
    return [Math.max(20, Math.floor((place.clientWidth - 12) / width)), Math.max(4, Math.floor((place.clientHeight - 4) / height))];
  }
  function claim() {
    const now = room();
    if (!now) return;
    wanted = now;
    say({ size: now, fit: fitted });
    check();
  }
  let settles;
  // After a moment, the first picture may be from before our size got there.
  function check() {
    clearTimeout(settles);
    settles = setTimeout(() => {
      const now = room();
      if (!now) return;
      // Someone typed at the computer and has its size back.
      if (term.cols > wanted[0] || term.rows > wanted[1]) fitted = false;
      whole = term.cols <= now[0] && term.rows <= now[1];
      fit.hidden = whole && !fitted;
      fit.textContent = whole ? 'Full size' : 'Fit to phone';
    }, 700);
  }
  function refit() {
    fitted = !(fitted && whole);
    follow = true;
    if (fitted) return claim();
    say({ left: true });
    check();
  }
  const watch = new ResizeObserver(() => {
    clearTimeout(settles);
    settles = setTimeout(() => {
      whole ? claim() : check();
      reveal();
    }, 130);
  });

  // The cursor stays in sight, until a finger moves away from it.
  let follow = true;
  function spot() {
    const { width, height } = cell();
    const { cursorX, cursorY } = term.buffer.active;
    return { x: cursorX * width, y: cursorY * height, width, height };
  }
  function reveal() {
    if (!follow || touch) return;
    const { x, y, width, height } = spot();
    if (x < place.scrollLeft || x + 3 * width > place.scrollLeft + place.clientWidth - 12)
      place.scrollLeft = Math.max(0, x - place.clientWidth * 0.7);
    // With what programs show below their input.
    place.scrollTop = Math.max(0, y + 5 * height - place.clientHeight);
  }
  term.onRender(reveal);

  function connect() {
    clearTimeout(retry);
    if (gone || ended || document.hidden || socket?.readyState < 2) return;
    const link = new WebSocket(`ws://${location.host}/api/terminal/${id}`);
    socket = link;
    link.binaryType = 'arraybuffer';
    let seen = 0;
    link.onopen = () => {
      lost(false);
      claim();
    };
    link.onmessage = ({ data }) => {
      if (typeof data === 'string') return told(JSON.parse(data));
      const all = new Uint8Array(data);
      const head = all[0] === 1 ? 5 : 1;
      if (all[0] === 1) {
        // Everything anew, in the size it has at the computer.
        const [cols, rows] = [all[1] * 256 + all[2], all[3] * 256 + all[4]];
        // After what is still waiting to be written.
        term.write('', () => {
          if (gone) return;
          term.reset();
          term.resize(cols, rows);
          // At once, or the next change of the layout would claim the size again.
          whole = cols <= wanted[0] && rows <= wanted[1];
        });
        check();
      }
      term.write(all.subarray(head), () => {
        seen += all.length - head;
        if (link.readyState === 1) link.send(JSON.stringify({ seen }));
      });
    };
    link.onclose = () => {
      if (socket !== link || gone || ended) return;
      if (!document.hidden) lost(true);
      retry = setTimeout(connect, 1200);
    };
  }

  function told(what) {
    if (what.closed) {
      ended = true;
      toast('This session has ended.');
      if (shown === self) close();
    }
    if (what.show) offer(what.show);
  }

  let offered;
  function offer(what) {
    offered?.remove();
    const go = () => { offered.remove(); what.url ? openAddress(what.url) : openFile(what); };
    offered = h('div', { class: 'chip offer' }, icon(what.url ? 'globe' : what.folder ? 'folder' : what.kind),
      h('span', { class: 'grow cut' }, what.name || what.url),
      h('button', { onclick: go }, 'Open'), tool('close', 'Dismiss', () => offered.remove()));
    screen.append(offered);
  }

  // Keys
  const arrow = (letter) => () => term.input(ctrl ? (press(false), `\x1b[1;5${letter}`) : term.modes.applicationCursorKeysMode ? `\x1bO${letter}` : `\x1b[${letter}`);
  const paste = async () => { const text = await pasted(); if (text) term.paste(text); };
  const KEYS = [
    ['Esc', () => term.input('\x1b')], ['Tab', () => term.input('\t')], ['Ctrl', () => press(!ctrl)],
    ['up', arrow('A'), 'Up'], ['down', arrow('B'), 'Down'], ['left', arrow('D'), 'Left'], ['right', arrow('C'), 'Right'],
    ['enter', () => term.input('\r'), 'Enter'], ['paste', paste, 'Paste'],
    ['^C', () => term.input('\x03'), 'Control C'], ['⇧Tab', () => term.input('\x1b[Z'), 'Shift Tab'],
  ];
  const REPEAT = ['up', 'down', 'left', 'right'];
  for (const [face, act, label] of KEYS) {
    const key = h('button', { 'aria-label': label || face }, label && /^[a-z]+$/.test(face) ? icon(face) : face);
    if (face === 'Ctrl') key.setAttribute('aria-pressed', 'false');
    let again;
    const up = () => { clearTimeout(again); key.classList.remove('down'); };
    const repeat = () => { act(); again = setTimeout(repeat, 60); };
    key.addEventListener('pointerdown', () => {
      key.classList.add('down');
      if (REPEAT.includes(face)) again = setTimeout(repeat, 380);
    });
    ['pointerup', 'pointercancel', 'pointerleave'].forEach((name) => key.addEventListener(name, up));
    // The keyboard of the phone stays as it is.
    key.addEventListener('mousedown', (e) => e.preventDefault());
    key.addEventListener('click', () => { app({ do: 'buzz' }); act(); });
    keys.append(key);
  }
  function press(on) {
    ctrl = on;
    keys.children[2].setAttribute('aria-pressed', on);
  }

  // Fingers: one scrolls or, after a moment, selects. Two change the size of the text.
  let touch;
  let coasting;
  const at = ({ clientX, clientY }) => {
    const box = term.element.querySelector('.xterm-screen').getBoundingClientRect();
    const { width, height } = cell();
    const clamp = (value, most) => Math.min(most - 1, Math.max(0, Math.floor(value)));
    return clamp((clientY - box.top) / height, term.rows) * term.cols + clamp((clientX - box.left) / width, term.cols);
  };
  const select = (from, to) => {
    const first = Math.min(from, to) + term.buffer.active.viewportY * term.cols;
    term.select(first % term.cols, Math.floor(first / term.cols), Math.abs(from - to) + 1);
  };
  function selectWord(spot) {
    const line = term.buffer.active.getLine(term.buffer.active.viewportY + Math.floor(spot / term.cols));
    const word = (column) => line?.getCell(column) && !/^[\s"'`()[\]{}<>|]?$/.test(line.getCell(column).getChars());
    let [from, to] = [spot % term.cols, spot % term.cols];
    while (from > 0 && word(from) && word(from - 1)) from--;
    while (to < term.cols - 1 && word(to) && word(to + 1)) to++;
    const start = spot - (spot % term.cols);
    touch.anchor = [start + from, start + to];
    select(...touch.anchor);
    app({ do: 'buzz' });
  }
  const copy = h('div', { class: 'chip', hidden: true },
    h('button', { onclick: () => { app({ do: 'copy', text: term.getSelection() }); toast('Copied'); term.clearSelection(); } }, 'Copy'),
    h('button', { onclick: () => { term.clearSelection(); paste(); } }, 'Paste'),
    h('button', { onclick: () => { term.selectAll(); copy.hidden = false; } }, 'Select all'));
  term.onSelectionChange(() => term.hasSelection() || (copy.hidden = true));

  let rest = 0;
  function scroll(pixels, { clientX, clientY }) {
    // First what of the screen is hidden, then the lines before it.
    const { type, viewportY, baseY } = term.buffer.active;
    const before = place.scrollTop;
    if (pixels < 0 || type === 'alternate' || viewportY === baseY) place.scrollTop += pixels;
    pixels -= place.scrollTop - before;
    rest += pixels / cell().height;
    const lines = Math.trunc(rest);
    rest -= lines;
    if (!lines) return;
    if (term.buffer.active.type === 'normal' && term.modes.mouseTrackingMode === 'none') return term.scrollLines(lines);
    // Programs with the whole screen scroll by themselves.
    const target = term.element.querySelector('.xterm-screen');
    for (let i = 0; i < Math.min(8, Math.abs(lines)); i++)
      target.dispatchEvent(new WheelEvent('wheel', { deltaY: Math.sign(lines), deltaMode: 1, clientX, clientY, bubbles: true, cancelable: true }));
  }
  const apart = ([a, b]) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
  place.addEventListener('touchstart', (e) => {
    e.preventDefault();
    e.stopPropagation();
    cancelAnimationFrame(coasting);
    clearTimeout(touch?.hold);
    if (e.touches.length === 2) return (touch = { far: apart(e.touches), size: term.options.fontSize });
    const { clientX, clientY } = e.touches[0];
    touch = { x: clientX, y: clientY, from: [clientX, clientY], speed: 0, time: e.timeStamp, side: place.scrollLeft };
    touch.hold = setTimeout(() => selectWord(at(touch.last || { clientX, clientY })), 420);
  }, { capture: true, passive: false });
  place.addEventListener('touchmove', (e) => {
    e.preventDefault();
    if (!touch) return;
    if (touch.far) {
      if (e.touches.length < 2) return;
      // As small as it takes to see the whole width.
      const all = (term.options.fontSize * (place.clientWidth - 12)) / (term.cols * cell().width);
      const least = Math.max(3, Math.min(7, Math.floor(all * 2) / 2));
      const size = Math.round(Math.min(26, Math.max(least, (touch.size * apart(e.touches)) / touch.far)) * 2) / 2;
      if (size !== term.options.fontSize) term.options.fontSize = size;
      if (size >= 7) localStorage.size = size;
      return;
    }
    const finger = e.touches[0];
    if (touch.anchor) {
      const spot = at(finger);
      const [from, to] = touch.anchor;
      return spot < from ? select(spot, to) : select(from, Math.max(to, spot));
    }
    if (!touch.moved && Math.hypot(finger.clientX - touch.from[0], finger.clientY - touch.from[1]) < 9) return;
    clearTimeout(touch.hold);
    touch.moved = true;
    const by = touch.y - finger.clientY;
    const passed = Math.max(1, e.timeStamp - touch.time);
    touch.speed = 0.7 * (by / passed) + 0.3 * touch.speed;
    Object.assign(touch, { y: finger.clientY, time: e.timeStamp });
    // Wider than the phone while it has the size of the computer.
    place.scrollLeft = touch.side + touch.from[0] - finger.clientX;
    scroll(by, finger);
  }, { capture: true, passive: false });
  place.addEventListener('touchend', (e) => {
    e.preventDefault();
    clearTimeout(touch?.hold);
    if (!touch) return;
    const { far, anchor, moved, time, from } = touch;
    let { speed } = touch;
    if (far) {
      if (e.touches.length) return;
      touch = null;
      // Larger text shows less of the same lines. Only a wider one may change them.
      whole = room()?.[0] >= term.cols;
      whole ? claim() : check();
      return reveal();
    }
    touch = null;
    if (anchor) return void (copy.hidden = false);
    if (moved) {
      const { x, y } = spot();
      follow = x >= place.scrollLeft && x < place.scrollLeft + place.clientWidth && y >= place.scrollTop && y < place.scrollTop + place.clientHeight;
      if (e.timeStamp - time > 60) return;
      let last = performance.now();
      const coast = (now) => {
        scroll(speed * (now - last), { clientX: from[0], clientY: from[1] });
        speed *= Math.exp(-(now - last) / 300);
        last = now;
        if (Math.abs(speed) > 0.03) coasting = requestAnimationFrame(coast);
      };
      coasting = requestAnimationFrame(coast);
      return;
    }
    if (term.hasSelection()) return term.clearSelection();
    follow = true;
    app({ do: 'typing', on: true, keyboard: true });
    term.focus();
  }, { capture: true, passive: false });

  // Text from the keyboard of the phone, which the app sends here directly.
  window.type = (text) => {
    if (ctrl && text.length === 1) return term.input(text);
    term.input(text.replace(/\n/g, '\r'));
  };

  const recolor = () => (term.options.theme = theme());
  const visible = () => {
    if (!document.hidden) return connect();
    say({ left: true });
    socket?.close();
  };
  const alive = setInterval(() => say({}), 8000);
  const self = {
    id,
    retitle(now) {
      title.textContent = now.name;
      under.textContent = short(now.folder);
    },
    leave() {
      if (gone) return;
      gone = true;
      clearInterval(alive);
      clearTimeout(retry);
      clearTimeout(settles);
      watch.disconnect();
      dark.removeEventListener('change', recolor);
      document.removeEventListener('visibilitychange', visible);
      app({ do: 'typing', on: false });
      window.type = undefined;
      say({ left: true });
      socket?.close();
      term.dispose();
      shown = undefined;
    },
  };
  shown = self;
  open(screen, self.leave);
  screen.append(copy);
  dark.addEventListener('change', recolor);
  document.addEventListener('visibilitychange', visible);
  // Its letters are measured, so the font has to be there.
  Promise.all(['400 13px Mono', '600 13px Mono', '13px Symbols', '13px Boxes', '13px Signs'].map((font) => document.fonts.load(font, '│W⏵\ue0b0'))).finally(() => {
    if (gone) return;
    term.open(place);
    term.textarea.setAttribute('autocomplete', 'off');
    watch.observe(place);
    // The keyboard waits for a tap, many only want to watch.
    connect();
  });
}
