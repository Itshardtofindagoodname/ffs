// Sessions, files and pages of a computer with ffs. Names, contents and output are from anywhere, so they only ever
// become text here. The one exception is Markdown, which ffs has turned into harmless HTML.

import { openTerminal, retitle } from '/terminal.js';

export const $ = (id) => document.getElementById(id);

/// An element. What is in it is text, unless it is an element too.
export function h(tag, about = {}, ...inside) {
  const made = document.createElement(tag);
  for (const [name, value] of Object.entries(about)) {
    if (name.startsWith('on')) made.addEventListener(name.slice(2), value);
    else if (name === 'class') made.className = value;
    else if (value !== undefined && value !== false) made.setAttribute(name, value === true ? '' : value);
  }
  made.append(...inside.flat().filter((one) => one !== undefined && one !== null && one !== false));
  return made;
}

export function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('class', 'i');
  svg.setAttribute('aria-hidden', 'true');
  const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  use.setAttribute('href', `#${name}`);
  svg.append(use);
  return svg;
}

export const tool = (name, label, onclick) => h('button', { class: 'tool', 'aria-label': label, onclick }, icon(name));

let toastEnds;
export function toast(text) {
  $('toast').textContent = text;
  $('toast').hidden = false;
  clearTimeout(toastEnds);
  toastEnds = setTimeout(() => ($('toast').hidden = true), 3200);
}

// The app around this page. Without it, in a browser, some things do nothing.
export const app = (what) => window.ffs?.postMessage(JSON.stringify(what));
const waiting = {};
window.ffs?.addEventListener('message', ({ data }) => {
  const said = JSON.parse(data);
  if (said.ports) (ports = said.ports), tab === 'localhost' && show('localhost');
  if (said.toast) toast(said.toast);
  if (said.pasted !== undefined) waiting.paste?.(said.pasted);
});
export const pasted = () => new Promise((done) => ((waiting.paste = done), app({ do: 'paste' })));

// The computer
export const lost = (yes) => ($('lost').hidden = !yes);
export async function ask(path, body) {
  const how = body && { method: 'POST', body: JSON.stringify(body) };
  let answer;
  try {
    answer = await fetch(path, { signal: AbortSignal.timeout(15000), ...how });
  } catch {
    lost(true);
    throw new Error('The computer does not answer.');
  }
  lost(false);
  const said = await answer.json().catch(() => ({ error: 'The computer did not understand this.' }));
  if (!answer.ok) throw new Error(said.error);
  return said;
}

const query = (path) => encodeURIComponent(path);
const nameOf = (path) => path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
let home = '';
export const short = (path) => (path && home && path.startsWith(home) ? '~' + path.slice(home.length) : path || '');

// Screens above the pages. The button of the phone goes back through them.
const screens = [];
export function open(element, onclose) {
  document.activeElement?.blur();
  screens.push({ element, onclose });
  $('over').append(element);
}
export function close() {
  const last = screens.pop();
  last?.element.remove();
  last?.onclose?.();
  return !!last;
}
window.back = () => {
  if (close()) return true;
  if (tab === 'files' && folder) return showFolder(parent ?? ''), true;
  if (tab !== 'sessions') return show('sessions'), true;
  return false;
};

function sheet(title, ...inside) {
  const paper = h('div', { class: 'sheet', role: 'dialog', 'aria-label': title }, h('h1', {}, title), ...inside);
  const shade = h('div', { class: 'shade', onclick: (e) => e.target === shade && close() }, paper);
  open(shade);
}

// Tabs
const TABS = { sessions: ['terminal', 'Sessions'], files: ['folder', 'Files'], localhost: ['globe', 'Localhost'] };
let tab = '';
let known = { pins: [], name: '' };
// An ffs from before 3.1 does not say, and always gives them.
const files = () => known.files !== false;

