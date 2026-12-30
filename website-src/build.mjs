// Writes the pages of ../website. The docs and the comparison come from ../README.md, the themes from ../src/theme.rs.
import { readFileSync as read, writeFileSync, readdirSync, mkdirSync, rmSync, existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
import { Marked } from 'marked';

process.chdir(import.meta.dirname);
const OUT = '../website/', REPO = 'https://github.com/Itshardtofindagoodname/ffs';
const version = read('../Cargo.toml', 'utf8').match(/^version = "(.+?)"/m)[1];
const text = (html) => html.replace(/<[^>]+>/g, '').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&').replace(/\s+/g, ' ').trim();
const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
const slug = (s) => text(s).toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-');

// Each page of the docs is made of parts of the README, by their headings. "file:" is a text of its own.
const DOCS = [
  ['Get started', [
    ['index', 'What ffs is', 'What the terminal does differently, and when another one suits you better.', ['1. About']],
    ['install', 'Install and update', 'One command for each system, the files of a release, and how updates work.', ['Install', 'Updates']],
    ['first-steps', 'First steps', 'The first ten minutes: the window, the input box, previews and a look of your own.', ['file:first-steps.md']],
  ]],
  ['Use it', [
    ['commands', 'Commands', 'Every ffs command, for any shell.', ['Commands']],
    ['keys', 'Keys', 'The default shortcuts, how to change them, and which keys programs get.', ['Keys', 'Keys for programs', 'Pasting']],
    ['blocks', 'Command blocks', 'Run times, exit codes, folding, and the input box.', ['Command blocks']],
    ['suggestions', 'Suggestions and search', 'Bring back what you ran, and find what it printed.', ['Suggestions and the dropdown of recent commands', 'Search']],
    ['sessions', 'Sessions', 'Detach a tab, close the window, and bring it back later.', ['Sessions that go on without a window']],
    ['readers', 'Screen readers, right to left', 'What screen readers get, and how Hebrew and Arabic are shown.', ['Screen readers and right-to-left text']],
    ['pictures', 'Pictures from programs', 'Sixel, the kitty protocol and iTerm2 pictures in the output.', ['Pictures from programs']],
    ['panes', 'Panes, tabs and pins', 'Split, drag, group, and keep folders above the tabs.', ['Panes and tabs']],
    ['git', 'Git', 'Commit, push, branches and pull requests from the branch menu.', ['Git']],
    ['previews', 'Previews', 'Files, PDFs, folders and web pages next to the shell.', ['Previews of files and web pages']],
    ['recording', 'Recording', 'A GIF or MP4 of the terminal, made by the terminal.', ['Recording']],
  ]],
  ['Agents and devices', [
    ['agents', 'AI agents', 'Diffs next to the agent, documents it can open for you, and how to connect one.', ['AI agents']],
    ['remote', 'ffs remote', 'Your sessions on a phone or another computer, without a server.', ['ffs remote, your sessions on a phone or another computer']],
  ]],
  ['Make it yours', [
    ['settings', 'Settings', 'The panel, the command line and ffs.toml, with every default.', ['6. Settings', 'All settings and their defaults']],
    ['themes', 'Themes and backgrounds', '88 themes, pictures and videos behind the text.', ['Themes', 'Videos behind the text']],
    ['fonts', 'Fonts', 'The fonts of ffs, yours, and the space between letters.', ['Fonts']],
    ['animations', 'Animations', 'The 23 effects, their settings, and how they are drawn.', ['Animations']],
    ['packs', 'Packs', 'Install themes and effects, or write an effect in WGSL.', ['Packs']],
    ['shells', 'Shells', 'Choose a shell, add one, and be the default terminal on Windows.', ['Shells', 'Default terminal on Windows', 'TERM on Linux']],
  ]],
  ['Reference', [
    ['safety', 'Safety', 'What printed text, folders and agents cannot do in ffs.', ['Safety']],
    ['files', 'What it installs', 'Every file, folder and registry key, and how to remove them.', ['3. What it installs']],
    ['troubleshooting', 'Troubleshooting', 'Slow prompts, missing devices, warnings and unknown terminals.', ['file:troubleshooting.md', 'Starts fast, stays out of the way']],
    ['build', 'Build from source', 'Toolchains, tests and packages.', ['Build from source']],
  ]],
];
const NOT_DOCS = ['Contents', '2. Installation and build', '4. Commands and default keys', '5. Features, and how they work', 'License'];
const COMPARE = ['7. Comparison with other terminals', 'Speed', 'Memory with a page and a PDF open', 'Features', 'When another terminal suits you better'];

// The README, cut at its headings. A #### belongs to the ### above it.
const parts = {};
{
  let name, fence = false;
  for (const line of read('../README.md', 'utf8').split(/\r?\n/)) {
    if (line.startsWith('```')) fence = !fence;
    const head = !fence && line.match(/^#{2,3} (.+)/);
    if (head) parts[(name = head[1])] = [];
    else if (name) parts[name].push(line);
  }
}
const pages = DOCS.flatMap(([group, list]) => list.map(([id, title, about, from]) => ({ group, id, title, about, from, file: `docs/${id}.html` })));
const used = [...pages.flatMap((p) => p.from), ...NOT_DOCS, ...COMPARE].filter((n) => !n.startsWith('file:'));
assert.deepEqual(Object.keys(parts).filter((n) => !used.includes(n)), [], 'These parts of the README have no page, add them to DOCS');
assert.deepEqual(used.filter((n) => !parts[n]), [], 'These parts are no longer in the README');

// Where "#git" of the README is on the website.
const anchors = { [slug('5. Features, and how they work')]: 'docs/index.html', [slug('2. Installation and build')]: 'docs/install.html' };
for (const page of [...pages, { file: 'compare.html', from: COMPARE }])
  for (const [n, name] of page.from.entries()) {
    if (name.startsWith('file:')) continue;
    anchors[slug(name)] = page.file + (n && page.from.length > 1 ? `#${slug(name)}` : '');
    for (const line of parts[name]) if (line.startsWith('#### ')) anchors[slug(line.slice(5))] = `${page.file}#${slug(line.slice(5))}`;
  }

const KEYS = /\b(?:(?:Ctrl|Alt|Shift|Cmd)\+)+(?:Tab|Enter|Space|Plus|Minus|PageUp|PageDown|right click|click|wheel|F\d+|[A-Z0-9]\b|,)/g;
const keyed = (html) => html.split(/(<(code|pre|kbd|h\d|title)\b[\s\S]*?<\/\2>|<[^>]+>)/).filter((_, i) => i % 3 !== 2).map((s) => (s?.startsWith('<') ? s : s?.replace(KEYS, '<kbd>$&</kbd>'))).join('');
const CHECK = '<svg class="yes" viewBox="0 0 16 16" role="img" aria-label="Yes"><path d="M3 8.500 6.500 12 13 4.500"/></svg>';

function render(markdown, file) {
  const up = file.includes('/') ? '../' : '';
  const link = (href) => {
    if (href.startsWith('#')) {
      assert(anchors[href.slice(1)], `${file} links to ${href}, which is on no page`);
      return up + anchors[href.slice(1)];
    }
    if (/^https?:/.test(href)) return href;
    return href.startsWith('website/') ? up + 'index.html' : `${REPO}/blob/main/${href}`;
  };
  const renderer = {
    heading({ tokens, depth }) {
      const inner = this.parser.parseInline(tokens), id = slug(inner);
      return `<h${depth} id="${id}"><a href="#${id}">${inner}</a></h${depth}>\n`;
    },
    link({ href, tokens }) { return `<a href="${esc(link(href))}">${this.parser.parseInline(tokens)}</a>`; },
    image({ href, text: alt }) {
      const src = href.replace(/^docs\/images\/(.+)\.png$/, 'images/$1.webp');
      assert(existsSync(OUT + src), `${OUT + src} is missing, make it from ${href}`);
      return `<img class="shot" src="${up + src}" alt="${esc(alt)}" loading="lazy">`;
    },
    code({ text: code, lang }) {
      const lines = esc(code).split('\n').map((l) => (/toml|sh|^$/.test(lang ?? '') ? l.replace(/(^|\s)(# .*)$/, '$1<i>$2</i>') : l));
      return `<div class="code"><pre tabindex="0"><code>${lines.join('\n')}</code></pre><button type="button" class="copy">Copy</button></div>\n`;
    },
  };
  let html = new Marked({ renderer }).parse(markdown);
  html = html.replace(/<table>/g, '<div class="scroll" tabindex="0"><table>').replace(/<\/table>/g, '</table></div>')
    .replace(/<thead>\s*<tr>(\s*<th[^>]*><\/th>)+\s*<\/tr>\s*<\/thead>/g, '').replace(/✓/g, CHECK)
    .replace(/<p>(<img [^>]+>)<\/p>/g, '<figure class="cel">$1</figure>').replace(/<p><strong>How it works\.<\/strong>/g, '<p class="how"><strong>How it works.</strong>');
  return keyed(html);
}
// The first part of a page has the title of the page as its heading.
const whole = (page) => render(page.from.map((name, n) => {
  if (name.startsWith('file:')) return read(`docs/${name.slice(5)}`, 'utf8');
  const lines = parts[name].map((l) => (l.startsWith('#### ') && (page.from.length === 1 || !n) ? l.slice(2) : l.startsWith('#### ') ? l.slice(1) : l));
  return `${n ? `## ${name}\n` : ''}${lines.join('\n')}`;
}).join('\n\n'), page.file);

// The frame around every page.
const FEATURES = [['effects', 'Effects'], ['agents', 'Agents'], ['remote', 'Remote'], ['workspace', 'Workspace'], ['themes', 'Themes']];
const TABS = [...FEATURES, ['docs/index', 'Docs'], ['compare', 'Compare'], ['download', 'Download']];
const MARK = '<svg class="mark" viewBox="0 0 64 64" aria-hidden="true"><rect width="64" height="64" rx="15"/><path d="M16 12H24V28H16ZM12 36H20A12 9 0 0 0 44 36H52A20 17 0 0 1 12 36Z"/><path class="wink" d="M40 20H52V28H40Z"/><path class="wide" d="M40 12H48V28H40Z"/></svg>';
const LENS = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M7 2.500a4.500 4.500 0 1 0 0 9 4.500 4.500 0 0 0 0-9ZM10.300 10.300 14 14"/></svg>';

// Punched tape with eight holes a letter, in ASCII. The small holes move it.
const tape = (words) => {
  const holes = [...words].flatMap((c, x) => [...Array(8).keys()].filter((bit) => (c.charCodeAt(0) >> bit) & 1).map((bit) => `M${x * 12 + 6} ${(bit < 3 ? bit : bit + 1) * 12 + 8}h0`)).join('');
  const feed = [...words].map((_, x) => `M${x * 12 + 6} 44h0`).join(''), wide = words.length * 12;
  const strip = `<svg viewBox="0 0 ${wide} 112" width="${wide}" height="112"><path d="${holes}"/><path class="feed" d="${feed}"/></svg>`;
  return `<div class="tape" aria-hidden="true"><div>${strip.repeat(Math.ceil(2600 / wide))}</div></div>`;
};

function frame({ file, title, about, body, kind = '' }) {
  const up = file.includes('/') ? '../' : file === '404.html' ? '/' : '';
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<meta name="description" content="${esc(about)}">
<meta name="theme-color" content="#f2f2f2">
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(about)}">
<meta property="og:type" content="website">
<meta property="og:image" content="https://raw.githubusercontent.com/Itshardtofindagoodname/ffs/main/website/images/share.jpg">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="${up}favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="${up}apple-touch-icon.png">
<link rel="preload" href="${up}fonts/Handjet.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${up}style.css">
<script src="${up}fx.js" defer></script>
<script src="${up}site.js" data-root="${up}" defer></script>${/data-demo/.test(body) ? `\n<script src="${up}themes.js" defer></script>\n<script src="${up}demo.js" defer></script>` : ''}
</head>
<body class="${kind}">
<!-- Made by website-src/build.mjs, change it there. -->
<a class="skip" href="#main">Skip to content</a>
<header class="top">
  <div class="top-in">
    <a class="brand" href="${up}index.html" aria-label="ffs, home">${MARK}<span>ffs</span></a>
    <nav class="tabs" aria-label="Main">${TABS.map(([id, label]) => `<a href="${up}${id}.html"${id === 'download' ? ' class="get-it"' : ''}${`${id}.html` === file || (id === 'docs/index' && kind === 'docs') ? ' aria-current="page"' : ''}>${label}</a>`).join('')}</nav>
    <button type="button" class="find" aria-haspopup="dialog" aria-label="Search the website">${LENS}<span>Search</span><kbd>Ctrl K</kbd></button>
    <button type="button" class="burger" aria-expanded="false" aria-label="Menu"><i></i><i></i></button>
  </div>
</header>
<main id="main">
${body}
</main>
<footer class="foot">
  ${tape("for fun's sake.  ffs, a terminal.  ")}
  <div class="foot-in">
    <div class="foot-brand">${MARK}<p>A terminal, for fun's sake.<br>Free software under the GPL-3.0.<br><a href="${REPO}">Star it on GitHub</a></p></div>
    <nav aria-label="Features"><h2>Features</h2>${FEATURES.map(([id, label]) => `<a href="${up}${id}.html">${label}</a>`).join('')}</nav>
    <nav aria-label="Docs"><h2>Docs</h2><a href="${up}docs/first-steps.html">First steps</a><a href="${up}docs/keys.html">Keys</a><a href="${up}docs/commands.html">Commands</a><a href="${up}docs/settings.html">Settings</a><a href="${up}docs/troubleshooting.html">Troubleshooting</a></nav>
    <nav aria-label="Project"><h2>Project</h2><a href="${up}download.html">Download</a><a href="${up}compare.html">Compare</a><a href="${REPO}">Source code</a><a href="${REPO}/releases">Release notes</a><a href="${REPO}/issues">Report a problem</a></nav>
  </div>
</footer>
</body>
</html>
`;
}

const write = (file, body) => writeFileSync(OUT + file, body.replace(/[ \t]+$/gm, ''));
mkdirSync(`${OUT}docs`, { recursive: true });
for (const old of readdirSync(`${OUT}docs`)) rmSync(`${OUT}docs/${old}`);

// Docs
const index = [];
const side = (now) => `<nav class="side" aria-label="Docs"><details open><summary>All pages</summary>${DOCS.map(([group, list]) => `<h2>${group}</h2>${list.map(([id, title]) => `<a href="${id}.html"${id === now ? ' aria-current="page"' : ''}>${title}</a>`).join('')}`).join('')}</details></nav>`;
for (const [n, page] of pages.entries()) {
  let html = whole(page);
  // A command or key can be found, and linked to, on its own.
  if (['commands', 'keys'].includes(page.id)) html = html.replace(/<tr>\s*<td>([\s\S]*?)<\/td>\s*<td>([\s\S]*?)<\/td>/g, (row, what, does) => {
    const id = slug(what).slice(0, 48);
    index.push({ t: text(what), s: text(does), u: `${page.file}#${id}`, k: page.title });
    return row.replace('<tr>', `<tr id="${id}">`);
  });
  const heads = [...html.matchAll(/<h([23]) id="(.+?)"><a[^>]*>(.+?)<\/a>/g)];
  index.push({ t: page.title, s: page.about, u: page.file, k: 'Docs' });
  const chunks = html.split(/(?=<h[23] id=)/);
  for (const chunk of chunks) {
    const head = chunk.match(/^<h[23] id="(.+?)"><a[^>]*>(.+?)<\/a><\/h\d>/);
    const words = text((head ? chunk.slice(head[0].length) : chunk).replace(/<table>[\s\S]*?<\/table>|<svg[\s\S]*?<\/svg>/g, ' ').replace(/Copy<\/button>/g, ''));
    index.push(head ? { t: text(head[2]), s: words.slice(0, 700), u: `${page.file}#${head[1]}`, k: page.title } : { t: page.title, s: words.slice(0, 700), u: page.file, k: 'Docs', more: 1 });
  }
  const toc = heads.length > 1 ? `<aside class="toc" aria-label="On this page"><h2>On this page</h2>${heads.map(([, depth, id, label]) => `<a class="d${depth}" href="#${id}">${label}</a>`).join('')}</aside>` : '<aside class="toc"></aside>';
  const near = (p, label) => (p ? `<a href="${p.id}.html"><span>${label}</span>${p.title}</a>` : '<span></span>');
  if (page.id === 'index') html = `<figure class="film"><video src="../films/main.mp4" poster="../films/main.jpg" width="1438" height="898" muted loop playsinline preload="none" aria-label="Commands with run times, a chart and a photo in the output, a PDF and code next to the shell, a split, one command typed in two panes, a session that is detached and attached, and four themes"></video></figure>\n${html}`;
  write(page.file, frame({ file: page.file, title: `${page.title}, ffs docs`, about: page.about, kind: 'docs', body: `<div class="book">
${side(page.id)}
<article class="prose">
<header><div><h1>${page.title}</h1></div></header>
${html}
<nav class="near" aria-label="Previous and next page">${near(pages[n - 1], 'Before')}${near(pages[n + 1], 'Next')}</nav>
</article>
${toc}
</div>` }));
}

// The rows of a table in the README, "56 ms" as a number.
const table = (part) => parts[part].filter((l) => l.startsWith('|')).slice(2).map((l) => l.replace(/\*\*/g, '').split('|').slice(1, -1).map((c) => (/^\s*\d+ (ms|MB)/.test(c) ? parseInt(c) : c.trim())));

// Pages of their own. The first line of each is <!-- title | description -->.
const fill = {
  shell: read('shell.html', 'utf8'),
  version,
  // A dot is 5 ms, and the race is run at an eighth of the real speed.
  timing: (() => {
    const rows = table('Speed').map(([name, start, window, shell]) => ({ name, start, window, shell })).sort((a, b) => a.shell - b.shell);
    const most = Math.ceil(Math.max(...rows.flatMap((r) => [r.window, r.shell])) / 5);
    return `<ol class="chart" style="--most:${most}">${rows.map((r) => `<li${r.name.startsWith('ffs') ? ' class="own"' : ''}><b>${r.name}<small>${r.start}</small></b>${[['shell', r.shell], ['window', r.window]].map(([k, ms]) => `<span class="run" style="--n:${Math.round(ms / 5)};--ms:${ms}"><i></i><em>${ms} ms ${k}</em></span>`).join('')}</li>`).join('')}</ol>\n  <p class="legend">One dot is 5 ms</p>`;
  })(),
  memory: (() => {
    const wide = 32, dots = (mb, own) => { const n = Math.round(mb / 4), high = Math.ceil(n / wide); return `<svg class="${own ? 'own' : ''}" viewBox="0 0 ${wide * 10} ${high * 10}" aria-hidden="true"><path d="${Array.from({ length: n }, (_, i) => `M${(i % wide) * 10 + 5} ${Math.floor(i / wide) * 10 + 5}h0`).join('')}"/></svg>`; };
    return `<ul class="grids">${table('Memory with a page and a PDF open').map(([what, ffs, apart]) => `<li><b>${what === 'and a PDF' ? 'With a PDF as well' : 'With a web page'}</b><span>${ffs} MB in ffs</span>${dots(ffs, true)}<span>${apart} MB in Windows Terminal and Edge</span>${dots(apart)}</li>`).join('')}</ul>\n    <p class="legend">One dot is 4 MB</p>`;
  })(),
  // The tape is the program, a window is there while somebody looks.
  sessions: `<div class="life" role="img" aria-label="A build starts in a window. After ffs detach build the window closes and the build goes on. ffs attach build shows it again.">
    <p style="--from:0;--to:34">&gt; cargo build --release<br>Compiling 41 of 318</p><p style="--from:70;--to:100">&gt; cargo build --release<br>Compiling 318 of 318<br><b>Finished in 2m 37s</b></p>
    ${tape('cargo build --release  ')}
    <code style="--at:34">ffs detach build</code><code style="--at:70">ffs attach build</code>
  </div>`,
  tape: tape('404  not found  '),
  teletype: (() => {
    const rows = ['1234567890', 'QWERTYUIOP', "ASDFGHJKL'", 'ZXCVBNM,.-'];
    const key = (c, x, y) => `<g class="key" data-key="${c}" role="button" tabindex="-1" aria-label="${c}"><circle cx="${x}" cy="${y}" r="16"/><text x="${x}" y="${y + 6}">${c}</text></g>`;
    return `<div class="teletype"><svg viewBox="0 0 900 560" role="group" aria-label="A teletype with a keyboard">
      <path class="paper-sheet" d="M250 210V14L262 6 274 14 286 6 298 14 310 6 322 14 334 6 346 14 358 6 370 14 382 6 394 14 406 6 418 14 430 6 442 14 454 6 466 14 478 6 490 14 502 6 514 14 526 6 538 14 550 6 562 14 574 6 586 14 598 6 610 14 622 6 634 14 650 6V210Z"/>
      <path class="pen" d="M264 30V210M636 30V210" stroke-dasharray="1 13"/>
      <path class="pen body" d="M150 214H750L782 300 846 498Q850 520 828 520H72Q50 520 54 498L118 300Z"/>
      <path class="pen" d="M118 300H782M196 214V196H704V214M212 196V206M688 196V206M172 232H728L748 286H152ZM100 520V542H176V520M724 520V542H800V520"/>
      <path class="pen thin" d="M190 246H710M184 259H716M178 272H722"/>
      <g class="knob"><circle class="pen" cx="118" cy="214" r="22"/><path class="pen" d="M118 192V236M96 214H140"/></g>
      <g class="knob"><circle class="pen" cx="782" cy="214" r="22"/><path class="pen" d="M782 192V236M760 214H804"/></g>
      <path class="pen carriage" d="M-14 190H14V206H-14ZM0 190V180"/>
      ${rows.map((row, r) => [...row].map((c, i) => key(c === "'" ? '’' : c, 232 + i * 46 + r * 13 - 12, 336 + r * 42)).join('')).join('\n      ')}
      <g class="key" data-key=" " role="button" tabindex="-1" aria-label="Space"><rect x="300" y="486" width="300" height="24" rx="12"/></g>
    </svg><div class="typed" aria-hidden="true"></div><input type="text" aria-label="Type on the teletype" autocomplete="off" autocapitalize="off" spellcheck="false"></div>`;
  })(),
  names: 'Claude Code, Codex, Gemini CLI, opencode, GitHub Copilot, Cursor, Antigravity, Amp, Auggie, Droid, Kimi, Kiro, Qwen Code'.split(', ').map((n) => `<li>${n}</li>`).join(''),
  'speed-notes': render(parts.Speed.join('\n'), 'compare.html'),
  'memory-notes': render(parts['Memory with a page and a PDF open'].join('\n'), 'compare.html'),
  features: render(parts.Features.join('\n'), 'compare.html'),
  suits: render(parts['When another terminal suits you better'].join('\n'), 'compare.html'),
  effect: render(`\`\`\`wgsl\n${parts.Packs.join('\n').match(/```wgsl\n([\s\S]+?)```/)[1].trim()}\n\`\`\``, 'effects.html'),
};
for (const file of readdirSync('pages')) {
  const source = read(`pages/${file}`, 'utf8'), [first, title, about] = source.match(/^<!-- (.+?) \| (.+?) -->\r?\n/);
  const body = source.slice(first.length).replace(/\{\{(.+?)\}\}/g, (_, key) => fill[key] ?? assert.fail(`${file}: no {{${key}}}`));
  write(file, frame({ file, title, about, body: keyed(body) }));
  if (!['404.html', 'index.html'].includes(file)) index.push({ t: title.split(',')[0], s: about, u: file, k: 'Website' });
}
write('search.js', `window.SEARCH = ${JSON.stringify(index)};\n`);

// Themes
const rgb = (s) => '#' + s.split(',').map((v) => (+v).toString(16).padStart(2, '0')).join('');
const themes = [...read('../src/theme.rs', 'utf8').matchAll(/Theme \{ name: "(.+?)", bg: \[(.+?)\], fg: \[(.+?)\], dim: \[(.+?)\], selection: \[(.+?)\], accent: \[(.+?)\],\s+ansi: \[(\[.+?\])\] \}/g)]
  .map(([, name, bg, fg, dim, selection, accent, ansi]) => ({ name, bg: rgb(bg), fg: rgb(fg), dim: rgb(dim), selection: rgb(selection), accent: rgb(accent), ansi: [...ansi.matchAll(/\[(.+?)\]/g)].map((c) => rgb(c[1])) }));
assert(themes.length === 88 && themes.every((t) => t.ansi.length === 8), `${themes.length} themes, the pages say 88`);
write('themes.js', `window.THEMES = ${JSON.stringify(themes)};\n`);

// The effects end where they should, like the test in src/fx.rs.
const FX = createRequire(import.meta.url)('../website/fx.js');
const names = read('../src/fx.rs', 'utf8').match(/const OWN[\s\S]+?\[\n([\s\S]+?)\];/)[1].match(/\w+/g).map((n) => n.toLowerCase());
assert.deepEqual([...FX.STYLES].sort(), names.sort(), 'fx.js has other effects than src/fx.rs');
for (const style of FX.STYLES) for (let n = 0; n < 5; n++) {
  const came = FX.motion(style, false, n, 5, 1, n), went = FX.motion(style, true, n, 5, 1, n);
  assert(came.dust !== null ? came.dust <= 0 : came.alpha === 1 && !came.dx && !came.dy && !came.blur && came.scale === 1 && !came.instead, `${style} arrives`);
  assert(went.dust !== null ? went.dust >= 0.55 - 1e-9 : went.alpha === 0, `${style} leaves`);
}

// Every link and file inside of the website exists.
for (const file of [...readdirSync(OUT), ...readdirSync(`${OUT}docs`).map((f) => `docs/${f}`)].filter((f) => f.endsWith('.html') && f !== '404.html')) {
  for (const [, to] of read(OUT + file, 'utf8').matchAll(/(?:href|src|poster)="(?!https?:|data:)([^"]*)"/g)) {
    const url = new URL(to, `http://x/${file}`), target = url.pathname.slice(1);
    assert(existsSync(OUT + target), `${file}: ${to} does not exist`);
    if (url.hash && target.endsWith('.html')) assert(read(OUT + target, 'utf8').includes(`id="${decodeURIComponent(url.hash.slice(1))}"`), `${file}: ${to} leads nowhere`);
  }
}
console.log(`${pages.length} pages of docs, ${readdirSync('pages').length} others, ${themes.length} themes, ${index.length} things to search`);
