const $ = (q, from = document) => from.querySelector(q);
const $$ = (q, from = document) => [...from.querySelectorAll(q)];
const ROOT = document.currentScript.dataset.root;
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
const make = (tag, more = {}, ...children) => {
  const el = Object.assign(document.createElement(tag), more);
  el.append(...children);
  return el;
};

// Headings relax and measures grow when they are first seen.
document.documentElement.classList.add('js');
const first = new IntersectionObserver((all) => all.forEach(({ target, isIntersecting }) => {
  if (!isIntersecting) return;
  target.classList.add(target.matches('.chart') ? 'seen' : 'loose');
  first.unobserve(target);
}), { threshold: 0.2 });
$$('main h1, main h2, .chart').forEach((el) => first.observe(el));

// The header, on narrow screens
const top_ = $('.top'), burger = $('.burger');
burger.onclick = () => burger.setAttribute('aria-expanded', top_.classList.toggle('open'));
addEventListener('keydown', (e) => { if (e.key === 'Escape' && top_.classList.contains('open')) burger.click(), burger.focus(); });

// Search. Its list of commands, keys and pages is fetched when somebody searches.
let palette;
async function search() {
  if (!palette) {
    const field = make('input', { type: 'text', placeholder: 'A command, a key or a question', spellcheck: false, autocomplete: 'off' });
    const list = make('ul', { id: 'found' }), none = make('p', { className: 'none', hidden: true });
    list.setAttribute('role', 'listbox');
    list.setAttribute('aria-label', 'Results');
    for (const [k, v] of Object.entries({ role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'found', 'aria-label': 'Search the website' })) field.setAttribute(k, v);
    none.setAttribute('role', 'status');
    palette = make('dialog', { className: 'palette' }, field, list, none);
    palette.setAttribute('aria-label', 'Search');
    document.body.append(palette);
    let at = 0;
    const choose = (n) => {
      const all = $$('li', list);
      if (!all.length) return field.removeAttribute('aria-activedescendant');
      at = (n + all.length) % all.length;
      all.forEach((li, i) => li.setAttribute('aria-selected', i === at));
      field.setAttribute('aria-activedescendant', all[at].id);
      all[at].scrollIntoView({ block: 'nearest' });
    };
    const show = () => {
      const words = field.value.toLowerCase().split(/\s+/).filter(Boolean), all = window.SEARCH ?? [];
      const scored = words.length ? all.map((x) => {
        const t = x.t.toLowerCase(), s = x.s.toLowerCase();
        if (!words.every((w) => t.includes(w) || s.includes(w))) return [0, x];
        return [1 + words.reduce((n, w) => n + (t === w ? 9 : t.startsWith(w) ? 6 : t.includes(w) ? 4 : 0), 0) + (t === words.join(' ') ? 9 : 0) - (x.more ? 1 : 0), x];
      }).filter(([n]) => n > 0).sort((a, b) => b[0] - a[0]).map(([, x]) => x) : all.filter((x) => x.k === 'Website' || (x.k === 'Docs' && !x.more));
      const seen = new Set();
      const found = scored.filter((x) => !seen.has(x.u) && seen.add(x.u)).slice(0, words.length ? 12 : 9);
      list.replaceChildren(...found.map((x, i) => {
        const from = x.s.toLowerCase().indexOf(words[0] ?? '');
        const line = from > 60 ? `…${x.s.slice(from - 30)}` : x.s;
        const li = make('li', { id: `found-${i}` }, make('a', { href: ROOT + x.u, tabIndex: -1 }, make('b', { textContent: x.t }), make('span', { textContent: line.slice(0, 110) }), make('small', { textContent: x.k })));
        li.setAttribute('role', 'option');
        li.onpointermove = () => at !== i && choose(i);
        return li;
      }));
      none.hidden = found.length > 0;
      none.textContent = window.SEARCH ? `Nothing about "${field.value}". Try a shorter word.` : 'The search could not be loaded. The docs have a list of all pages.';
      list.scrollTop = 0;
      choose(0);
    };
    field.oninput = show;
    field.onkeydown = (e) => {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') e.preventDefault(), choose(at + (e.key === 'ArrowDown' ? 1 : -1));
      if (e.key === 'Enter') $$('li a', list)[at]?.click();
    };
    palette.onclick = (e) => { if (e.target === palette || e.target.closest('a')) palette.close(); };
    palette.show_ = show;
    await new Promise((done) => document.head.append(make('script', { src: `${ROOT}search.js`, onload: done, onerror: done })));
  }
  if (palette.open) return;
  palette.showModal();
  $('input', palette).select();
  palette.show_();
}
$('.find').onclick = search;
addEventListener('keydown', (e) => {
  const typing = e.target.closest?.('input, textarea, select');
  if (((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 'k') || (e.key === '/' && !typing && !e.ctrlKey && !e.metaKey)) e.preventDefault(), search();
});
if (/mac/i.test(navigator.platform)) $('.find kbd').textContent = '⌘ K';

// Films play while they are on the screen, until someone holds them.
const watch = new IntersectionObserver((seen) => seen.forEach(({ target, isIntersecting }) => {
  if (isIntersecting && !still && !target.held) target.play().catch(() => {});
  else target.pause();
}), { threshold: 0.35 });
for (const box of $$('.film')) {
  const video = $('video', box), hold = make('button', { type: 'button', className: 'hold' });
  video.after(hold);
  hold.onclick = video.onclick = () => ((video.held = !video.paused), video.paused ? video.play().catch(() => {}) : video.pause());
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
      const till = starts[i + 1] ?? (video.duration || starts[i] + 1), here = now >= starts[i] && now < till;
      c.style.setProperty('--done', here ? (now - starts[i]) / (till - starts[i]) : 0);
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

document.addEventListener('click', async (e) => {
  const button = e.target.closest('.copy');
  if (!button) return;
  const from = $('code', button.parentElement);
  const done = await navigator.clipboard?.writeText(from.textContent.trim()).then(() => true, () => false);
  if (!done) getSelection().selectAllChildren(from);
  button.textContent = done ? 'Copied' : 'Selected';
  setTimeout(() => (button.textContent = 'Copy'), 1600);
});

// Docs: the part that is read is marked on the right.
const toc = $$('.toc a');
if (toc.length) {
  const heads = toc.map((a) => document.getElementById(decodeURIComponent(a.hash.slice(1))));
  const mark = () => {
    const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
    const now = end ? heads.length - 1 : Math.max(0, heads.findLastIndex((h) => h.getBoundingClientRect().top < 140));
    toc.forEach((a, i) => (i === now ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current')));
  };
  addEventListener('scroll', mark, { passive: true });
  mark();
}
const pagesList = $('.side details');
if (pagesList && matchMedia('(max-width: 860px)').matches) pagesList.open = false;

// Downloads: always what the newest release on GitHub has. Without an answer, the links lead to the list of releases.
const agent = navigator.userAgent;
const system = /android/i.test(agent) ? 'android' : /windows/i.test(agent) ? 'windows' : /mac os/i.test(agent) && !/iphone|ipad/i.test(agent) ? 'mac' : /linux/i.test(agent) ? 'linux' : '';
const NAMES = { windows: 'Windows', mac: 'macOS', linux: 'Linux', android: 'Android' };
$$('[data-os]').forEach((a) => system && (a.textContent = `Download for ${NAMES[system]}`));
$(`[data-for=${system || 'none'}]`)?.classList.add('mine');
if ($('[data-file], [data-pattern]')) fetch('https://api.github.com/repos/Itshardtofindagoodname/ffs/releases?per_page=8').then((r) => (r.ok ? r.json() : Promise.reject(r.status))).then((all) => {
  const releases = all.filter((r) => !r.draft && !r.prerelease);
  if (!releases.length) return;
  const newest = releases[0], day = new Date(newest.published_at).toLocaleDateString('en', { day: 'numeric', month: 'long', year: 'numeric' });
  $('[data-release]').textContent = `Version ${newest.tag_name.slice(1)}, from ${day}.`;
  for (const link of $$('[data-file], [data-pattern]')) {
    const fits = link.dataset.pattern ? (name) => new RegExp(link.dataset.pattern).test(name) : (name) => name.endsWith(link.dataset.file);
    // The file for the Mac can come hours after the others. Until then, the one before.
    const release = releases.find((r) => r.assets.some((a) => fits(a.name)));
    const asset = release?.assets.find((a) => fits(a.name));
    if (!asset?.browser_download_url.startsWith('https://github.com/')) continue;
    link.href = asset.browser_download_url;
    link.title = asset.name;
    const size = $('small', link), old = release === newest ? '' : `, version ${release.tag_name.slice(1)}`;
    if (size) size.textContent = `${(asset.size / 1e6).toFixed(asset.size < 1e6 ? 1 : 0)} MB${old}`;
  }
}).catch(() => {});