function show(name) {
  const fresh = tab !== name;
  tab = name;
  $('tabs').replaceChildren(...Object.entries(TABS).filter(([id]) => id !== 'files' || files()).map(([id, [image, label]]) =>
    h('button', { 'aria-current': id === tab && 'page', onclick: () => show(id) }, icon(image), label)));
  if (name === 'sessions') drawSessions();
  if (name === 'files') showFolder(folder, !fresh);
  if (name === 'localhost') drawLocalhost();
  if (fresh) $('page').scrollTop = 0;
}

const computer = () =>
  h('div', {}, h('button', { class: 'computer', 'aria-label': 'My computers', onclick: () => app({ do: 'leave' }) },
    icon('back'), h('span', { class: 'cut' }, known.name || 'Computers')));

// Sessions
let drawn = '';
function drawSessions() {
  drawn = JSON.stringify(known);
  const cards = (known.sessions || []).map((one) =>
    h('button', { class: `card session ${one.alert ? 'alert' : one.running ? 'busy' : ''}`, onclick: () => openTerminal(one) },
      h('span', { class: 'badge' }, icon('terminal'), (one.alert || one.running) && h('i')),
      h('span', { class: 'grow' },
        h('b', { class: 'cut' }, one.name),
        h('span', { class: 'cut small dim', style: 'display:block' }, short(one.folder) || one.shell, one.branch && `  ·  ${one.branch}`),
        one.running && h('span', { class: 'cut mono', style: 'display:block' }, one.running)),
      h('span', { class: 'small dim' }, one.alert ? 'Wants you' : one.running ? 'Running' : 'Idle')));
  $('page').replaceChildren(
    computer(),
    h('div', { class: 'head' }, h('h1', { class: 'grow' }, 'Sessions'), tool('add', 'New session', newSession)),
    h('div', {}, cards.length ? cards : !known.sessions ? h('div', { class: 'empty' }, h('i', { class: 'spin', style: 'display:inline-block' })) : h('div', { class: 'empty' }, icon('terminal'), h('b', {}, 'No session is open'),
      'Start one in any folder of your computer.')),
    h('button', { class: 'main quiet wide', onclick: newSession }, icon('add'), 'New session'));
}

async function refresh() {
  if (document.hidden) return;
  try {
    const before = files();
    known = await ask('/api/sessions');
    home = known.home || '';
    if (before !== files()) show(tab === 'files' ? 'sessions' : tab);
    retitle(known.sessions);
    if (tab === 'sessions' && drawn !== JSON.stringify(known)) drawSessions();
  } catch { /* `lost` says it, and the next round tries again */ }
}

async function start(folder, name = nameOf(folder), pin) {
  try {
    const { id } = await ask('/api/open', { folder, pin });
    while (close());
    openTerminal({ id, name, folder });
    refresh();
  } catch (e) {
    toast(e.message);
  }
}

const COLORS = ['blue', 'yellow', 'purple', 'green', 'cyan', 'red'];
function newSession() {
  const recent = [...new Set((known.sessions || []).map((one) => one.folder).filter(Boolean))].filter((f) => !known.pins.some((pin) => pin.key === f));
  if (home && !recent.includes(home)) recent.push(home);
  const letter = (name) => (name.match(/[\p{L}\p{N}]/u)?.[0] || '/').toUpperCase();
  sheet('New session',
    known.pins.length > 0 && [h('h2', {}, 'Pinned'), h('div', { class: 'pins' }, known.pins.map(({ folder: path, icon: sign, name, key }, i) =>
      h('button', { class: 'card pin choice', onclick: () => start(path, name, key) },
        sign ? h('b', { class: 'sign' }, sign) : h('b', { style: `color:var(--${COLORS[i % 6]})` }, letter(name)), h('span', { class: 'cut', style: 'display:block' }, name))))],
    h('h2', {}, 'Folders'),
    h('div', { class: 'card list' },
      recent.slice(0, 5).map((path) => row('folder', nameOf(path), short(path), () => start(path), 'folder')),
      files() && row('next', 'Browse for a folder', 'Then choose New session there', () => { close(); show('files'); })));
}

const row = (image, name, about, onclick, look = '') =>
  h('button', { class: `row ${look}`, onclick }, icon(image),
    h('span', { class: 'grow' }, h('b', { class: 'cut' }, name), about && h('span', { class: 'cut small dim', style: 'display:block' }, about)));

