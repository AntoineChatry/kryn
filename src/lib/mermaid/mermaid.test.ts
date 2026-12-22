import { describe, expect, it } from "vitest";
import { draw } from ".";
import { generics, parseClasses } from "./classes";
import { parseEntities } from "./er";
import { parseFlow, parseStyle } from "./flow";
import { layoutGantt, parseGantt } from "./gantt";
import type { Graph } from "./graph";
import { type Box, type Layout, layoutGraph, type Measure } from "./layout";
import { layoutMindmap, parseMindmap } from "./mindmap";
import { layoutPie, parsePie } from "./pie";
import { layoutSequence, parseSequence } from "./sequence";
import { parseStates } from "./state";
import { layoutTimeline, parseTimeline } from "./timeline";

const measure: Measure = (text) => text.length * 7;
const ends = (g: Graph) => g.edges.map((e) => `${e.from}>${e.to}`);
const node = (g: Graph, id: string) => g.nodes.find((n) => n.id === id);

const centered = (b: Box): Box => ({ ...b, x: b.x - b.w / 2, y: b.y - b.h / 2 });
const overlap = (a: Box, b: Box) =>
  a.x + a.w > b.x + 0.5 && b.x + b.w > a.x + 0.5 && a.y + a.h > b.y + 0.5 && b.y + b.h > a.y + 0.5;
const within = (a: Box, b: Box) =>
  a.x >= b.x - 0.5 && a.y >= b.y - 0.5 && a.x + a.w <= b.x + b.w + 0.5 && a.y + a.h <= b.y + b.h + 0.5;

const random = (seed: number) => (n: number) => (seed = (seed * 48271) % 2147483647) % n;

/** What is wrong in the geometry of a drawing. */
function faults(graph: Graph, layout: Layout): string[] {
  const out: string[] = [];
  const parents = new Map(graph.groups.map((g) => [g.id, g.parent]));
  const chain = (g: string | null): string[] => (g === null ? [] : [g, ...chain(parents.get(g) ?? null)]);
  const all = { x: 0, y: 0, w: layout.width, h: layout.height };
  const nodes = layout.nodes.map((n) => ({ id: n.node.id, in: chain(n.node.group), box: centered(n) }));
  const labels = layout.edges.flatMap((e, i) =>
    e.label ? [{ id: `label ${i}`, box: centered({ x: e.label.x, y: e.label.y, w: e.label.w, h: e.label.lines.length * 18 }) }] : [],
  );
  const solid = [...nodes, ...labels];
  solid.forEach((a, i) => solid.slice(i + 1).forEach((b) => overlap(a.box, b.box) && out.push(`${a.id} on ${b.id}`)));
  for (const s of solid) if (!within(s.box, all)) out.push(`${s.id} outside`);
  for (const { group, ...box } of layout.groups) {
    if (!within(box, all)) out.push(`${group.id} outside`);
    for (const n of nodes) {
      if (n.in.includes(group.id) ? !within(n.box, box) : overlap(n.box, box)) out.push(`${n.id} and frame ${group.id}`);
    }
    for (const { group: other, ...b } of layout.groups) {
      if (group === other || chain(group.id).includes(other.id)) continue;
      if (chain(other.id).includes(group.id) ? !within(b, box) : overlap(b, box)) out.push(`frames ${group.id}, ${other.id}`);
    }
  }
  if (/NaN|Infinity/.test(JSON.stringify(layout)) || layout.edges.some((e) => /NaN|Infinity/.test(e.path))) out.push("not a number");
  return out;
}

