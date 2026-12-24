const $ = (q, from = document) => from.querySelector(q);
const $$ = (q, from = document) => [...from.querySelectorAll(q)];
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;

// The headline: the input has the text at once, the letters on top only play.
const poster = $('.poster'), field = $('#poster'), letters = $('.letters');
const TITLE = field.value;
let shown = '';

function fit() {
  poster.style.fontSize = '';
  const wide = letters.scrollWidth, room = poster.clientWidth;
  if (wide > room) poster.style.fontSize = `${(parseFloat(getComputedStyle(poster).fontSize) * room) / wide}px`;
}
function put(next) {
  let at = 0, end = 0;
  while (at < shown.length && at < next.length && shown[at] === next[at]) at++;
  while (end < shown.length - at && end < next.length - at && shown.at(-1 - end) === next.at(-1 - end)) end++;
  const old = [...letters.children].slice(at, shown.length - end);
  for (const letter of old) {
    if (!still) {
      const ghost = letter.cloneNode(true);
      ghost.className = 'gone';
      ghost.style.left = `${letter.offsetLeft}px`;
      ghost.onanimationend = () => ghost.remove();
      poster.append(ghost);
    }
    letter.remove();
  }
  const before = letters.children[at] ?? null;
  for (const char of next.slice(at, next.length - end)) {
    const letter = document.createElement('span');
    letter.textContent = char;
    letter.className = 'fx-blur';
    letters.insertBefore(letter, before);
  }
  shown = next;
  fit();
}
let intro;
function play(text) {
  clearInterval(intro);
  field.value = text;
  if (still) return put(text);
  put('');
  let n = 0;
  intro = setInterval(() => { put(text.slice(0, ++n)); if (n === text.length) clearInterval(intro); }, 55);
}
field.addEventListener('input', () => { clearInterval(intro); put(field.value); });
field.addEventListener('focus', () => { if (field.value === TITLE) { clearInterval(intro); put(TITLE); field.select(); } });
field.addEventListener('blur', () => { if (!field.value.trim()) play(TITLE); });
poster.addEventListener('submit', (e) => {
  e.preventDefault();
  const part = { home: '#home', download: '#downloads', downloads: '#downloads', docs: '#docs', help: '#docs' }[field.value.trim().toLowerCase()];
  field.value = '';
  put('');
  if (part) field.blur(), jump($(part));
});
letters.textContent = '';
document.fonts.ready.then(() => play(TITLE));
addEventListener('resize', fit);

// The first line steps aside for the pointer.
const one = $('.one');
one.replaceChildren(...[...one.textContent].map((c) => Object.assign(document.createElement('span'), { textContent: c === ' ' ? '\u00a0' : c })));
if (!still && matchMedia('(hover: hover)').matches) {
  let places = [];
  const measure = () => (places = [...one.children].map((el) => ({ el, x: el.offsetLeft - one.offsetLeft + el.offsetWidth / 2, y: el.offsetTop - one.offsetTop + el.offsetHeight / 2 })));
  document.fonts.ready.then(measure);
  addEventListener('resize', measure);
  [...one.children].forEach((el) => (el.style.transition = 'translate .5s cubic-bezier(.2,.8,.2,1), rotate .5s cubic-bezier(.2,.8,.2,1)'));
  $('.hero').addEventListener('pointermove', (e) => {
    const box = one.getBoundingClientRect();
    for (const { el, x, y } of places) {
      const ax = box.left + x - e.clientX, ay = box.top + y - e.clientY, far = Math.hypot(ax, ay) || 1, push = Math.max(0, 1 - far / 190);
      el.style.translate = `${(ax / far) * push * 26}px ${(ay / far) * push * 34}px`;
      el.style.rotate = `${(ax / far) * push * 14}deg`;
    }
  });
  $('.hero').addEventListener('pointerleave', () => places.forEach(({ el }) => (el.style.translate = el.style.rotate = '')));
}