// Files
let folder = '';
let parent;
const size = (bytes) => {
  const step = bytes < 1000 ? 0 : Math.min(4, Math.floor(Math.log(bytes) / Math.log(1000)));
  return `${(bytes / 1000 ** step).toFixed(step && bytes / 1000 ** step < 10 ? 1 : 0)} ${['bytes', 'KB', 'MB', 'GB', 'TB'][step]}`;
};
const when = (seconds) => new Date(seconds * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });

async function showFolder(path, stay) {
  let found;
  try {
    found = await ask(`/api/files?path=${query(path)}`);
  } catch (e) {
    return toast(e.message);
  }
  if (tab !== 'files') return;
  ({ path: folder, parent } = found);
  // Every folder on the way, each a button.
  const crumbs = [h('button', { onclick: () => showFolder('') }, 'Computer')];
  const parts = folder.match(/^[\\/]|[^\\/]+[\\/]?/g) || [];
  parts.forEach((part, i) => {
    const to = parts.slice(0, i + 1).join('');
    crumbs.push(h('button', { onclick: () => showFolder(to) }, part.replace(/(.)[\\/]$/, '$1')));
  });
  const entries = found.entries.map((one) =>
    one.folder
      ? row('folder', one.name, '', () => showFolder(one.path), 'folder')
      : row(one.kind, one.name, [size(one.size), one.changed && when(one.changed)].filter(Boolean).join('  ·  '), () => openFile(one)));
  const trail = h('div', { class: 'crumbs' }, crumbs);
  $('page').replaceChildren(
    computer(),
    h('div', { class: 'head' }, h('h1', { class: 'grow cut' }, folder ? nameOf(folder) : 'Files'),
      folder && h('button', { class: 'main quiet', onclick: () => start(folder) }, icon('terminal'), 'New session')),
    trail,
    entries.length ? h('div', { class: 'card list' }, entries) : h('div', { class: 'empty' }, icon('folder'), h('b', {}, 'Nothing in here')),
    found.more ? h('p', { class: 'note' }, `${found.more} more are not shown.`) : '');
  trail.scrollLeft = trail.scrollWidth;
  if (!stay) $('page').scrollTop = 0;
}

/// A file on a screen of its own.
export async function openFile({ path, name = nameOf(path), kind, line, folder: isFolder }) {
  if (isFolder) {
    while (close());
    folder = path;
    return show('files');
  }
  if (kind === 'other') {
    toast(`Getting ${name}`);
    return app({ do: 'open', path, name });
  }
  const body = h('div', { class: 'body' });
  const screen = h('div', { class: 'screen' },
    h('div', { class: 'bar' }, tool('back', 'Back', () => close()),
      h('span', { class: 'grow' }, h('b', { class: 'cut' }, name)),
      tool('out', 'Open with another app', () => { toast(`Getting ${name}`); app({ do: 'open', path, name }); })),
    body);
  const ends = [];
  open(screen, () => ends.forEach((end) => end()));
  const source = `/api/file?path=${query(path)}`;
  const failed = (text) => body.replaceChildren(h('div', { class: 'empty' }, icon('other'), h('b', {}, 'This cannot be shown'), text));
  try {
    if (kind === 'image') {
      const image = h('img', { src: source, alt: name, onerror: () => failed('The phone does not know this kind of picture.') });
      const around = h('div', {}, image);
      body.classList.add('zoom', 'photo');
      body.append(around);
      await image.decode().catch(() => {});
      const fit = () => Math.min(body.clientWidth, (body.clientHeight * image.naturalWidth) / (image.naturalHeight || 1), Math.max(image.naturalWidth, 240));
      ends.push(zoomable(body, around, fit));
    } else if (kind === 'pdf') {
      await showPdf(body, source, ends);
    } else if (kind === 'video' || kind === 'audio') {
      const player = h(kind, { src: source, controls: true, playsinline: true, autoplay: true, onerror: () => failed('Try it with another app, at the top right.') });
      body.classList.add('film');
      body.append(player);
      ends.push(() => { player.onerror = null; player.removeAttribute('src'); player.load(); });
    } else if (kind === 'html') {
      const { url } = await ask('/api/view', { path });
      body.append(h('iframe', { sandbox: 'allow-scripts allow-forms allow-modals', src: url, title: name }));
    } else {
      const said = await ask(`/api/text?path=${query(path)}`);
      if (said.binary) return failed('It is not text. Try another app, at the top right.');
      if (said.cut) screen.insertBefore(h('div', { class: 'note' }, 'This is a large file. Only the first 2 MB are shown.'), body);
      if (said.html !== undefined) return showDocument(body, said.html);
      const text = h('div', { class: 'text mono' }, said.text);
      body.append(text);
      if (line) body.scrollTop = (line - 4) * parseFloat(getComputedStyle(text).lineHeight);
    }
  } catch (e) {
    failed(e.message);
  }
}

