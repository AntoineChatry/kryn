// Runs in the page of the web preview, for the agent: lists what it shows, with a number for
// each element that can be used, and acts on one of them. Also plays a test of a page again:
// finds the elements by their description, and texts. See `web_preview.rs`.
//
// Events are made here and not by the browser: its own take the keyboard from the user, who
// may be writing in Kryn. The page can change all of this: what it answers is only data.
async ({ site, first, until, todo, element, expected, value, room, child }) => {
  // Only what the page cannot replace: `location`, and no method, as a frame may pretend to be
  // of the site around it. One written by the page around it is of its site.
  const blank = location.href === "about:blank";
  const mine = location.origin !== "null" ? location.origin : blank || location.href === "about:srcdoc" ? location.ancestorOrigins[0] : null;
  // Its place: that of each frame among those of the page around it.
  const path = [];
  for (let w = window; w !== w.parent; w = w.parent) {
    let i = 0;
    while (i < w.parent.length && w.parent[i] !== w) i++;
    path.unshift(i);
  }
  if (todo === "where") return { top: window === top, path, site: mine && mine !== "null" ? mine : null, address: location.href.slice(0, 300), blank, empty: innerWidth < 2 || innerHeight < 2, doc: performance.timeOrigin };
  if (site && mine !== site) return { moved: true };
  const LIMITS = { all: room ?? 8000, nodes: 50000, name: 80, text: 600, value: 60, options: 20 };
  const memory = (window.__krynAct ??= { next: 0, numbers: new WeakMap(), elements: new Map() });
  // Never used twice, even by two pages: an old number must not mean another element.
  memory.next = Math.max(memory.next, first);

  const clean = (s) => String(s ?? "").replace(/\s+/g, " ").trim();
  const cut = (s, n) => (s.length > n ? s.slice(0, n) + "…" : s).toWellFormed();
  const kids = (n) => {
    if (n.shadowRoot) return [...n.shadowRoot.childNodes];
    const given = n.localName === "slot" ? n.assignedNodes() : [];
    return given.length ? given : [...n.childNodes];
  };
  const above = (n) => n.assignedSlot ?? n.parentElement ?? n.getRootNode().host ?? null;
  const inside = (n, el) => {
    for (; n; n = above(n)) if (n === el) return true;
    return false;
  };
  const seen = (el) => el.checkVisibility({ visibilityProperty: true });

  const ROLES = ["button", "link", "checkbox", "radio", "switch", "tab", "menuitem", "menuitemcheckbox", "menuitemradio", "option", "combobox", "textbox", "searchbox", "slider", "spinbutton", "treeitem"];
  const kindOf = (el) => {
    const tag = el.localName;
    const role = el.getAttribute("role");
    if (tag === "input") return el.type === "hidden" ? null : ["button", "submit", "reset", "image"].includes(el.type) ? "button" : ["checkbox", "radio"].includes(el.type) ? el.type : `${el.type} field`;
    if (tag === "textarea") return "text field";
    if (tag === "select") return "list";
    if (ROLES.includes(role)) return role;
    if (tag === "button" || tag === "summary") return "button";
    if (tag === "a" && el.hasAttribute("href")) return "link";
    if (el.isContentEditable && !el.parentElement?.isContentEditable) return "text field";
    if (tag === "label") return el.control && !seen(el.control) ? "label" : null;
    // Listeners cannot be read: the mouse pointer tells most of them.
    const pointer = (e) => e && getComputedStyle(e).cursor === "pointer";
    return el.hasAttribute("onclick") || (pointer(el) && !pointer(above(el))) ? "clickable" : null;
  };
  const nameOf = (el) => {
    const by = clean((el.getAttribute("aria-labelledby") ?? "").split(/\s+/).map((id) => id && el.getRootNode().getElementById?.(id)?.textContent).join(" "));
    const button = el.localName === "input" && ["button", "submit", "reset"].includes(el.type);
    const field = ["input", "textarea", "select"].includes(el.localName) || el.isContentEditable;
    const options = [
      by,
      el.getAttribute("aria-label"),
      button && el.value,
      el.labels?.length && [...el.labels].map((l) => l.innerText).join(" "),
      el.getAttribute("placeholder"),
      !field && (el.innerText ?? el.textContent),
      el.getAttribute("title"),
      el.getAttribute("alt") ?? el.querySelector?.("img[alt]")?.alt,
      el.getAttribute("name"),
      el.id,
    ];
    return cut(options.map((o) => clean(o || "")).find(Boolean) ?? "", LIMITS.name);
  };
  const describe = (el) => `${kindOf(el) ?? el.localName} ${JSON.stringify(nameOf(el))}`;
  // For the user, and to see that it is still the same: ten rows may have a "Delete".
  const shown = (el) => {
    const name = nameOf(el);
    const own = describe(el);
    const kind = kindOf(el);
    // The kind first: the text of 2,000 elements takes long.
    const same = [...el.getRootNode().querySelectorAll(el.localName)].slice(0, 2000).filter((o) => o === el || (kindOf(o) === kind && describe(o) === own));
    if (!same.includes(el)) same.push(el);
    if (same.length > 1) {
      // Its row: the widest place that holds no other one.
      let row = el;
      for (let p = above(el); p && !same.some((o) => o !== el && inside(o, p)); p = above(p)) row = p;
      const text = cut(clean(row.innerText), LIMITS.name);
      return `${own}, ${text && text !== name ? `in: ${JSON.stringify(text)}` : `number ${same.indexOf(el) + 1} of ${same.length}`}`;
    }
    let around = "";
    for (let p = above(el), i = 0; p && p !== document.body && i < 6; p = above(p), i++) {
      around = cut(clean(p.innerText), LIMITS.name);
      if (around && around !== name) return `${own}, in: ${JSON.stringify(around)}`;
    }
    return own;
  };
  const disabled = (el) => el.matches(":disabled") || el.getAttribute("aria-disabled") === "true";
  const stateOf = (el) => {
    const out = [];
    if (el.type === "password") out.push(el.value ? "filled" : "empty");
    // Its value is a path that does not exist.
    else if (el.type === "file") out.push(el.files.length ? `given: ${JSON.stringify(cut([...el.files].map((f) => f.name).join(", "), LIMITS.value))}` : "empty, use fill with the path of a file");
    else if (["checkbox", "radio"].includes(el.type)) out.push(el.checked ? "checked" : "not checked");
    else if (el.localName === "select") out.push(`chosen: ${JSON.stringify(cut(clean(el.selectedOptions[0]?.text), LIMITS.value))}`);
    else if (["input", "textarea"].includes(el.localName) && kindOf(el) !== "button") out.push(`value: ${JSON.stringify(cut(el.value, LIMITS.value))}`);
    else if (el.isContentEditable) out.push(`value: ${JSON.stringify(cut(clean(el.innerText), LIMITS.value))}`);
    for (const a of ["checked", "selected", "expanded"]) if (el.hasAttribute(`aria-${a}`)) out.push(`${a}: ${el.getAttribute(`aria-${a}`)}`);
    if (disabled(el)) out.push("disabled");
    return out.length ? ` (${out.join(", ")})` : "";
  };
  const numberOf = (el) => {
    let n = memory.numbers.get(el);
    if (n === undefined) {
      n = ++memory.next;
      memory.numbers.set(el, n);
      memory.elements.set(n, new WeakRef(el));
    }
    return n;
  };

  // Text and elements in the order of the page, from the top of what is seen.
  // `plain`: all its text, without numbers. `typed`: with what is written in its fields.
  const list = (plain = false, typed = true) => {
    const modal = !plain && [...document.querySelectorAll('dialog:modal,[aria-modal="true"]')].filter(seen).at(-1);
    // Those of a dialog are often put outside of it.
    const lists = modal ? [...document.querySelectorAll('[role="listbox"],[role="menu"]')].filter((l) => seen(l) && !inside(l, modal)) : [];
    let nodes = 0;
    const lines = [];
    let size = 0;
    let text = "";
    let full = false;
    let skipped = false;
    let huge = false;
    const frames = [];
    const add = (line) => {
      if (full || !line) return;
      if (plain) return void lines.push(line);
      if (size + line.length > LIMITS.all) return void (full = true);
      size += line.length + 1;
      lines.push(line);
    };
    const flush = () => {
      add(plain ? clean(text) : cut(clean(text), LIMITS.text));
      text = "";
    };
    const walk = (node, quiet) => {
      if (++nodes > LIMITS.nodes) huge = true;
      if (full || huge) return;
      if (node.nodeType === Node.TEXT_NODE) {
        if (!quiet && !(plain && node.parentNode.localName === "details" && !node.parentNode.open)) text += node.data;
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || ["script", "style", "noscript", "template", "head"].includes(node.localName)) return;
      if (!typed && (node.localName === "textarea" || node.isContentEditable)) return flush();
      const style = getComputedStyle(node);
      // Often hidden behind a button of the page, which only the user can use.
      if (!plain && node.localName === "input" && node.type === "file" && !seen(node)) {
        flush();
        return add(`[${numberOf(node)}] ${describe(node)} (hidden)${stateOf(node)}`);
      }
      if (style.display === "none") return;
      const contents = style.display === "contents";
      if (plain && !contents) {
        // Nobody sees them: a message faded out, a closed part, a text for screen readers only.
        const b = node.getBoundingClientRect();
        const tiny = node !== document.body && style.overflow !== "visible" && (b.width <= 1 || b.height <= 1);
        // What is placed elsewhere in the page is not cut by it.
        const out = (e) => ["fixed", style.position === "static" && "absolute"].includes(getComputedStyle(e).position);
        if (!node.checkVisibility({ opacityProperty: true }) || (tiny && ![...node.querySelectorAll("*")].some(out))) return;
      }
      const hidden = style.visibility !== "visible";
      // Its children are looked at all the same: they may be lower than it, or fixed.
      const box = node.getBoundingClientRect();
      const past = !plain && !contents && !modal && box.height > 0 && box.bottom <= 0;
      if (past) skipped = true;
      // Its choices are not text of the page.
      if ((past || plain) && node.localName === "select") return;
      if (node.localName === "iframe") {
        if (plain || past || hidden || box.width < 2 || box.height < 2) return;
        flush();
        const i = Array.from({ length: window.length }, (_, n) => window[n]).indexOf(node.contentWindow);
        if (i < 0) return add("(a frame, which cannot be read nor used here)");
        frames.push(i);
        return add(`(frame ${[...path, i].map((n) => n + 1).join(".")}: see below)`);
      }
      const kind = contents || hidden || past ? null : kindOf(node);
      const block = !contents && !style.display.startsWith("inline");
      if (kind) {
        flush();
        if (plain) {
          for (const k of kids(node)) walk(k, false);
          return flush();
        }
        add(`[${numberOf(node)}] ${describe(node)}${stateOf(node)}`);
        // A card that can be clicked may hold buttons.
        if (["clickable", "option", "treeitem", "tab"].includes(kind)) for (const k of kids(node)) walk(k, true);
        return;
      }
      if (node.localName === "svg") return;
      if (block) flush();
      // The text of a label is the name of its field.
      const said = !plain && node.localName === "label" && node.control && seen(node.control);
      for (const k of kids(node)) walk(k, k.nodeType === Node.TEXT_NODE ? quiet || hidden || said || past : quiet || said);
      if (block) flush();
      else text += style.display === "inline" || contents ? "" : " ";
    };
    for (const root of modal ? [modal, ...lists] : [document.body]) walk(root, false);
    flush();
    if (modal) lines.unshift("(a dialog is above the page: only its content is given)");
    if (plain) return lines;
    if (skipped) lines.unshift("(the page is scrolled: what is above is not given)");
    if (huge) lines.push("(cut: the page is too large to be listed whole)");
    if (full) lines.push("(cut: scroll down for the rest)");
    return { text: lines.join("\n"), frames };
  };

  // `early`: nothing was done yet, it can be tried again.
  const fail = (error, early = false) => ({ error, early, next: memory.next });
  // Whether the page shows each of these texts, in one line: not "3" in "13" or in "3.5".
  // Its text for the model, as `texts` reads it: nothing typed in a field. Too long, the lines
  // that speak of what is expected (`value`) come first.
  if (todo === "shown") {
    const lines = list(true, false);
    const all = lines.join("\n");
    if (all.length <= LIMITS.all) return { text: all, next: memory.next };
    const words = value.flatMap((v) => v.match(/[\p{L}\p{N}]{3,}/gu) ?? []);
    const near = lines.filter((l) => words.some((w) => l.includes(w)));
    return { text: cut([...near, ...(near.length ? ["[…]"] : []), ...lines].join("\n"), LIMITS.all), next: memory.next };
  }
  if (todo === "texts") {
    const lines = list(true);
    const has = (line, text) => {
      for (let i = line.indexOf(text); i >= 0; i = line.indexOf(text, i + 1)) {
        const [before, after] = [line.slice(0, i), line.slice(i + text.length)];
        if (/^\p{N}/u.test(text) && /(\p{N}[.,]|[-−])$/u.test(before)) continue;
        if (/\p{N}$/u.test(text) && /^[.,]\p{N}/u.test(after)) continue;
        // Thousands: "1 500".
        if (/^\p{N}{3}(?!\p{N})/u.test(text) && /\p{N}\s$/u.test(before)) continue;
        if (/\p{N}$/u.test(text) && /^\s\p{N}{3}(?!\p{N})/u.test(after)) continue;
        if (/^[\p{L}\p{N}]/u.test(text) && /[\p{L}\p{N}]$/u.test(before)) continue;
        if (/[\p{L}\p{N}]$/u.test(text) && /^[\p{L}\p{N}]/u.test(after)) continue;
        return true;
      }
      return false;
    };
    return { found: value.map((v) => lines.some((l) => has(l, clean(v)))), next: memory.next };
  }
  // The element that a step of a test was done on: with the same text around it.
  if (todo === "locate") {
    const own = [];
    const word = /^[^"]*"/.exec(expected)?.[0];
    let nodes = 0;
    const walk = (node) => {
      if (++nodes > LIMITS.nodes) return;
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      if ((node.type === "file" || seen(node)) && word === `${kindOf(node) ?? node.localName} "`) {
        const said = describe(node);
        if (expected === said || expected.startsWith(`${said}, `)) own.push(node);
      }
      for (const k of kids(node)) walk(k);
    };
    walk(document.body);
    // One of the same name may be that of another row: only told.
    const all = own.map((e) => [e, [...shown(e)].slice(0, 300).join("")]);
    const found = all.filter((a) => a[1] === expected);
    return { count: found.length, element: found.length === 1 ? numberOf(found[0][0]) : null, like: found.length ? null : (all[0]?.[1] ?? null), next: memory.next };
  }
  const el = element == null ? null : memory.elements.get(element)?.deref();
  if (element != null && !el?.isConnected) return fail(`there is no element ${element} (any more), look at the page again`);
  if (todo === "list") return { ...list(), next: memory.next };
  const fire = (target, Type, name, more) => target.dispatchEvent(new Type(name, { bubbles: true, cancelable: true, composed: true, view: window, ...more }));
  const active = () => {
    let a = document.activeElement;
    while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement;
    return a;
  };
  if (todo === "find") {
    // A key without an element goes to the active one: the user is told which.
    const target = el ?? active();
    if (!el && target?.localName === "iframe") return { child: Array.from({ length: window.length }, (_, n) => window[n]).indexOf(target.contentWindow), next: memory.next };
    return target && target !== document.body ? { name: shown(target), element: numberOf(target), file: target.type === "file", next: memory.next } : { name: "page", next: memory.next };
  }
  if (el && shown(el) !== expected) return fail(`element ${element} has changed, look at the page again`, true);
  // Kryn no longer waits: it said so, and the action may have been asked again.
  if (Date.now() > until) return fail("too late", true);
  // The scripts of the page draw again between two events, as with a real mouse.
  const pause = () => new Promise((done) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = done;
    channel.port2.postMessage(0);
  });

  // A page without the keyboard changes its active element but does not say so.
  const focus = (target) => {
    const before = active();
    if (before === target) return;
    target.focus({ preventScroll: true });
    if (document.hasFocus() || active() !== target) return;
    if (before && before !== document.body) {
      fire(before, FocusEvent, "blur", { bubbles: false, relatedTarget: target });
      fire(before, FocusEvent, "focusout", { relatedTarget: target });
    }
    fire(target, FocusEvent, "focus", { bubbles: false });
    fire(target, FocusEvent, "focusin");
  };
  const leave = () => {
    const before = active();
    if (!before || before === document.body) return;
    before.blur();
    if (document.hasFocus()) return;
    fire(before, FocusEvent, "blur", { bubbles: false });
    fire(before, FocusEvent, "focusout");
  };
  // `false`: the page took the target away before the click.
  const click = async (target, x, y) => {
    const at = { clientX: x, clientY: y, detail: 1, button: 0 };
    const pointer = { ...at, pointerId: 1, pointerType: "mouse", isPrimary: true };
    fire(target, PointerEvent, "pointerover", pointer);
    fire(target, PointerEvent, "pointerenter", { ...pointer, bubbles: false });
    fire(target, MouseEvent, "mouseover", at);
    fire(target, MouseEvent, "mouseenter", { ...at, bubbles: false });
    fire(target, PointerEvent, "pointermove", pointer);
    fire(target, MouseEvent, "mousemove", at);
    await pause();
    // Once refused, those of the mouse are not sent.
    const mouse = fire(target, PointerEvent, "pointerdown", { ...pointer, buttons: 1 });
    if (!mouse || fire(target, MouseEvent, "mousedown", { ...at, buttons: 1 })) {
      let f = target;
      while (f && !(f.tabIndex >= 0)) f = above(f);
      if (f) focus(f);
      else leave();
    }
    await pause();
    if (!target.isConnected) return false;
    fire(target, PointerEvent, "pointerup", pointer);
    if (mouse) fire(target, MouseEvent, "mouseup", at);
    if (target.isConnected) fire(target, PointerEvent, "click", pointer);
    return true;
  };
  // Where the mouse would be, and what it would touch.
  const aim = (el) => {
    const middle = () => {
      const r = [...el.getClientRects()].find((b) => b.width > 0 && b.height > 0) ?? el.getBoundingClientRect();
      return [r.x + r.width / 2, r.y + r.height / 2];
    };
    let [x, y] = middle();
    const hit = () => {
      let h = document.elementFromPoint(x, y);
      for (let deep; h?.shadowRoot && (deep = h.shadowRoot.elementFromPoint(x, y)) && deep !== h; ) h = deep;
      return h;
    };
    let under = hit();
    if (!under || !inside(under, el)) {
      el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      [x, y] = middle();
      under = hit();
    }
    return { x, y, under };
  };

  // For what is in a frame: the page around it must not hide it.
  if (todo === "reach") {
    const frame = window[child]?.length === undefined ? null : [...document.querySelectorAll("iframe")].find((f) => f.contentWindow === window[child]);
    const under = frame && aim(frame).under;
    return { done: !!under && inside(under, frame), next: memory.next };
  }
  if (todo === "file" || todo === "take") {
    if (el.type !== "file") return fail(`element ${element} is not a file field`);
    if (disabled(el)) return fail(`element ${element} is disabled`, true);
    // The element itself, for the browser to give it the file.
    return todo === "take" ? el : { done: true, next: memory.next };
  }

  const FIXED = ["date", "time", "month", "week", "datetime-local", "range", "color"];
  const set = (target, text) => {
    const proto = { input: HTMLInputElement, textarea: HTMLTextAreaElement, select: HTMLSelectElement }[target.localName].prototype;
    // As the frameworks watch the property of the element itself.
    Object.getOwnPropertyDescriptor(proto, "value").set.call(target, text);
    fire(target, Event, "input", { cancelable: false });
    fire(target, Event, "change", { cancelable: false });
  };

  if (todo === "click") {
    if ((el.control ?? el).type === "file") return fail("to give it a file of the project, use fill on the file field, with the path of the file");
    if (disabled(el)) return fail(`element ${element} is disabled`, true);
    const { x, y, under } = aim(el);
    const label = under && [...(el.labels ?? [])].some((l) => inside(under, l));
    // Often hidden under a drawing made for it.
    const small = ["checkbox", "radio"].includes(el.type) && under && inside(under, el.parentElement);
    if (!small && !label && !(under && inside(under, el))) return fail(under ? `element ${element} is covered by ${describe(under)}` : `element ${element} is not seen`, true);
    // A card may have a button in its middle: it was not the one agreed to.
    let own = under && inside(under, el);
    for (let u = under; own && u !== el; u = above(u)) if (kindOf(u)) own = false;
    if (!(await click(own ? under : el, x, y))) return fail(`element ${element} went away before the click, look at the page again`);
  } else if (todo === "fill") {
    if (disabled(el) || el.readOnly) return fail(`element ${element} cannot be changed`, true);
    if (el.localName === "select") {
      const options = [...el.options].filter((o) => !o.disabled);
      const chosen = options.find((o) => clean(o.text) === clean(value)) ?? options.find((o) => o.value === value);
      if (!chosen) return fail(`no such choice in the list. Choices: ${options.slice(0, LIMITS.options).map((o) => JSON.stringify(cut(clean(o.text), LIMITS.name))).join(", ")}${options.length > LIMITS.options ? ", …" : ""}`, true);
      focus(el);
      set(el, chosen.value);
    } else if (el.localName === "input" && FIXED.includes(el.type)) {
      // Tried elsewhere first: a refused value would empty the field.
      const trial = el.cloneNode();
      trial.value = value;
      if (value && (["range", "color"].includes(el.type) ? trial.value !== value.toLowerCase() : !trial.value)) return fail(`this ${el.type} field does not take this value`);
      focus(el);
      set(el, value);
    } else if (el.localName === "textarea" || (el.localName === "input" && / field$/.test(kindOf(el)) && el.type !== "file")) {
      const before = el.value;
      focus(el);
      if (active() !== el) return fail(`element ${element} cannot be used now`);
      el.select();
      // As if it was typed: the editors and the undo of the page follow, and the browser says
      // "change" once the field is left.
      if (value === "" ? el.value !== "" && !document.execCommand("delete") : !document.execCommand("insertText", false, value)) set(el, value);
      if (value && !el.value) {
        set(el, before);
        return fail("this field does not take this text");
      }
    } else if (el.isContentEditable) {
      focus(el);
      if (active() !== el) return fail(`element ${element} cannot be used now`);
      getSelection().selectAllChildren(el);
      document.execCommand(value === "" ? "delete" : "insertText", false, value);
    } else return fail(`element ${element} is not a field, click it instead`);
  } else if (todo === "press") {
    if (el) focus(el);
    const target = active() ?? document.body;
    if (el ? target !== el && !el.shadowRoot?.contains(target) : target !== document.body) return fail(el ? `element ${element} does not take the keyboard, click it instead` : "another element is active now");
    const code = { Enter: 13, Escape: 27, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 }[value];
    const key = { key: value, code: value, keyCode: code, which: code };
    // What the browser does by itself with a real key.
    if (fire(target, KeyboardEvent, "keydown", key)) {
      if (value === "Enter" && target.localName === "textarea") document.execCommand("insertText", false, "\n");
      else if (value === "Enter" && target.isContentEditable) document.execCommand("insertParagraph");
      else if (value === "Enter" && target.localName === "input" && target.form) {
        // The browser says "change" before it sends.
        leave();
        focus(target);
        if (!target.form) return fail("the page took the field away before it was sent, look at the page again");
        const send = [...target.form.elements].find((e) => e.type === "submit" || e.type === "image");
        if (send) send.click();
        else target.form.requestSubmit();
      } else if (value === "Enter" && ["button", "a", "summary"].includes(target.localName)) target.click();
      else if (value === "Escape") {
        const open = [...document.querySelectorAll("dialog:modal")].at(-1);
        if (open && fire(open, Event, "cancel", { bubbles: false })) open.close();
      }
    }
    if (target.isConnected) fire(target, KeyboardEvent, "keyup", key);
  } else if (todo === "scroll") {
    let box = el ?? document.elementFromPoint(innerWidth / 2, innerHeight / 2);
    const root = document.scrollingElement;
    while (box && box !== root && !(box.scrollHeight > box.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(box).overflowY))) box = above(box);
    box ??= root;
    const from = box.scrollTop;
    box.scrollBy({ top: (value === "up" ? -0.8 : 0.8) * box.clientHeight, behavior: "instant" });
    if (box.scrollTop === from) return fail(`it cannot scroll further ${value}`);
  }
  return { done: true, next: memory.next };
}