// Jumps between the parts.
let jumping = false;
function jump(to) {
  const go = () => { to.scrollIntoView(); history.replaceState(null, '', `#${to.id}`); };
  if (still || jumping || !to.dataset.title) return go();
  jumping = true;
  const sheet = Object.assign(document.createElement('div'), { className: 'jump', textContent: to.dataset.title });
  sheet.setAttribute('aria-hidden', 'true');
  document.body.append(sheet);
  const slide = (from, till, more) => sheet.animate({ transform: [`translateY(${from}%)`, `translateY(${till}%)`] }, { easing: 'cubic-bezier(.7,0,.25,1)', fill: 'forwards', ...more }).finished;
  slide(102, 0, { duration: 420 }).then(() => { go(); return slide(0, -102, { duration: 480, delay: 160 }); }).catch(go).finally(() => { sheet.remove(); jumping = false; });
}
document.addEventListener('click', (e) => {
  const link = e.target.closest('a[href^="#"]');
  const to = link && !e.ctrlKey && !e.metaKey && !e.shiftKey && $(link.getAttribute('href'));
  if (!to || link.className === 'skip') return;
  e.preventDefault();
  jump(to);
});

// Where the reader is.
const nav = $$('.top nav a'), marker = $('.marker'), index = $$('.index a');
function mark() {
  const at = (links, line) => links.findLast((a) => $(a.getAttribute('href')).getBoundingClientRect().top <= line) ?? links[0];
  const here = at(nav, innerHeight * .4), page = at(index, 200);
  nav.forEach((a) => (a === here ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current')));
  index.forEach((a) => a.classList.toggle('on', a === page));
  marker.style.width = `${here.offsetWidth}px`;
  marker.style.translate = `${here.offsetLeft}px 0`;
}
addEventListener('scroll', mark, { passive: true });
addEventListener('resize', mark);
document.fonts.ready.then(mark);

// Two terminals with one shell.
const NOTES = ['# Notes', 'ffs stands for "for fun\'s sake".'];
const answers = {
  ls: ['notes.md  report.pdf  src'],
  'git log': ['5911b58 a release no longer waits for the Mac', '1016ff9 pins in the font of the terminal'],
  'cat notes.md': NOTES,
  help: ['ls, git log, cat notes.md, clear'],
};
const outs = $$('.out'), status = $('.live .note');
const print = (text, by) => outs.forEach((out) => {
  const line = document.createElement('p');
  if (by) {
    const who = document.createElement('i');
    who.textContent = by;
    line.className = 'run';
    line.append(who, '> ');
  }
  for (const char of text) {
    const letter = document.createElement('span');
    letter.textContent = char;
    if (by) letter.className = 'fx-blur', (letter.style.display = 'inline-block'), (letter.style.whiteSpace = 'pre');
    line.append(letter);
  }
  out.append(line);
  out.scrollTop = out.scrollHeight;
});
function run(text, by) {
  if (text === 'clear') return outs.forEach((out) => out.replaceChildren());
  print(text, by);
  (answers[text] ?? [`${text.split(' ')[0]}: not in this demo, try help`]).forEach((line) => print(line));
}
for (const side of $$('.term')) {
  const input = $('input', side), other = $$('.term input').find((i) => i !== input);
  // One shell has one line to type in.
  input.oninput = () => (other.value = input.value);
  $('form', side).onsubmit = (e) => {
    e.preventDefault();
    const text = input.value.trim();
    input.value = other.value = '';
    if (text) run(text, side.dataset.side === 'host' ? 'you' : 'Maya');
  };
}
run('ls', 'you');
run('git log', 'Maya');
const files = $('.files');
files.onclick = () => {
  const on = files.getAttribute('aria-pressed') !== 'true';
  files.setAttribute('aria-pressed', on);
  $('span', files).textContent = on ? 'Files on' : 'Files off';
  status.textContent = on ? "Maya's laptop can open files now." : "Maya's laptop can no longer open files. The shared shell goes on.";
};
$('.get').onclick = () => (status.textContent = files.getAttribute('aria-pressed') === 'true' ? 'notes.md is on Maya\'s laptop.' : 'This device may not open files. Turn on the file switch in the middle first.');

// Films play while they are on the screen, until someone holds them.
const watch = new IntersectionObserver((seen) => seen.forEach(({ target, isIntersecting }) => {
  if (isIntersecting && !still && !target.held) target.play().catch(() => {});
  else target.pause();
}), { threshold: 0.35 });
for (const box of $$('.film')) {
  const video = $('video', box), hold = $('.hold', box);
  const toggle = () => ((video.held = !video.paused), video.paused ? video.play().catch(() => {}) : video.pause());
  hold.onclick = video.onclick = toggle;
  const told = () => {
    hold.textContent = video.paused ? 'Play' : 'Pause';
    hold.setAttribute('aria-label', `${hold.textContent} the film`);
    box.classList.toggle('held', video.paused);
  };
  video.onplay = video.onpause = told;
  told();
  watch.observe(video);
  const chapters = $$('.chapters button', box.parentElement);
  if (!chapters.length) continue;
  const starts = chapters.map((c) => +c.dataset.at);
  const fill = () => {
    const now = video.currentTime;
    chapters.forEach((c, i) => {
      const till = starts[i + 1] ?? (video.duration || starts[i] + 1), done = Math.min(1, Math.max(0, (now - starts[i]) / (till - starts[i])));
      const here = now >= starts[i] && now < till;
      c.style.setProperty('--done', here ? done : 0);
      here ? c.setAttribute('aria-current', 'true') : c.removeAttribute('aria-current');
    });
    if (!video.paused) requestAnimationFrame(fill);
  };
  video.addEventListener('play', fill);
  video.addEventListener('seeked', fill);
  chapters.forEach((c, i) => (c.onclick = () => {
    video.held = false;
    video.currentTime = starts[i] + 0.3;
    video.play().catch(() => {});
  }));
}

for (const button of $$('.copy')) button.onclick = async () => {
  const done = await navigator.clipboard.writeText(button.previousElementSibling.textContent).then(() => 'Copied', () => 'Select it');
  button.textContent = done;
  setTimeout(() => (button.textContent = 'Copy'), 1600);
};

// Downloads: always what the newest release on GitHub has. Without an answer, the links lead to the list of releases.
const system = /android/i.test(navigator.userAgent) ? 'android' : /windows/i.test(navigator.userAgent) ? 'windows' : /mac os/i.test(navigator.userAgent) && !/iphone|ipad/i.test(navigator.userAgent) ? 'mac' : /linux/i.test(navigator.userAgent) ? 'linux' : '';
const mine = system && $(`[data-for=${system}]`);
mine?.classList.add('mine');
if (mine) $('[data-os]').textContent = `Download for ${$('h3', mine).textContent}`;
fetch('https://api.github.com/repos/Itshardtofindagoodname/ffs/releases?per_page=8').then((r) => (r.ok ? r.json() : Promise.reject(r.status))).then((all) => {
  const releases = all.filter((r) => !r.draft && !r.prerelease);
  if (!releases.length) return;
  const newest = releases[0], day = new Date(newest.published_at).toLocaleDateString('en', { day: 'numeric', month: 'long', year: 'numeric' });
  $('[data-release]').textContent = `ffs ${newest.tag_name.slice(1)}, from ${day}. This list always follows the newest release.`;
  $('[data-version]').textContent = `Version ${newest.tag_name.slice(1)}, free and open source`;
  for (const row of $$('[data-file], [data-pattern]')) {
    const fits = row.dataset.pattern ? (name) => new RegExp(row.dataset.pattern).test(name) : (name) => name.endsWith(row.dataset.file);
    // The file for the Mac can come hours after the others. Until then, the one before.
    const release = releases.find((r) => r.assets.some((a) => fits(a.name)));
    const asset = release?.assets.find((a) => fits(a.name));
    if (!asset?.browser_download_url.startsWith('https://github.com/')) continue;
    const link = row.matches('a') ? row : $('.button', row);
    link.href = asset.browser_download_url;
    link.title = `${asset.name}, ${(asset.size / 1e6).toFixed(1)} MB`;
    if (link !== row) link.textContent += `, ${(asset.size / 1e6).toFixed(asset.size < 1e6 ? 1 : 0)} MB`;
    if (link !== row && release !== newest) $('p', row).textContent += ` Version ${release.tag_name.slice(1)}, the new one is still being built.`;
  }
  if (mine) $('[data-os]').href = $('.button', mine).href;
}).catch(() => {});