function showDocument(body, html) {
  const page = h('div', { class: 'document' });
  page.innerHTML = html;
  page.addEventListener('click', (event) => {
    const link = event.target.closest('a');
    if (!link) return;
    event.preventDefault();
    const to = link.getAttribute('href');
    if (to.startsWith('#file=')) follow(decodeURIComponent(to.slice(6)));
    else if (/^(https?|mailto):/i.test(to)) openAddress(to);
  });
  body.append(page);
}

/// To the file of a link, whatever it is.
async function follow(path) {
  const up = path.replace(/[\\/][^\\/]*$/, '');
  const same = (a) => a.replaceAll('\\', '/').toLowerCase() === path.replaceAll('\\', '/').toLowerCase();
  const found = await ask(`/api/files?path=${query(up)}`).catch(() => ({ entries: [] }));
  const one = found.entries.find((entry) => same(entry.path));
  if (one) openFile(one);
  else toast('This file is not there.');
}

export function openAddress(url) {
  const at = new URL(url);
  if (['localhost', '127.0.0.1', '[::1]', '0.0.0.0'].includes(at.hostname) && at.protocol === 'http:')
    app({ do: 'localhost', port: Number(at.port) || 80, path: at.pathname + at.search + at.hash });
  else app({ do: 'web', url });
}

/// Two fingers make it larger. `fit` is the width at which all of it is shown.
function zoomable(body, content, fit, onchange) {
  let level = 1;
  let start;
  const lay = () => (content.style.width = `${fit() * level}px`);
  const spot = ([a, b]) => ({ x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2, far: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) });
  const zoom = (to, x, y) => {
    const box = body.getBoundingClientRect();
    const before = content.getBoundingClientRect();
    const [px, py] = [(x - before.left) / before.width, (y - before.top) / before.height];
    level = Math.min(8, Math.max(1, to));
    lay();
    const after = content.getBoundingClientRect();
    body.scrollLeft += after.left + px * after.width - x;
    body.scrollTop += after.top + py * after.height - y;
    return box;
  };
  body.addEventListener('touchstart', (e) => { if (e.touches.length === 2) start = { ...spot(e.touches), level }; }, { passive: true });
  body.addEventListener('touchmove', (e) => {
    if (e.touches.length !== 2 || !start) return;
    e.preventDefault();
    const now = spot(e.touches);
    zoom((start.level * now.far) / start.far, now.x, now.y);
  }, { passive: false });
  body.addEventListener('touchend', () => { if (start) (start = null), onchange?.(); });
  body.addEventListener('dblclick', (e) => { zoom(level > 1 ? 1 : 2.5, e.clientX, e.clientY); onchange?.(); });
  const watch = new ResizeObserver(() => { lay(); onchange?.(); });
  watch.observe(body);
  lay();
  return () => watch.disconnect();
}

