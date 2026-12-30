// The effects of ffs. motion() is the one of src/fx.rs and dust() the one of src/gpu.rs, so letters move here as they do there.
const FX = (() => {
  const TYPING = ['glitch', 'blink', 'particles', 'blur', 'spring', 'tracking', 'fade', 'drop', 'rise', 'slide', 'zoom', 'wave', 'bounce', 'neon', 'matrix', 'none'];
  const BACKSPACE = ['dissolve', 'blink', 'erase', 'particles', 'accelerate', 'blur', 'fade', 'drop', 'rise', 'slide', 'zoom', 'neon', 'matrix', 'none'];
  const COMPLETION = ['scramble', 'typeout', 'particles', 'snap', 'blur', 'fade', 'drop', 'rise', 'slide', 'zoom', 'wave', 'neon', 'matrix', 'none'];
  const HISTORY = ['wipe', 'blur', 'typeout', 'scramble', 'particles', 'fade', 'drop', 'rise', 'slide', 'zoom', 'wave', 'neon', 'matrix', 'none'];
  const STYLES = [...new Set([...TYPING, ...BACKSPACE, ...COMPLETION, ...HISTORY])];
  const NOISE = '!<>-_/[]{}=+*^?#%&';
  const hash = (a, b) => { const v = Math.sin(a * 12.9898 + b * 78.233) * 43758.547; return v - Math.floor(v); };
  const out = (t) => 1 - (1 - t) ** 3;
  const clamp = (v) => Math.min(1, Math.max(0, v));
  const STILL = { dx: 0, dy: 0, scale: 1, alpha: 1, blur: 0, split: 0, instead: null, dust: null, flash: 0 };

  function motion(style, leaves, n, count, t, seed, lasts = 0.55) {
    const many = count > 1, along = many ? n / (count - 1) : 0;
    const flash = Math.max(0, 1 - (t * lasts) / 0.16);
    if (style === 'particles') return { ...STILL, dust: (leaves ? t : 1 - t) - (1 - along) * 0.45, flash };
    let order = leaves && many ? 1 - along : along;
    if (style === 'accelerate') order = Math.sqrt(order);
    const stagger = !many ? 0 : ['accelerate', 'wipe'].includes(style) ? 0.85 : ['typeout', 'erase'].includes(style) ? 0.97 : 0.55;
    const done = clamp((t - order * stagger) / (1 - stagger) + (t >= 1 ? 1e-9 : 0)), progress = leaves ? 1 - done : done;
    if (progress <= 0) return { ...STILL, alpha: 0 };
    const still = { ...STILL, flash };
    if (progress >= 1 || style === 'none') return style === 'none' && leaves ? { ...STILL, alpha: 0 } : still;
    const soft = 1 - out(progress), alpha = Math.min(1, progress * 2.5), left = 1 - progress;
    switch (style) {
      case 'spring': case 'snap': {
        const s = progress - 1, back = 1 + 4 * s ** 3 + 3 * s * s;
        return { ...still, scale: 0.3 + 0.7 * back, dy: (1 - back) * 0.5, blur: soft * 1.5, alpha };
      }
      case 'tracking': return { ...still, dx: soft * 1.4, blur: soft * 3, alpha };
      case 'glitch': case 'scramble': {
        const step = Math.floor(progress * 12), noise = NOISE[Math.floor(hash(seed, step + 5) * NOISE.length) % NOISE.length];
        return { ...still, dx: (hash(seed, step) - 0.5) * left * 1.2, split: left * 2.8, blur: left * 1.2, instead: progress < 0.55 ? noise : null, alpha };
      }
      case 'blink': return { ...still, alpha: 0.5 - 0.5 * Math.cos(progress * 9.42478) };
      case 'wipe': case 'accelerate': return { ...still, blur: soft * 2, dy: soft * 0.12, alpha };
      case 'dissolve': return { ...still, blur: soft * 7, scale: 1 + soft * 0.4, dy: -soft * 0.55, alpha };
      case 'erase': return { ...still, instead: '_' };
      case 'typeout': return still;
      case 'fade': return { ...still, alpha: progress };
      case 'drop': return { ...still, dy: soft * (leaves ? 1.1 : -1.1), alpha };
      case 'rise': return { ...still, dy: soft * (leaves ? -1.1 : 1.1), alpha };
      case 'slide': return { ...still, dx: -soft * 1.8, alpha };
      case 'zoom': return { ...still, scale: 1 + soft * 1.4, blur: soft * 2, alpha };
      case 'wave': return { ...still, dy: -Math.sin(progress * Math.PI * 2) * 0.45 * left, alpha };
      case 'bounce': return { ...still, dy: -Math.abs(Math.cos(progress * Math.PI * 2.5)) * left * 0.9, alpha };
      case 'neon': return { ...still, flash: left, blur: soft * 5, alpha };
      case 'matrix': return { ...still, instead: progress < 0.7 ? (hash(seed, Math.floor(progress * 14)) < 0.5 ? '0' : '1') : null, flash: left * 0.9, dy: -soft * 0.5, alpha };
      default: return { ...still, blur: soft * 6, scale: 1 + soft * 0.25, dy: soft * 0.2, alpha };
    }
  }

  // A letter as a cloud of its own pixels.
  function dust(letter, t, scale) {
    if (!letter.cloud) {
      const { el, w, h } = letter, far = Math.max(2, Math.floor(2 * scale)), size = Math.min(4, far), room = far * 26, sharp = Math.min(2, devicePixelRatio || 1);
      const canvas = document.createElement('canvas'), pen = canvas.getContext('2d', { willReadFrequently: true });
      canvas.width = (w + 2 * room) * sharp;
      canvas.height = (h + 2 * room) * sharp;
      canvas.className = 'dust';
      canvas.style.cssText = `width:${w + 2 * room}px;height:${h + 2 * room}px;left:${el.offsetLeft - room}px;top:${el.offsetTop - room}px`;
      const css = getComputedStyle(el);
      pen.scale(sharp, sharp);
      pen.font = `${css.fontWeight} ${css.fontSize} ${css.fontFamily}`;
      pen.fillStyle = css.color;
      pen.textBaseline = 'middle';
      pen.fillText(letter.char, room, room + h / 2);
      const seen = pen.getImageData(room * sharp, room * sharp, Math.max(1, w * sharp), Math.max(1, h * sharp)), bits = [];
      for (let y = 0; y < h; y += size) for (let x = 0; x < w; x += size) {
        const at = (Math.min(seen.height - 1, Math.floor((y + size / 2) * sharp)) * seen.width + Math.min(seen.width - 1, Math.floor((x + size / 2) * sharp))) * 4 + 3;
        const seed = (el.offsetLeft + x) * 0.37 + y * 1.13;
        if (seen.data[at] > 20) bits.push([x, y, Math.min(1, (seen.data[at] / 255) * 1.5), hash(seed, 1), hash(seed, 2), hash(seed, 3)]);
      }
      el.parentElement.append(canvas);
      letter.cloud = { canvas, pen, bits, size, far, room, color: css.color };
    }
    const { canvas, pen, bits, size, far, room, color } = letter.cloud;
    pen.clearRect(0, 0, canvas.width, canvas.height);
    pen.fillStyle = color;
    for (const [x, y, ink, a, b, c] of bits) {
      const local = clamp((t - c * 0.1) / 0.45), fly = out(local);
      pen.globalAlpha = ink * (local ? (1 - local * local) * 0.8 : 1);
      if (!local) { pen.fillRect(room + x, room + y, size, size); continue; }
      pen.beginPath();
      pen.arc(room + x + size / 2 + (-7 + 22 * a) * far * fly, room + y + size / 2 + (-18 + 24 * b) * far * fly, size * (0.8 + 0.5 * b) * (1 - 0.3 * fly) * 0.75, 0, 7);
      pen.fill();
    }
  }

  function draw(letter, m) {
    const { el, char, w, h, scale } = letter, s = el.style;
    if (m.dust !== null) {
      // Nothing has moved yet, the letter is as sharp as ever.
      const whole = m.dust <= 0;
      s.opacity = whole ? 1 : 0;
      if (whole) letter.cloud?.canvas.remove(), (letter.cloud = null);
      else if (char !== ' ') dust(letter, m.dust, scale);
      return;
    }
    el.textContent = m.instead && char !== ' ' ? m.instead : char;
    s.opacity = m.alpha;
    s.transform = `translate(${m.dx * w}px, ${m.dy * h}px) scale(${m.scale})`;
    s.filter = m.blur > 0.05 ? `blur(${m.blur * scale * 0.6}px)` : '';
    s.textShadow = m.split > 0.05 ? `${-m.split * scale}px 0 rgba(242,51,89,.8), ${m.split * scale}px 0 rgba(38,153,242,.8)` : '';
    s.color = m.flash > 0.01 ? `color-mix(in srgb, var(--accent, currentColor) ${Math.round(m.flash * 100)}%, var(--ink, currentColor))` : '';
  }

  // One line of text whose letters come and go with an effect. The host needs position: relative and white-space: pre.
  function line(host) {
    const still = matchMedia('(prefers-reduced-motion: reduce)');
    let shown = '', running = new Set(), frame = 0;
    const box = Object.assign(document.createElement('span'), { className: 'letters' });
    host.append(box);
    const end = (letter) => {
      letter.cloud?.canvas.remove();
      if (letter.leaves) letter.el.remove();
      else letter.el.style.cssText = '', (letter.el.textContent = letter.char);
      running.delete(letter);
    };
    const tick = (now) => {
      for (const letter of [...running]) {
        const t = (now - letter.start) / letter.lasts;
        if (t >= 1) end(letter);
        else draw(letter, motion(letter.style, letter.leaves, letter.n, letter.count, Math.max(0, t), letter.seed, letter.lasts / 1000));
      }
      frame = running.size ? requestAnimationFrame(tick) : 0;
    };
    const begin = (els, style, leaves, lasts) => {
      const start = performance.now();
      els.forEach((el, n) => {
        const letter = { el, char: el.dataset.c, n, count: els.length, style, leaves, lasts, start, seed: Math.random() * 997, w: el.offsetWidth, h: el.offsetHeight };
        letter.scale = parseFloat(getComputedStyle(el).fontSize) / 17;
        running.add(letter);
        draw(letter, motion(style, leaves, n, els.length, 0, letter.seed, lasts / 1000));
      });
      frame ||= requestAnimationFrame(tick);
    };
    return {
      get text() { return shown; },
      box,
      put(next, { typing = 'glitch', backspace = 'dissolve', all = 'scramble', speed = 1 } = {}) {
        let at = 0, tail = 0;
        while (at < shown.length && at < next.length && shown[at] === next[at]) at++;
        while (tail < shown.length - at && tail < next.length - at && shown.at(-1 - tail) === next.at(-1 - tail)) tail++;
        const gone = [...box.children].slice(at, shown.length - tail);
        const places = gone.map((el) => [el.offsetLeft, el.offsetTop, el.offsetWidth]);
        const ghosts = still.matches ? [] : gone.map((el, i) => {
          const ghost = Object.assign(document.createElement('span'), { textContent: el.dataset.c, className: 'ghost' });
          ghost.dataset.c = el.dataset.c;
          ghost.style.cssText = `left:${places[i][0]}px;top:${places[i][1]}px`;
          return ghost;
        });
        for (const letter of [...running]) if (gone.includes(letter.el)) end(letter);
        gone.forEach((el) => el.remove());
        const before = box.children[at] ?? null;
        const come = [...next.slice(at, next.length - tail)].map((c) => {
          const el = Object.assign(document.createElement('span'), { textContent: c });
          el.dataset.c = c;
          box.insertBefore(el, before);
          return el;
        });
        shown = next;
        if (still.matches) return;
        host.append(...ghosts);
        if (ghosts.length) begin(ghosts, backspace, true, 450 / speed);
        if (come.length) begin(come, come.length > 1 ? all : typing, false, (come.length > 1 ? 750 : 550) / speed);
      },
    };
  }
  return { TYPING, BACKSPACE, COMPLETION, HISTORY, STYLES, motion, draw, line };
})();
if (typeof module !== 'undefined') module.exports = FX;
