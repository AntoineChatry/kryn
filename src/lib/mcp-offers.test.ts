import { expect, it } from "vitest";
import type { McpOffer } from "./ipc";
import { address, fields, search, type Offered } from "./mcp-offers";

const resource = (uri: string, template = true) => ({ uri, name: uri, title: null, description: "", template });
const of = (uri: string, template?: boolean): Offered => ({ server: "s", kind: "resource", resource: resource(uri, template) });

it("asks for the variables of an address", () => {
  const names = (uri: string) => fields(of(uri))?.map((f) => f.name);
  expect(names("db://{table}/{+path}/{table}/{rest*}")).toEqual(["table", "path", "rest"]);
  expect(names("db://x{?page}")).toBeUndefined();
  expect(fields(of("note://{not a variable}", false))).toEqual([]);
});

it("fills them in without changing the rest", () => {
  expect(address("db://{t}/{+p}?x=1", { t: "a/b é", p: "c/d e" })).toBe("db://a%2Fb%20%C3%A9/c/d%20e?x=1");
  expect(address("db://{t}", { t: "$&" })).toBe("db://%24%26");
});

it("finds by words, in any order", () => {
  const prompt = { name: "review", title: "Code review", description: "Looks for bugs", arguments: [] };
  const offers: McpOffer[] = [{ server: "git", prompts: [prompt], resources: [resource("note://today", false)], more: false, error: null }];
  expect(search(offers, "").length).toBe(2);
  expect(search(offers, "bugs GIT").map((o) => o.kind)).toEqual(["prompt"]);
  expect(search(offers, "today").map((o) => o.kind)).toEqual(["resource"]);
  expect(search(offers, "today bugs")).toEqual([]);
});
