// Runs in a web page when an agent reads or uses it. Gets what to do, returns text that starts with "yes" or "no".
((ask) => {
  const NAMES = "a[href],button,input,select,textarea,summary,[contenteditable=''],[contenteditable=true],[onclick]," +
    "[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=radio],[role=option],[role=switch]," +
    "[role=combobox],[role=textbox],[role=searchbox]";
  const SKIPPED = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "SVG", "HEAD", "CANVAS", "VIDEO", "AUDIO"]);
  const MOST = 20000;
  const short = (text, most = 120) => {
    const line = String(text ?? "").replace(/\s+/g, " ").trim();
    return line.length > most ? line.slice(0, most) + "..." : line;
  };
  const view = (el) => el.ownerDocument.defaultView;

  const seen = (el) => {
    const style = view(el).getComputedStyle(el);
    return style.display !== "none" && style.visibility !== "hidden" && !el.hidden;
  };
  // Labels first: a button with only an icon says what it does there.
  const label = (el) => {
    const by = el.getAttribute("aria-labelledby");
    const other = by && by.split(/\s+/).map((id) => el.getRootNode().getElementById?.(id)?.textContent).join(" ");
    return short(el.getAttribute("aria-label") || other || el.labels?.[0]?.textContent || el.innerText ||
      el.placeholder || el.title || el.alt || el.querySelector?.("img[alt]")?.alt || el.name || "");
  };
  const kind = (el) => {
    const role = el.getAttribute("role");
    if (el.tagName === "INPUT") return ["submit", "button", "reset", "image"].includes(el.type) ? "button" : el.type;
    if (role) return role;
    if (el.isContentEditable) return "text";
    return { A: "link", SELECT: "choice", TEXTAREA: "text", SUMMARY: "fold" }[el.tagName] || "button";
  };
  const describe = (el, n) => {
    const what = kind(el);
    let more = "";
    if (["checkbox", "radio", "switch"].includes(what)) {
      more = (el.checked ?? el.getAttribute("aria-checked") === "true") ? " (on)" : " (off)";
    } else if (el.tagName === "SELECT") {
      const all = [...el.options].slice(0, 30).map((option) => short(option.text, 40));
      more = ` = "${short(el.selectedOptions[0]?.text, 40)}" of: ${all.join(" | ")}`;
    } else if (what === "password") {
      more = el.value ? " (filled in)" : " (empty)";
    } else if (what === "button" && el.tagName === "INPUT") {
      more = el.value ? ` "${short(el.value)}"` : "";
    } else if ("value" in el && ["INPUT", "TEXTAREA"].includes(el.tagName)) {
      more = ` = "${short(el.value)}"`;
    }
    const name = label(el);
    return `[${n} ${what}${name ? ` "${name}"` : ""}${more}${el.disabled ? " (off)" : ""}]`;
  };

  // The numbers stay those of the last reading.
  const read = (from) => {
    const list = [], out = [];
    const line = () => { if (out.length && !out[out.length - 1].endsWith("\n")) out.push("\n"); };
    const walk = (node) => {
      if (node.nodeType === 3) {
        const text = node.data.replace(/\s+/g, " ");
        if (text.trim() || (text && out.length && !/\s$/.test(out[out.length - 1]))) out.push(text);
        return;
      }
      if (node.nodeType !== 1 || SKIPPED.has(node.tagName.toUpperCase()) || !seen(node)) return;
      if (node.tagName === "IFRAME" || node.tagName === "FRAME") {
        line();
        let inside = null;
        try { inside = node.contentDocument?.body; } catch { /* of another site */ }
        if (inside) walk(inside); else out.push(`(a frame that cannot be read: ${short(node.src)})`);
        return line();
      }
      if (node.tagName === "BR") return void out.push("\n");
      if (node.matches(NAMES) && !(node.tagName === "INPUT" && node.type === "hidden")) {
        out.push(describe(node, list.push(node)), " ");
        if (!node.isContentEditable) return;
      }
      if (node.tagName === "IMG") return void (node.alt && out.push(`(picture: ${short(node.alt)}) `));
      const block = !/^(inline|contents)/.test(view(node).getComputedStyle(node).display);
      if (block) line();
      const head = /^H([1-6])$/.exec(node.tagName);
      if (head) out.push("#".repeat(+head[1]) + " ");
      if (node.tagName === "LI") out.push("- ");
      if (node.tagName === "PRE") out.push(node.innerText, "\n");
      else for (const child of node.shadowRoot ? node.shadowRoot.childNodes : node.childNodes) walk(child);
      if (node.tagName === "TD" || node.tagName === "TH") out.push(" | ");
      if (block) line();
    };
    if (document.body) walk(document.body);
    window.__ffs = list;
    const text = out.join("").replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
    const part = text.slice(from, from + MOST);
    const end = from + part.length;
    const rest = end < text.length ? `\n\n(${text.length - end} more characters, read on with from: ${end})` : "";
    return `${short(document.title)}\n${location.href}\n\n${part || "(nothing to read here)"}${rest}`;
  };

  const fail = (why) => { throw new Error(why); };
  const find = () => {
    if (ask.text && ask.element == null) {
      const wanted = ask.text.toLowerCase();
      const all = [...document.querySelectorAll(NAMES)].filter(seen);
      return all.find((el) => label(el).toLowerCase() === wanted) ||
        all.find((el) => label(el).toLowerCase().includes(wanted)) || fail(`There is nothing to click called ${ask.text}.`);
    }
    const el = (window.__ffs || [])[ask.element - 1] || fail(`There is no element ${ask.element}. Read the page again.`);
    return el.isConnected ? el : fail(`Element ${ask.element} is gone, the page has changed. Read it again.`);
  };
  const press = (el, key) => {
    const options = { key, code: key.length === 1 ? "" : key, bubbles: true, cancelable: true, composed: true };
    options.keyCode = options.which = { Enter: 13, Escape: 27, Tab: 9, Backspace: 8, ArrowUp: 38, ArrowDown: 40,
      ArrowLeft: 37, ArrowRight: 39, " ": 32 }[key] || 0;
    const goes = el.dispatchEvent(new KeyboardEvent("keydown", options));
    el.dispatchEvent(new KeyboardEvent("keyup", options));
    return goes;
  };
  const enter = (el) => { if (press(el, "Enter") && el.form && el.tagName !== "TEXTAREA") el.form.requestSubmit(); };

  const acts = {
    state: () => `${document.readyState} ${document.getElementsByTagName("*").length} ${location.href}`,
    read: () => read(ask.from || 0),
    has: () => ((document.body?.innerText || "").toLowerCase().includes(ask.text.toLowerCase()) ? "there" : "missing"),
    click: () => {
      const el = find();
      if (el.disabled) fail("That is switched off right now.");
      if (el.type === "file") fail("Files can only be chosen by the user.");
      el.scrollIntoView({ block: "center", behavior: "instant" });
      // It would open in a window of its own, and there is only this one.
      const link = el.closest("a[target]");
      if (link) link.target = "_self";
      const box = el.getBoundingClientRect();
      const at = { bubbles: true, cancelable: true, composed: true, view: view(el), button: 0,
        clientX: box.x + box.width / 2, clientY: box.y + box.height / 2 };
      el.dispatchEvent(new PointerEvent("pointerdown", at));
      el.dispatchEvent(new MouseEvent("mousedown", at));
      el.focus?.({ preventScroll: true });
      el.dispatchEvent(new PointerEvent("pointerup", at));
      el.dispatchEvent(new MouseEvent("mouseup", at));
      el.click();
      return `Clicked ${short(label(el), 60) || kind(el)}.`;
    },
    type: () => {
      const el = find();
      if (el.disabled || el.readOnly) fail("Nothing can be typed there right now.");
      if (el.type === "file") fail("Files can only be chosen by the user.");
      el.scrollIntoView({ block: "center", behavior: "instant" });
      el.focus({ preventScroll: true });
      if (el.tagName === "SELECT") {
        const wanted = ask.text.toLowerCase();
        const all = [...el.options];
        const option = all.find((o) => o.text.trim().toLowerCase() === wanted || o.value.toLowerCase() === wanted) ||
          all.find((o) => o.text.toLowerCase().includes(wanted)) || fail(`There is no choice ${ask.text}.`);
        el.value = option.value;
      } else if (el.isContentEditable) {
        view(el).getSelection().selectAllChildren(el);
        el.ownerDocument.execCommand("insertText", false, ask.text);
      } else if ("value" in el && !["checkbox", "radio", "button", "submit"].includes(el.type)) {
        // Libraries like React only notice it when the value is set past their own setter.
        const own = el.tagName === "TEXTAREA" ? view(el).HTMLTextAreaElement : view(el).HTMLInputElement;
        Object.getOwnPropertyDescriptor(own.prototype, "value").set.call(el, ask.text);
      } else {
        fail("Nothing can be typed there.");
      }
      el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: ask.text }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      if (ask.enter) enter(el);
      return "Typed it.";
    },
    press: () => {
      const el = document.activeElement || document.body;
      if (ask.key === "Enter") enter(el); else press(el, ask.key);
      return `Pressed ${ask.key}.`;
    },
    scroll: () => {
      const all = document.scrollingElement || document.documentElement;
      const step = innerHeight * 0.85;
      const to = { up: scrollY - step, down: scrollY + step, top: 0, bottom: all.scrollHeight }[ask.to];
      scrollTo({ top: to, behavior: "instant" });
      return `At ${Math.round(scrollY)} of ${Math.max(0, all.scrollHeight - innerHeight)}.`;
    },
  };
  try {
    // It may have gone somewhere else since the user agreed.
    if (ask.act !== "state" && location.host.toLowerCase() !== ask.host) return "no\nThe page has changed. Read it again.";
    return "yes\n" + acts[ask.act]();
  } catch (e) {
    return "no\n" + (e?.message || e);
  }
})
