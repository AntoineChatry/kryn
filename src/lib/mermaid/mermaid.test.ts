import { describe, expect, it } from "vitest";
import { draw } from ".";
import { generics, parseClasses } from "./classes";
import { parseFlow, parseStyle } from "./flow";
import type { Graph } from "./graph";
import { type Box, type Layout, layoutGraph, type Measure } from "./layout";
import { layoutSequence, parseSequence } from "./sequence";

const measure: Measure = (text) => text.length * 7;
const ends = (g: Graph) => g.edges.map((e) => `${e.from}>${e.to}`);
const node = (g: Graph, id: string) => g.nodes.find((n) => n.id === id);

const centered = (b: Box): Box => ({ ...b, x: b.x - b.w / 2, y: b.y - b.h / 2 });
const overlap = (a: Box, b: Box) =>
  a.x + a.w > b.x + 0.5 && b.x + b.w > a.x + 0.5 && a.y + a.h > b.y + 0.5 && b.y + b.h > a.y + 0.5;
const within = (a: Box, b: Box) =>
  a.x >= b.x - 0.5 && a.y >= b.y - 0.5 && a.x + a.w <= b.x + b.w + 0.5 && a.y + a.h <= b.y + b.h + 0.5;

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
      { id: "one", title: "First one", parent: null },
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
      "graph TD\nsubgraph s\nA --> s\nend", "graph TD", "pie\n\"a\": 1", "stateDiagram-v2\n[*] --> A", "", "erDiagram\nA ||--o{ B : x",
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
    let seed = 7;
    const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
    let drawn = 0;
    for (let k = 0; k < 400; k++) {
      const count = 2 + rnd(14);
      const groups = rnd(5);
      const lines = [`flowchart ${["TD", "LR", "BT", "RL"][k % 4]}`];
      for (let g = 0; g < groups; g++) {
        lines.push(`subgraph G${g}[${"title ".repeat(1 + rnd(5))}]`);
        for (let i = 0; i <= rnd(4); i++) lines.push(`N${rnd(count)}`);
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