describe("flowchart", () => {
  it("reads shapes, chains, labels and lengths", () => {
    const g = parseFlow(`---
title: x
---
%% a comment
graph LR; A[Start] --> B{"Is it (ok)?"} -->|yes| C([End]); B -- no way --> D[(Data)]
  A-.->E((c)) & F{{h}}
  E == thick ==> F ---- G[/api/users]
  B -. "a -- b" .-> H>flag]
  H x--x I o--o J <--> K ~~~ L
`);
    expect(g.direction).toBe("LR");
    expect(ends(g)).toEqual(["A>B", "B>C", "B>D", "A>E", "A>F", "E>F", "F>G", "B>H", "H>I", "I>J", "J>K", "K>L"]);
    expect(g.edges.map((e) => e.label)).toEqual(["", "yes", "no way", "", "", "thick", "", "a -- b", "", "", "", ""]);
    expect(g.edges.map((e) => e.line)).toContain("hidden");
    expect(g.edges[6]!.length).toBe(2);
    expect([g.edges[8]!.start, g.edges[9]!.end, g.edges[10]!.start]).toEqual(["cross", "circle", "arrow"]);
    expect(node(g, "B")).toMatchObject({ label: "Is it (ok)?", shape: "diamond" });
    expect(node(g, "G")).toMatchObject({ label: "/api/users", shape: "rect" });
    expect(["C", "D", "E", "F", "H"].map((id) => node(g, id)!.shape)).toEqual(["stadium", "cylinder", "circle", "hexagon", "flag"]);
  });

  it("reads ids with dashes, tight arrows, entities and line breaks", () => {
    const g = parseFlow('flowchart TD\nmy-node-->b.c--text-->É1["a#quot;b;<br/>c &lt;T&gt;"]\nx@{ shape: diam, label: "Why?" }');
    expect(ends(g)).toEqual(["my-node>b.c", "b.c>É1"]);
    expect(g.edges[1]!.label).toBe("text");
    expect(node(g, "É1")!.label).toBe('a"b;\nc <T>');
    expect(node(g, "x")).toMatchObject({ shape: "diamond", label: "Why?" });
  });

  it("reads subgraphs, also as the end of a link", () => {
    const g = parseFlow(`flowchart TB
      A --> one
      subgraph one [First one]
        direction LR
        A1 --> A2
        subgraph "Inner part"
          B1
        end
      end
      subgraph empty
      end
      one --> empty`);
    expect(g.groups).toEqual([
      { id: "one", title: "First one", parent: null, direction: "LR" },
      { id: "Inner part", title: "Inner part", parent: "one" },
    ]);
    expect(g.nodes.map((n) => [n.id, n.group])).toEqual([["A", null], ["A1", "one"], ["A2", "one"], ["B1", "Inner part"], ["empty", null]]);
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("reads classes and keeps only plain colours", () => {
    const g = parseFlow(`graph TD
      A:::hot --> B
      classDef hot fill:#f96,stroke:#333,stroke-width:4px
      classDef cold fill:url(https://x.test/a)
      class B cold
      style B color:red;`);
    expect(node(g, "A")!.style).toEqual({ fill: "#f96", stroke: "#333", color: "#111111" });
    expect(node(g, "B")!.style).toEqual({ color: "#ff0000" });
    expect(parseStyle("fill:#003")).toEqual({ fill: "#003", color: "#ffffff" });
  });

  it("gives up on what it does not read", () => {
    for (const code of [
      "graph TD\nA -->", "graph TD\nA[open --> B", "graph TD\nsubgraph x\nA", "graph TD\nend", "graph TD\nA ?? B",
      "graph TD\nsubgraph s\nA --> s\nend", "graph TD", "", "gitGraph\ncommit",
    ]) expect(draw(code, measure), code).toBeNull();
  });

  it("puts each direction the right way", () => {
    const at = (dir: string) => {
      const [a, b] = layoutGraph(parseFlow(`graph ${dir}\nA-->B`), measure).nodes;
      return [Math.sign(b!.x - a!.x), Math.sign(b!.y - a!.y)].map((n) => n + 0);
    };
    expect(["TD", "BT", "LR", "RL"].map(at)).toEqual([[0, 1], [0, -1], [1, 0], [-1, 0]]);
  });

  it("draws cycles, loops and double links", () => {
    for (const dir of ["TD", "LR", "BT", "RL"]) {
      const g = parseFlow(`graph ${dir}\nA-->B-->C-->A\nB-->|again|B\nA-->|x|C\nC-->B`);
      const layout = layoutGraph(g, measure);
      expect(layout.edges).toHaveLength(6);
      expect(faults(g, layout)).toEqual([]);
    }
  });

  it("never puts a box on another, whatever the diagram", () => {
    const rnd = random(7);
    let drawn = 0;
    for (let k = 0; k < 400; k++) {
      const count = 2 + rnd(14);
      const groups = rnd(5);
      const lines = [`flowchart ${["TD", "LR", "BT", "RL"][k % 4]}`];
      for (let g = 0; g < groups; g++) {
        lines.push(`subgraph G${g}[${"title ".repeat(1 + rnd(5))}]`);
        for (let i = 0; i <= rnd(4); i++) lines.push(`N${rnd(count)}`);
        if (rnd(3) === 0) lines.push(`direction ${rnd(2) ? "LR" : "TB"}`);
        if (rnd(2)) lines.push("end");
      }
      while (lines.filter((l) => l.startsWith("sub")).length > lines.filter((l) => l === "end").length) lines.push("end");
      for (let e = 0; e < count * 1.4; e++) {
        const end = () => (groups && rnd(8) === 0 ? `G${rnd(groups)}` : `N${rnd(count)}`);
        lines.push(`${end()} -->${rnd(3) ? "" : `|${"word ".repeat(1 + rnd(4))}|`} ${end()}`);
      }
      const code = lines.join("\n");
      const g = parseFlow(code);
      let layout: Layout;
      try {
        layout = layoutGraph(g, measure);
      } catch {
        continue; // A link between a frame and what it holds, for instance.
      }
      drawn++;
      expect(faults(g, layout), code).toEqual([]);
    }
    expect(drawn).toBeGreaterThan(200);
  });

  it("stays quick at its largest size and refuses more", () => {
    const code = (n: number) => `graph TD\n${Array.from({ length: n }, (_, i) => `N${i}-->N${(i * 7 + 3) % n}\nN${i}-->N${(i * 3 + 1) % n}`).join("\n")}`;
    const start = performance.now();
    draw(code(100), measure);
    expect(performance.now() - start).toBeLessThan(3000);
    expect(draw(code(200), measure)).toBeNull();
  });
});

describe("styles of links and classes", () => {
  it("colours the links by their numbers", () => {
    const g = parseFlow("graph TD\nA --> B & C\nB --> D\nlinkStyle default stroke:#333\nlinkStyle 1,2 stroke:#ff3,stroke-width:4px,color:red;\nlinkStyle 0 stroke:url(x)");
    expect(g.edges.map((e) => /#\w+/.exec(e.color!)![0])).toEqual(["#333", "#ff3", "#ff3"]);
    expect(draw("graph TD\nA-->B\nlinkStyle x stroke:red", measure)).toBeNull();
  });

  it("reads the styles of the classes", () => {
    const g = parseClasses(`classDiagram
      class A:::hot {
        +x
      }
      B:::hot
      A --> C
      C --> D
      cssClass "C, D" cold
      style D fill:#fff
      classDef hot fill:#f96
      classDef cold stroke:#00f,color:url(x)`);
    expect(["A", "B", "C", "D"].map((id) => node(g, id)!.style)).toEqual([
      { fill: "#f96", color: "#111111" }, { fill: "#f96", color: "#111111" }, { stroke: "#00f" }, { stroke: "#00f", fill: "#fff", color: "#111111" },
    ]);
    expect(node(g, "A")!.sections![0]).toEqual(["+x"]);
  });
});

describe("direction of a frame", () => {
  const at = (l: Layout, id: string) => l.nodes.find((n) => n.node.id === id)!;

  it("is followed if nothing outside is linked to what it holds", () => {
    const code = (link: string) => `graph TD
      subgraph S[A title]
        direction LR
        A --> B
        subgraph T
          direction TB
          C --> D
        end
        B --> T
      end
      X --> S
      ${link}`;
    const g = parseFlow(code(""));
    const l = layoutGraph(g, measure);
    expect(faults(g, l)).toEqual([]);
    expect(at(l, "A").y).toBe(at(l, "B").y);
    expect(at(l, "C").x).toBe(at(l, "D").x);
    expect(at(l, "X").y).toBeLessThan(at(l, "A").y);
    const linked = parseFlow(code("X --> B"));
    const turned = layoutGraph(linked, measure);
    expect(faults(linked, turned)).toEqual([]);
    expect(at(turned, "A").y).toBeLessThan(at(turned, "B").y);
  });
});

describe("state diagram", () => {
  it("reads states, texts, starts, ends and composite states", () => {
    const g = parseStates(`stateDiagram-v2
      direction LR
      [*] --> Still
      Still-->Moving : go: now %% why
      state "A long name" as Moving
      Still : Not moving
      Moving --> Moving : faster
      Moving --> Crash
      state Crash {
        [*] --> hit
        hit --> [*]
        state Deep {
          x
        }
      }
      state Empty {}
      Crash --> [*]`);
    expect(g.direction).toBe("LR");
    expect(ends(g)).toEqual([
      "\nstart>Still", "Still>Moving", "Moving>Moving", "Moving>Crash", "Crash\nstart>hit", "hit>Crash\nend", "Crash>\nend",
    ]);
    expect(g.edges[1]).toMatchObject({ label: "go: now", end: "arrow", line: "solid" });
    expect(node(g, "Still")).toMatchObject({ label: "Not moving", shape: "round" });
    expect(node(g, "Moving")!.label).toBe("A long name");
    expect(node(g, "Crash\nstart")).toMatchObject({ shape: "startcircle", label: "", group: "Crash" });
    expect(node(g, "\nend")).toMatchObject({ shape: "endcircle", group: null });
    expect(g.groups.map((b) => [b.id, b.parent])).toEqual([["Crash", null], ["Deep", "Crash"]]);
    expect(node(g, "Empty")).toMatchObject({ shape: "round", group: null });
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("reads choices, forks, notes and styles", () => {
    const g = parseStates(`stateDiagram
      hide empty description
      classDef bad fill:#f00,font-weight:bold
      state c <<choice>>
      state f [[fork]]
      A:::bad --> c
      c --> f: if n < 0
      f --> B
      f --> C
      class B, C bad
      note right of A : One line
      note left of B
        Two
        lines
      end note`);
    expect(["c", "f"].map((id) => [node(g, id)!.shape, node(g, id)!.label])).toEqual([["diamond", ""], ["bar", ""]]);
    expect(["A", "B", "C"].map((id) => node(g, id)!.style?.fill)).toEqual(["#f00", "#f00", "#f00"]);
    expect(["note 1", "note 2"].map((id) => node(g, id)!.label)).toEqual(["One line", "Two\nlines"]);
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("puts what runs side by side in frames of its own", () => {
    const g = parseStates(`stateDiagram-v2
      [*] --> Active
      state Active {
        [*] --> A
        A --> B : x
        --
        [*] --> C
        --
      }`);
    expect(g.groups.map((b) => [b.id, b.parent, b.dashed, b.title])).toEqual([
      ["Active", null, undefined, "Active"], ["Active\n1", "Active", true, ""], ["Active\n2", "Active", true, ""],
    ]);
    expect(["Active\nstart", "A", "Active\n2\nstart", "C"].map((id) => node(g, id)!.group)).toEqual(["Active\n1", "Active\n1", "Active\n2", "Active\n2"]);
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("gives up on what it does not read", () => {
    for (const s of [
      "A -->", "A --> B --> C", "state A {\nB", "}", "--", "A -> B", "note right of A\ntext", "note on A : x", "A[x] --> B",
      "state A {\nx\n}\nstate B {\nx\n}", "state A {\nA --> x\n}", "state A {\nx --> A\n}", "state A {\nB\n}\nstate A {\nC\n}", "",
    ]) expect(draw(`stateDiagram-v2\n${s}`, measure), s).toBeNull();
  });

  it("never puts a box on another, whatever the diagram", () => {
    const rnd = random(11);
    let drawn = 0;
    for (let k = 0; k < 300; k++) {
      const lines = ["stateDiagram-v2", `direction ${["TB", "LR", "BT", "RL"][k % 4]}`];
      const fill = (name: string, deep: number) => {
        const count = 1 + rnd(5);
        const id = () => (rnd(5) ? `${name}${rnd(count)}` : "[*]");
        for (let i = 0; i <= count; i++) lines.push(`${id()} --> ${id()}${rnd(3) ? "" : ` : ${"word ".repeat(1 + rnd(4))}`}`);
        if (rnd(3) === 0) lines.push(`${name}9 --> ${name}8`, `note left of ${name}9 : ${"note ".repeat(1 + rnd(9))}`);
        if (rnd(4) === 0) lines.push(`state ${name}f <<fork>>`, `${name}f --> ${name}0`, `${name}f --> ${name}1`);
        if (deep && rnd(2) === 0) {
          lines.push(`state ${name}0 {`);
          if (rnd(2)) lines.push(`direction ${rnd(2) ? "LR" : "TB"}`);
          fill(`${name}0`, deep - 1);
          if (rnd(3) === 0) {
            lines.push("--");
            fill(`${name}z`, 0);
          }
          lines.push("}");
        }
      };
      fill("S", 2);
      const code = lines.join("\n");
      const g = parseStates(code);
      let layout: Layout;
      try {
        layout = layoutGraph(g, measure);
      } catch {
        continue;
      }
      drawn++;
      expect(faults(g, layout), code).toEqual([]);
    }
    expect(drawn).toBeGreaterThan(250);
  });
});

describe("entity diagram", () => {
  it("reads relations in signs and in words", () => {
    const g = parseEntities(`erDiagram
      CUSTOMER ||--o{ ORDER : places
      ORDER||--|{LINE-ITEM : "is made of"
      CUSTOMER }|..|{ DELIVERY-ADDRESS : uses
      "Big car" |o--o| p : has
      CAR 1 to zero or more NAMED-DRIVER : allows
      PERSON many(0) optionally to 0+ NAMED-DRIVER : is
      M only one to one or many N : x
      N |o--o{ N : parent`);
    expect(ends(g)).toEqual([
      "CUSTOMER>ORDER", "ORDER>LINE-ITEM", "CUSTOMER>DELIVERY-ADDRESS", "Big car>p", "CAR>NAMED-DRIVER", "PERSON>NAMED-DRIVER", "M>N", "N>N",
    ]);
    expect(g.edges.map((e) => [e.start, e.line, e.end])).toEqual([
      ["one", "solid", "zeroMany"], ["one", "solid", "oneMany"], ["oneMany", "dotted", "oneMany"], ["zeroOne", "solid", "zeroOne"],
      ["one", "solid", "zeroMany"], ["zeroMany", "dotted", "zeroMany"], ["one", "solid", "oneMany"], ["zeroOne", "solid", "zeroMany"],
    ]);
    expect(g.edges[1]!.label).toBe("is made of");
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("reads attributes, other names and styles", () => {
    const g = parseEntities(`erDiagram
      direction LR
      p["Customer account"]:::hot {
        string driversLicense PK "The {license} #"
        string(99) firstName "Only 99"
        decimal(10,2) price
        string[] parts
        List~int~ *id pk, FK
      }
      CAR { int id PK string make }
      ALONE
      EMPTY {}
      classDef hot fill:#f96
      style ALONE stroke:#333`);
    expect(node(g, "p")).toMatchObject({ label: "Customer account", style: { fill: "#f96" } });
    expect(node(g, "p")!.rows).toEqual([
      ["string", "driversLicense", "PK", "The {license} #"], ["string(99)", "firstName", "", "Only 99"], ["decimal(10,2)", "price", "", ""],
      ["string[]", "parts", "", ""], ["List<int>", "*id", "PK, FK", ""],
    ]);
    expect(node(g, "CAR")!.rows).toEqual([["int", "id", "PK", ""], ["string", "make", "", ""]]);
    expect(node(g, "ALONE")!.style).toEqual({ stroke: "#333" });
    expect(node(g, "EMPTY")!.rows).toEqual([]);
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("gives up on what it does not read", () => {
    for (const s of [
      "A ||--o{", "A |--o{ B : x", "A {\nint id", "A {\nint\n}", "A {\nint id\n} B", "A {\nint id PK FK\n}", "A to B : x", "A B", "A ||--o{ B x", "",
      "A |o--o{ A : x\nA ||--|| A : y",
    ]) expect(draw(`erDiagram\n${s}`, measure), s).toBeNull();
  });

  it("never puts a box on another, nor a mark on another", () => {
    const rnd = random(5);
    const cards = ["||", "o{", "|{", "o|"];
    let drawn = 0;
    for (let k = 0; k < 200; k++) {
      const count = 2 + rnd(9);
      const lines = ["erDiagram", `direction ${["TB", "LR", "BT", "RL"][k % 4]}`];
      for (let n = 0; n < count; n++) if (rnd(2)) lines.push(`E${n} {`, ...Array.from({ length: rnd(6) }, (_, i) => `string f${i} "${"word ".repeat(rnd(12))}"`), "}");
      for (let e = 0; e < count * 1.5; e++) lines.push(`E${rnd(count)} ||--${cards[rnd(4)]} E${rnd(count)} : ${rnd(2) ? "has" : '""'}`);
      const code = lines.join("\n");
      const g = parseEntities(code);
      let layout: Layout;
      try {
        layout = layoutGraph(g, measure);
      } catch {
        continue; // Two different loops on one entity.
      }
      drawn++;
      expect(faults(g, layout), code).toEqual([]);
      const marks = layout.edges.flatMap((e) => [e.start, e.end]);
      const close = marks.filter((a, i) => marks.some((b, j) => j > i && Math.hypot(a.x - b.x, a.y - b.y) < 14));
      expect(close, code).toEqual([]);
    }
    expect(drawn).toBeGreaterThan(150);
  });
});

describe("pie", () => {
  it("reads the title, the values and what to show", () => {
    expect(parsePie('pie showData title Pets here\n  "Dogs" : 386\n  \'Cats\': 85.5\n%% no\n"Rats":0')).toEqual({
      title: "Pets here", showData: true,
      slices: [{ label: "Dogs", value: 386, raw: "386" }, { label: "Cats", value: 85.5, raw: "85.5" }, { label: "Rats", value: 0, raw: "0" }],
    });
    expect(parsePie('pie\ntitle Later\n"a" : 1')).toMatchObject({ title: "Later", showData: false });
  });

  it("shares the circle by the values, clockwise from the top", () => {
    const l = layoutPie(parsePie('pie\n"a" : 1\n"b" : 1\n"c" : 2'), measure);
    expect(l.slices.map((s) => s.row.share)).toEqual(["25%", "25%", "50%"]);
    const ends = l.slices.map((s) => /A.* (\S+) (\S+)Z$/.exec(s.path)!.slice(1).map(Number));
    const [x, y] = [ends[1]![0]!, ends[0]![1]!];
    expect(ends).toEqual([[x + 105, y], [x, y + 105], [x, y - 105]]);
    expect(l.slices[0]!.row.value).toBe("");
    const one = layoutPie(parsePie('pie showData\n"a" : 3\n"b" : 0'), measure);
    expect(one.slices.map((s) => [s.row.value, s.row.share])).toEqual([["3", "100%"], ["0", "0%"]]);
    expect(one.slices[1]!.path).toBe("");
  });

  it("keeps the shares beside the slices apart", () => {
    const rnd = random(3);
    for (let k = 0; k < 200; k++) {
      const code = `pie\n${Array.from({ length: 1 + rnd(12) }, (_, i) => `"part ${i}" : ${1 + rnd(rnd(3) ? 30 : 900)}`).join("\n")}`;
      const l = layoutPie(parsePie(code), measure);
      const marks = l.slices.flatMap(({ mark: m }) => (m ? [centered({ ...m, h: 14 })] : []));
      marks.forEach((a, i) => marks.slice(i + 1).forEach((b) => expect(overlap(a, b), code).toBe(false)));
      for (const m of marks) expect(within(m, { x: 0, y: 0, w: l.columns.square, h: l.height }), code).toBe(true);
    }
  });

  it("gives up on what it does not read", () => {
    const many = Array.from({ length: 13 }, (_, i) => `"${i}" : 1`).join("\n");
    for (const s of ["", '"a" : -1', '"a" : x', 'a : 1', '"a" 1', '"a" : 0', '"a" : 1%', many]) expect(draw(`pie\n${s}`, measure), s).toBeNull();
  });
});

describe("mindmap", () => {
  it("reads the tree by its indents, and the shapes", () => {
    const root = parseMindmap(`mindmap
  root((Kryn))
    Origins
      Long history
      ::icon(fa fa-book)
      Popular[A square]
     Odd indent
    id1("Quoted (text)")
    ))Bang((
    :::urgent large
    )Cloud(
    {{Six<br/>sides}}
    Storage (S3)`);
    const show = (b: typeof root): unknown => (b.children.length ? [b.label, b.shape, b.children.map(show)] : `${b.label} ${b.shape}`);
    expect(show(root)).toEqual(["Kryn", "circle", [
      ["Origins", "round", ["Long history round", "A square rect", "Odd indent round"]],
      "Quoted (text) round", "Bang hexagon", "Cloud stadium", "Six\nsides hexagon", "Storage (S3) round",
    ]]);
  });

  it("gives up on what it does not read", () => {
    for (const s of ["", "  a\n  b", "a[open", "  a\n    b[x] y", '  a["`two\n    lines`"]', "::icon(x)"]) expect(draw(`mindmap\n${s}`, measure), s).toBeNull();
  });

  it("never puts a box on another, whatever the tree", () => {
    const rnd = random(9);
    for (let k = 0; k < 200; k++) {
      let deep = 1;
      const lines = ["mindmap", "root((The middle))"];
      const count = 1 + rnd(40);
      for (let i = 0; i < count; i++) {
        const [open, close] = [["", ""], ["[", "]"], ["(", ")"], ["((", "))"], ["{{", "}}"]][rnd(5)]!;
        lines.push(`${"  ".repeat(deep)}n${i}${open && `${open}${"word ".repeat(1 + rnd(9))}${close}`}`);
        deep = Math.max(1, Math.min(5, deep + 1 - rnd(3)));
      }
      const l = layoutMindmap(parseMindmap(lines.join("\n")), measure);
      expect(l.nodes).toHaveLength(lines.length - 1);
      expect(faults({ direction: "LR", nodes: l.nodes.map((n) => n.node), edges: [], groups: [] }, l), lines.join("\n")).toEqual([]);
    }
  });
});

describe("hostile text", () => {
  it("never keeps the window waiting", () => {
    const heads = ["graph TD", "classDiagram", "sequenceDiagram", "stateDiagram-v2", "erDiagram", "pie", "mindmap", "timeline", "gantt"];
    const starts = ["", "class ", "state ", "note right of ", "title ", "A : ", "A {", "A --> ", "linkStyle ", '"', "classDef a ", "A -->|", "A -- ", "A == ", "A -. ", "A->>"];
    const bits = ["a ", "a-", " ", "~", ":", ": ", '"', "a,", "(", "[", "--", "a.", "1,", "{", "~a", "int a "];
    const slow: string[] = [];
    for (const head of heads) for (const start of starts) for (const bit of bits) {
      const line = `${start}${bit.repeat(Math.floor(900 / bit.length))}!`;
      const code = `${head}\n${`${line}\n`.repeat(30)}`;
      const from = performance.now();
      draw(code, measure);
      const took = performance.now() - from;
      if (took > 300) slow.push(`${head} | ${start} | ${bit}: ${Math.round(took)} ms`);
    }
    expect(slow).toEqual([]);
  }, 120_000);
});

describe("timeline", () => {
  const code = `timeline
    title History
    Before : Nothing
    section Old <br> times
      2002 : LinkedIn
      2004 : Facebook : At 10:30
           : Google
    section New
      2005`;

  it("reads periods, events and sections", () => {
    expect(parseTimeline(code)).toEqual({
      title: "History",
      periods: [
        { section: null, text: "Before", events: ["Nothing"] },
        { section: 0, text: "2002", events: ["LinkedIn"] },
        { section: 0, text: "2004", events: ["Facebook", "At 10:30", "Google"] },
        { section: 1, text: "2005", events: [] },
      ],
      sections: ["Old times", "New"],
    });
  });

  it("goes from left to right, each section in its frame", () => {
    const l = layoutTimeline(parseTimeline(code), measure);
    const groups = l.groups.map((g) => g.group);
    expect(faults({ direction: "LR", nodes: l.nodes.map((n) => n.node), edges: [], groups }, l)).toEqual([]);
    const periods = ["Before", "2002", "2004", "2005"].map((t) => l.nodes.find((n) => n.node.label === t)!);
    expect(new Set(periods.map((p) => p.y)).size).toBe(1);
    expect(periods.map((p) => p.x)).toEqual(periods.map((p) => p.x).sort((a, b) => a - b));
  });

  it("gives up on what it does not read", () => {
    for (const s of ["", ": event first", "10:30 : a", "section empty", "title only"]) expect(draw(`timeline\n${s}`, measure), s).toBeNull();
  });
});

describe("gantt", () => {
  const day = (ms: number) => new Date(ms).toISOString().slice(0, 16).replace("T00:00", "");
  const dates = (code: string) => parseGantt(`gantt\n${code}`).tasks.map((t) => [t.id, day(t.start), day(t.end), t.tags.join(" ")]);

  it("computes the dates of the tasks", () => {
    expect(dates(`title A plan
      dateFormat YYYY-MM-DD
      axisFormat %m/%d
      section One
      Done     :done, des1, 2024-01-06, 2024-01-08
      Next     :active, des2, 2024-01-09, 3d
      After    :      des3, after des2, 5d
      Follows  :crit, 24h
      Two      :x, after des1 des2, 1w
      Until    :u, 2024-01-10, until last
      section Two
      Month    :2024-01-31, 1M
      Mark     :milestone, last, 2024-01-25, 0d`)).toEqual([
      ["des1", "2024-01-06", "2024-01-08", "done"], ["des2", "2024-01-09", "2024-01-12", "active"], ["des3", "2024-01-12", "2024-01-17", ""],
      [null, "2024-01-17", "2024-01-18", "crit"], ["x", "2024-01-12", "2024-01-19", ""], ["u", "2024-01-10", "2024-01-25", ""],
      [null, "2024-01-31", "2024-02-29", ""], ["last", "2024-01-25", "2024-01-25", "milestone"],
    ]);
  });

  it("reads hours and other orders of a date", () => {
    expect(dates("dateFormat HH:mm\nA : m1, 17:49, 2m\nB : 1.5h")).toEqual([["m1", "1970-01-01T17:49", "1970-01-01T17:51", ""], [null, "1970-01-01T17:51", "1970-01-01T19:21", ""]]);
    expect(dates("dateFormat DD/MM/YYYY HH:mm\nA : 05/02/2024 08:00, 30m")).toEqual([[null, "2024-02-05T08:00", "2024-02-05T08:30", ""]]);
  });

  const long = (code: string) => parseGantt(`gantt\n${code}`).tasks.map((t) => [day(t.start), day(t.end), day(t.shown)]);

  it("leaves out the excluded days, as the tests of Mermaid say", () => {
    // "should ignore weekends" of ganttDb.spec.ts: the same tasks and the same dates.
    expect(long(`dateFormat YYYY-MM-DD
      excludes weekends 2019-02-06,friday
      section weekends skip test
      test1 : id1,2019-02-01,1d
      test2 : id2,after id1,2d
      test3 : id3,after id2,7d
      test4 : id4,2019-02-01,2019-02-20
      test5 : id5,after id4,1d
      section full ending task on last day
      test6 : id6,2019-02-13,2d
      test7 : id7,after id6,1d`)).toEqual([
      ["2019-02-01", "2019-02-04", "2019-02-02"], ["2019-02-04", "2019-02-07", "2019-02-06"], ["2019-02-07", "2019-02-20", "2019-02-20"],
      ["2019-02-01", "2019-02-20", "2019-02-20"], ["2019-02-20", "2019-02-21", "2019-02-21"], ["2019-02-13", "2019-02-18", "2019-02-15"],
      ["2019-02-18", "2019-02-19", "2019-02-19"],
    ]);
    // "should ignore weekends starting on friday".
    expect(long("excludes weekends\nweekend friday\ntest1 : id1,2024-02-28, 3d")[0]!.slice(0, 2)).toEqual(["2024-02-28", "2024-03-04"]);
  });

  it("follows the other rules of Mermaid on excluded days", () => {
    // 2024-01-05 is a Friday. The Saturday is given back, not the Sunday: one day more, and the bar stops before it.
    expect(long("excludes weekends\nincludes 2024-01-06\nA : 2024-01-05, 2d")).toEqual([["2024-01-05", "2024-01-08", "2024-01-07"]]);
    // The last line is the one that counts. The Tuesday 2 moves the end from the 8 to the 9, a Tuesday too: the 10.
    expect(long("excludes weekends\nexcludes tuesday\nA : 2024-01-01, 7d")).toEqual([["2024-01-01", "2024-01-10", "2024-01-09"]]);
    // A milestone does not move, and what follows it starts there, even on a Saturday.
    expect(long("excludes weekends\nM : milestone, m, 2024-01-06, 0d\nB : after m, 1d")).toEqual([
      ["2024-01-06", "2024-01-06", "2024-01-06"], ["2024-01-06", "2024-01-08", "2024-01-07"],
    ]);
    // An end in another format than YYYY-MM-DD, or an "until", is lengthened too.
    expect(long("dateFormat DD/MM/YYYY\nexcludes 08/01/2024\nA : 05/01/2024, 10/01/2024")).toEqual([["2024-01-05", "2024-01-11", "2024-01-11"]]);
    expect(long("excludes weekends\nA : 2024-01-04, until b\nB : b, 2024-01-09, 1d")[0]).toEqual(["2024-01-04", "2024-01-11", "2024-01-11"]);
  });

  it("counts the last day with inclusiveEndDates", () => {
    // "should automatically add one day to all end dates": a length does not change.
    const code = "dateFormat YYYY-MM-DD\ninclusiveEndDates\ntest1 : id1,2019-02-01,1d\ntest2 : id2,2019-02-01,2019-02-03";
    expect(long(code)).toEqual([["2019-02-01", "2019-02-02", "2019-02-02"], ["2019-02-01", "2019-02-04", "2019-02-04"]]);
    expect(layoutGantt(parseGantt(`gantt\n${code}`), measure).rows.map((r) => r.hint)).toEqual(["test1: 2019-02-01", "test2: 2019-02-01 → 2019-02-03"]);
  });

  it("shows the excluded days, the upright lines and the empty sections", () => {
    const l = layoutGantt(parseGantt(`gantt
      excludes weekends
      section None
      section Some
      A : 2024-01-01, 10d
      Freeze : vert, 2024-01-08, 0d
      Freeze again : vert, 2024-01-08, 0d
      section Last`), measure);
    // Ten days from Monday 1: to the 11, to the 13 after one weekend, to the 15 after the one that starts there.
    const dayWide = l.plot.w / 14;
    expect(l.excluded.map((e) => [Math.round((e.x - l.plot.x) / dayWide), Math.round(e.w / dayWide)])).toEqual([[5, 2], [12, 2]]);
    expect(l.bands.map((b) => b.text)).toEqual(["None", "Some", "Last"]);
    l.bands.slice(1).forEach((b, i) => expect(b.y).toBeGreaterThanOrEqual(l.bands[i]!.y + l.bands[i]!.h));
    expect(l.rows).toHaveLength(1);
    expect(l.verticals.map((v) => Math.round((v.x - l.plot.x) / dayWide))).toEqual([7, 7]);
    const [a, b] = l.verticals.map((v) => centered({ ...v.text, h: 18 }));
    expect(overlap(a!, b!)).toBe(false);
    expect(within(b!, { x: 0, y: 0, w: l.width, h: l.height })).toBe(true);
    // Too many days for one of them to be seen.
    expect(layoutGantt(parseGantt("gantt\nexcludes weekends\nA : 2024-01-01, 400d"), measure).excluded).toEqual([]);
  });

  it("writes the axis as asked, if it can", () => {
    const axis = (format: string) => layoutGantt(parseGantt(`gantt\naxisFormat ${format}\nA : 2024-01-01, 3d`), measure).ticks.map((k) => k.text);
    expect(axis("%d/%m")).toEqual(["01/01", "02/01", "03/01", "04/01"]);
    expect(axis("%a %-d %b %y %H:%M")[0]).toBe("Mon 1 Jan 24 00:00");
    expect(axis("week %V")[0]).toBe("2024-01-01");
    const l = layoutGantt(parseGantt("gantt\naxisFormat %A %d %B %Y %H:%M\nA : 2024-01-01, 30d"), measure);
    l.ticks.slice(1).forEach((k, i) => expect(k.x - l.ticks[i]!.x).toBeGreaterThan(measure(k.text)));
  });

  it("puts the bars at their dates, one task on each line", () => {
    const l = layoutGantt(parseGantt("gantt\nsection S\nA :a, 2024-01-01, 10d\nB :crit, 10d\nM :milestone, 2024-01-11, 0d"), measure);
    const [a, b, m] = l.rows;
    expect(b!.x).toBeCloseTo(a!.x + a!.w);
    expect(a!.w).toBeCloseTo(b!.w);
    expect(m!.x).toBeCloseTo(b!.x);
    expect(a!.y).toBeLessThan(b!.y);
    expect(l.ticks.length).toBeGreaterThan(1);
    expect(l.ticks.every((k) => k.x >= l.plot.x && k.x <= l.plot.x + l.plot.w)).toBe(true);
    for (const [n, unit] of [[2, "m"], [5, "h"], [3, "d"], [90, "d"], [14, "M"], [30, "y"], [900, "y"]] as const) {
      const { ticks } = layoutGantt(parseGantt(`gantt\nA :2024-01-01, ${n}${unit}`), measure);
      expect(ticks.length, `${n}${unit}`).toBeGreaterThan(0);
      ticks.slice(1).forEach((k, i) => expect(k.x - ticks[i]!.x, `${n}${unit}`).toBeGreaterThan(measure(k.text) + 4));
    }
  });

  it("gives up on what it does not read", () => {
    for (const s of [
      "", "A : 3d", "A : a1, 3d", "A : 2024-02-30, 3d", "A : 2024-01-01, x", "A : 2024-01-01, after b", "A : after b, 3d", "A : 2024-01-05, 2024-01-01",
      "excludes weekdays\nA : 2024-01-01, 3d", "excludes 2024-1-1\nA : 2024-01-01, 3d", "excludes monday\nincludes weekends\nA : 2024-01-01, 3d",
      "excludes weekends monday tuesday wednesday thursday friday\nA : 2024-01-01, 3d", "excludes weekends\nA : 2024-01-01, 900y",
      "dateFormat YYYY-Q\nA : 2024-1, 3d", "A : a, until b\nB : b, until a", "A : vert, soon, 1d", "A",
      "A : 2024-01-01, 3d, 4d, 5d",
    ]) expect(draw(`gantt\n${s}`, measure), s).toBeNull();
  });
});

describe("class diagram", () => {
  it("reads classes, members, relations, namespaces and notes", () => {
    const g = parseClasses(`classDiagram
      direction LR
      class Animal {
        <<abstract>>
        +String name
        +List~Map~K,V~~ all
        +eat(food: String)* bool
      }
      class Empty
      Animal <|-- Dog : is a
      Dog "1" *-- "0..*" Leg
      Dog ..> Food
      Dog : +bark()
      class Box~T~["A box"]
      namespace Shop {
        class Cart { +total() int }
        class Item
      }
      note for Dog "Barks"`);
    expect(g.direction).toBe("LR");
    expect(node(g, "Animal")).toMatchObject({
      stereotype: "abstract",
      sections: [["+String name", "+List<Map<K,V>> all"], ["+eat(food: String)* bool"]],
    });
    expect(node(g, "Dog")!.sections![1]).toEqual(["+bark()"]);
    expect(node(g, "Cart")!.group).toBe(node(g, "Item")!.group);
    expect(node(g, "Box")!.label).toBe("A box");
    expect(g.edges[0]).toMatchObject({ from: "Animal", to: "Dog", start: "triangle", end: "none", label: "is a" });
    expect(g.edges[1]).toMatchObject({ start: "diamond", startLabel: "1", endLabel: "0..*" });
    expect(g.edges[2]).toMatchObject({ line: "dotted", end: "open" });
    expect(faults(g, layoutGraph(g, measure))).toEqual([]);
  });

  it("writes the generics", () => {
    expect(generics("List~int~ a")).toBe("List<int> a");
    expect(generics("Map~K,List~V~~")).toBe("Map<K,List<V>>");
    expect(generics("~destroy()")).toBe("~destroy()");
  });

  it("gives up on what it does not read", () => {
    expect(draw("classDiagram\nclass A {\n+x", measure)).toBeNull();
    expect(draw("classDiagram\nA ??? B", measure)).toBeNull();
  });
});

describe("sequence diagram", () => {
  const code = `sequenceDiagram
    autonumber
    actor U as User
    participant A as App
    U->>+A: Ask: now
    A->>A: Think
    alt found
      A-->>-U: Answer
    else not found
      A-xU: Error
      Note right of U: Sad
    end
    loop Every day
      par one
        U-)Data Base: ping
      and two
        Data Base<<->>U: pong
      end
    end
    Note over U,A: Both`;

  it("reads messages, bars, notes and blocks", () => {
    const s = parseSequence(code);
    expect(s.participants).toEqual([
      { id: "U", label: "User", actor: true },
      { id: "A", label: "App", actor: false },
      { id: "Data Base", label: "Data Base", actor: false },
    ]);
    const messages = s.events.filter((e) => e.kind === "message");
    expect(messages.map((m) => [m.from, m.to, m.head, m.dotted, m.text])).toEqual([
      ["U", "A", "arrow", false, "Ask: now"],
      ["A", "A", "arrow", false, "Think"],
      ["A", "U", "arrow", true, "Answer"],
      ["A", "U", "cross", false, "Error"],
      ["U", "Data Base", "open", false, "ping"],
      ["Data Base", "U", "arrow", false, "pong"],
    ]);
    expect(messages.at(-1)!.both).toBe(true);
    expect(s.events.map((e) => e.kind).filter((k) => /act/.test(k))).toEqual(["activate", "deactivate"]);
  });

  it("goes down, with the inner frames inside the outer ones", () => {
    const l = layoutSequence(parseSequence(code), measure);
    const ys = l.messages.map((m) => m.start.y);
    expect(ys).toEqual([...ys].sort((a, b) => a - b));
    expect(l.bars).toHaveLength(1);
    expect(within(l.frames[2]!, l.frames[1]!)).toBe(true);
    expect(overlap(l.frames[0]!, l.frames[1]!)).toBe(false);
    const all = { x: 0, y: 0, w: l.width, h: l.height };
    for (const b of [...l.heads, ...l.notes, ...l.frames, ...l.bars]) expect(within(b, all)).toBe(true);
    l.heads.forEach((a, i) => l.heads.slice(i + 1).forEach((b) => expect(overlap(a, b)).toBe(false)));
  });

  it("gives up on what it does not read", () => {
    for (const s of ["loop x\nA->>B: y", "end", "box Blue\nparticipant A\nend", "alt a\nA->B: x\nand b\nend", "???"]) {
      expect(draw(`sequenceDiagram\n${s}`, measure), s).toBeNull();
    }
  });
});
