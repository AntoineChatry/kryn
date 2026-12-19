import type { McpOffer, McpPrompt, McpResource } from "./ipc";

export type Offered = { server: string } & ({ kind: "prompt"; prompt: McpPrompt } | { kind: "resource"; resource: McpResource });

/** What the user fills in for a prompt or an address with variables. */
export interface Field {
  name: string;
  description: string;
  required: boolean;
}

const VARIABLE = /\{([^{}]*)\}/g;
/** `{name}`, `{name*}`, `{+name}`; the other forms of RFC 6570 are not filled in. */
const SIMPLE = /^\+?[\w.]+\*?$/;

/** `null`: an address that Kryn cannot fill in. */
export function fields(o: Offered): Field[] | null {
  if (o.kind === "prompt") return o.prompt.arguments;
  if (!o.resource.template) return [];
  const names = [...o.resource.uri.matchAll(VARIABLE)].map((m) => m[1]);
  if (!names.every((n) => SIMPLE.test(n))) return null;
  return [...new Set(names.map((n) => n.replace(/[+*]/g, "")))].map((name) => ({ name, description: "", required: true }));
}

/** The address with its variables filled in. */
export function address(template: string, values: Record<string, string>): string {
  return template.replace(VARIABLE, (_, v: string) => {
    const value = values[v.replace(/[+*]/g, "")] ?? "";
    return v.startsWith("+") ? encodeURI(value) : encodeURIComponent(value);
  });
}

export const label = (o: Offered) => (o.kind === "prompt" ? o.prompt.title || o.prompt.name : o.resource.title || o.resource.name);
export const description = (o: Offered) => (o.kind === "prompt" ? o.prompt.description : o.resource.description || o.resource.uri);

/** Those that have all the words of the search. */
export function search(offers: McpOffer[], text: string): Offered[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const all = offers.flatMap(({ server, prompts, resources }): Offered[] => [
    ...prompts.map((prompt) => ({ server, kind: "prompt" as const, prompt })),
    ...resources.map((resource) => ({ server, kind: "resource" as const, resource })),
  ]);
  return all.filter((o) => {
    const of = o.kind === "prompt" ? o.prompt.name : o.resource.uri;
    const said = `${o.server} ${label(o)} ${of} ${description(o)}`.toLowerCase();
    return words.every((w) => said.includes(w));
  });
}
