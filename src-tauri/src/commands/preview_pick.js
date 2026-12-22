// Runs in the page shown by the preview: the user points at an element and clicks it.
// The answer waits in `window.__krynPick` until Kryn reads it.
(on) => {
  window.__krynPick?.stop();
  if (!on) return void delete window.__krynPick;

  const LIMITS = { html: 4000, text: 400, name: 200, parts: 8 };
  const cut = (s, n) => (s.length > n ? s.slice(0, n) + "…" : s);
  const frame = document.createElement("div");
  frame.style.cssText =
    "all:initial;position:fixed;z-index:2147483647;pointer-events:none;box-sizing:border-box;border:2px solid #3b82f6;background:rgba(59,130,246,.18);display:none";
  document.documentElement.append(frame);
  let state = "waiting";
  let element = null;
  let aimed = null;

  // Inside the components too (shadow DOM).
  const under = (e) => {
    const t = e.composedPath()[0];
    return t instanceof Element ? t : null;
  };

  const selectorOf = (el) => {
    const parts = [];
    for (let e = el; e && parts.length < LIMITS.parts; e = e.parentElement) {
      if (e.id) {
        parts.unshift("#" + CSS.escape(e.id));
        break;
      }
      const tag = e.localName;
      const same = e.parentElement ? [...e.parentElement.children].filter((x) => x.localName === tag) : [];
      parts.unshift(same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(e) + 1})` : tag);
    }
    return cut(parts.join(" > "), LIMITS.name * 2);
  };

  // What the development builds of the frameworks say about where the element is written.
  const sourceOf = (el) => {
    for (let e = el; e; e = e.parentElement) {
      const svelte = e.__svelte_meta?.loc;
      if (svelte?.file) return `${svelte.file}:${svelte.line}`;
      const vue = e.__vueParentComponent?.type?.__file;
      if (vue) return vue;
    }
    return null;
  };
  const componentsOf = (el) => {
    const key = Object.keys(el).find((k) => k.startsWith("__reactFiber$"));
    const names = [];
    for (let f = key && el[key]; f && names.length < LIMITS.parts; f = f.return) {
      const name = f.type?.displayName ?? f.type?.name;
      if (typeof f.type !== "string" && name) names.push(cut(String(name), 60));
    }
    return names;
  };

  const describe = (el) => {
    const box = el.getBoundingClientRect();
    const css = getComputedStyle(el);
    const styles = {};
    for (const k of ["display", "position", "color", "background-color", "font-size", "font-weight", "margin", "padding", "border-radius"])
      styles[k] = css.getPropertyValue(k);
    const attempt = (f, none) => {
      try {
        return f();
      } catch {
        return none;
      }
    };
    const source = attempt(() => sourceOf(el), null);
    return {
      url: cut(location.href, 500),
      selector: selectorOf(el),
      source: source && cut(String(source), LIMITS.name * 2),
      components: attempt(() => componentsOf(el), []),
      text: cut((el.innerText ?? el.textContent ?? "").trim(), LIMITS.text),
      html: cut(el.outerHTML, LIMITS.html),
      width: Math.round(box.width),
      height: Math.round(box.height),
      viewport: `${innerWidth} x ${innerHeight}`,
      styles,
    };
  };

  const move = (e) => {
    aimed = under(e);
    if (!aimed) return;
    const b = aimed.getBoundingClientRect();
    Object.assign(frame.style, { display: "block", left: b.left + "px", top: b.top + "px", width: b.width + "px", height: b.height + "px" });
  };
  const block = (e) => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  const click = (e) => {
    block(e);
    const el = under(e) ?? aimed;
    if (!el) return;
    element = describe(el);
    end("picked");
  };
  const keydown = (e) => {
    if (e.key !== "Escape") return;
    block(e);
    end("cancelled");
  };
  // The page must not react to the click that chooses.
  const handlers = { pointermove: move, click, keydown, pointerdown: block, pointerup: block, mousedown: block, mouseup: block };
  const end = (how) => {
    state = how;
    frame.remove();
    for (const [k, h] of Object.entries(handlers)) removeEventListener(k, h, true);
  };
  for (const [k, h] of Object.entries(handlers)) addEventListener(k, h, true);

  window.__krynPick = { stop: () => end("cancelled"), answer: () => ({ state, element }) };
}
