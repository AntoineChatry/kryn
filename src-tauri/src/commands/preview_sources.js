// Runs in the page shown by the preview, with its rights only: in these texts, the places in
// the code served (`http://…/App.tsx:20:7`) become those of the source files (`src/App.tsx:12:3`)
// when the server gives a source map. What cannot be read stays as it is.
async (texts) => {
  const PLACE = /(https?:\/\/[^\s()]+?):(\d+):(\d+)/g;
  const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const here = location.href.split("#")[0];

  const numbers = (segment) => {
    const out = [];
    let value = 0;
    let shift = 0;
    for (const c of segment) {
      const d = DIGITS.indexOf(c);
      value += (d & 31) * 2 ** shift;
      shift += 5;
      if (d & 32) continue;
      out.push(value % 2 ? -(value - 1) / 2 : value / 2);
      value = shift = 0;
    }
    return out;
  };

  // Lines and columns from 0.
  const locate = (map, line, column) => {
    if (map.sections) {
      const s = map.sections.findLast(({ offset: o }) => o.line < line || (o.line === line && o.column <= column));
      return s ? locate(s.map, line - s.offset.line, column - (line === s.offset.line ? s.offset.column : 0)) : null;
    }
    const rows = map.mappings.split(";");
    let [source, sourceLine, sourceColumn] = [0, 0, 0];
    let found = null;
    for (let row = 0; row <= line && row < rows.length; row++) {
      let at = 0;
      for (const segment of rows[row].split(",")) {
        if (!segment) continue;
        const n = numbers(segment);
        at += n[0];
        if (n.length > 1) [source, sourceLine, sourceColumn] = [source + n[1], sourceLine + n[2], sourceColumn + n[3]];
        if (row === line && at <= column) found = n.length > 1 ? { source, line: sourceLine, column: sourceColumn } : null;
      }
    }
    return found && { file: (map.sourceRoot ?? "") + map.sources[found.source], line: found.line, column: found.column };
  };

  const nameOf = (file, base) => {
    const full = /^[a-z][a-z\d+.-]*:/i.test(file) ? file : new URL(file, base).href;
    const own = full.startsWith(location.origin + "/") ? full.slice(location.origin.length + 1) : full;
    return own.replace(/^webpack:\/\/[^/]*\/(\.\/)?/, "").replace(/^turbopack:\/\/\/?(\[project\]\/)?/, "").replace(/\?.*$/, "");
  };

  // As the page got them: the server may have changed them since.
  const get = (url) => fetch(url, { cache: "force-cache" });
  const maps = new Map();
  const mapOf = (url) => {
    if (!maps.has(url))
      maps.set(
        url,
        (async () => {
          // Another site would refuse, and the refusal be one more error of the console.
          if (url === here || new URL(url).origin !== location.origin || url.includes("/node_modules/")) return null;
          const link = [...(await (await get(url)).text()).matchAll(/^\/\/[#@] sourceMappingURL=(\S+)/gm)].at(-1)?.[1];
          if (!link) return null;
          const at = new URL(link, url);
          if (at.protocol !== "data:" && at.origin !== location.origin) return null;
          return { map: await (await get(at)).json(), base: at.protocol === "data:" ? url : at.href };
        })().catch(() => null),
      );
    return maps.get(url);
  };

  const places = new Map();
  for (const [place, url, line, column] of texts.flatMap((t) => [...t.matchAll(PLACE)])) {
    if (places.has(place)) continue;
    const read = await mapOf(url);
    try {
      const to = read && locate(read.map, line - 1, column - 1);
      places.set(place, to ? `${nameOf(to.file, read.base)}:${to.line + 1}:${to.column + 1}` : place);
    } catch {
      places.set(place, place);
    }
  }
  return texts.map((t) => t.replace(PLACE, (place) => places.get(place)));
}