async function showPdf(body, url, ends) {
  body.append(h('div', { class: 'empty' }, h('i', { class: 'spin', style: 'display:inline-block' })));
  const pdf = await import('/pdf.mjs');
  pdf.GlobalWorkerOptions.workerSrc = '/pdf.worker.mjs';
  const task = pdf.getDocument({ url: new URL(url, location.href).href, wasmUrl: '/wasm/', isEvalSupported: false, disableAutoFetch: true, disableStream: true });
  ends.push(() => task.destroy());
  task.onPassword = (again) => {
    const secret = prompt('This PDF has a password.');
    secret === null ? task.destroy() : again(secret);
  };
  const file = await task.promise;
  const first = (await file.getPage(1)).getViewport({ scale: 1 });
  const all = h('div', {});
  const near = new Map();
  const leaves = Array.from({ length: file.numPages }, (_, i) =>
    h('div', { class: 'leaf', style: `aspect-ratio:${first.width}/${first.height}`, 'aria-label': `Page ${i + 1}` }));
  all.append(...leaves);
  body.replaceChildren(all);
  body.classList.add('zoom');
  const paint = async (leaf) => {
    const number = leaves.indexOf(leaf) + 1;
    const page = await file.getPage(number);
    const plain = page.getViewport({ scale: 1 });
    leaf.style.aspectRatio = `${plain.width}/${plain.height}`;
    // A canvas has a limit, and the memory of a phone too.
    const scale = Math.min((leaf.clientWidth * devicePixelRatio) / plain.width, Math.sqrt(9e6 / (plain.width * plain.height)));
    if (!near.has(leaf) || near.get(leaf).scale === scale) return;
    const viewport = page.getViewport({ scale });
    const canvas = h('canvas', { width: Math.floor(viewport.width), height: Math.floor(viewport.height) });
    near.get(leaf).work?.cancel();
    const work = page.render({ canvas, viewport });
    near.set(leaf, { scale, work });
    await work.promise.then(() => near.has(leaf) && leaf.replaceChildren(canvas), () => {});
  };
  const watch = new IntersectionObserver((seen) => seen.forEach(({ target, isIntersecting }) => {
    if (isIntersecting) near.set(target, {}), paint(target).catch(() => {});
    else near.get(target)?.work?.cancel(), near.delete(target), target.replaceChildren();
  }), { root: body, rootMargin: '100% 0px' });
  leaves.forEach((leaf) => watch.observe(leaf));
  ends.push(() => watch.disconnect());
  ends.push(zoomable(body, all, () => body.clientWidth, () => [...near.keys()].forEach((leaf) => paint(leaf).catch(() => {}))));
}

// Localhost
let ports = [];
function drawLocalhost() {
  const typed = $('port')?.value || '';
  const input = h('input', { id: 'port', inputmode: 'numeric', placeholder: '3000', 'aria-label': 'Port', maxlength: 5, autocomplete: 'off' });
  input.value = typed;
  const go = (event) => {
    event.preventDefault();
    const port = Number(input.value);
    if (!(Number.isInteger(port) && port > 0 && port < 65536)) return toast('A port is a number up to 65535.');
    input.blur();
    app({ do: 'localhost', port, path: '/' });
  };
  $('page').replaceChildren(
    computer(),
    h('div', { class: 'head' }, h('h1', {}, 'Localhost')),
    h('div', { class: 'card' }, h('form', { onsubmit: go }, input, h('button', { class: 'main' }, 'Open'))),
    h('p', { class: 'small dim', style: 'padding:10px 6px' }, 'A page that runs on your computer, like http://localhost:3000. The phone reaches only the ports that you open here.'),
    ports.length ? h('h2', {}, 'Open') : '',
    ports.length ? h('div', { class: 'card list' }, ports.map(({ port, local }) =>
      h('div', { class: 'row' }, icon('globe'),
        h('button', { class: 'grow', style: 'min-height:48px', onclick: () => app({ do: 'localhost', port, path: '/' }) },
          h('b', {}, `localhost:${port}`),
          local !== port && h('span', { class: 'small dim' }, `${port} is taken on this phone, so it is at ${local}`)),
        tool('close', `Close ${port}`, () => app({ do: 'closePort', port }))))) : '');
}

show('sessions');
refresh();
setInterval(refresh, 2000);
document.addEventListener('visibilitychange', refresh);
app({ do: 'ports' });
