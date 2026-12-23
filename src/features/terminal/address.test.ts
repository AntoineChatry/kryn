import { expect, it } from "vitest";
import { AddressReader, withoutToken } from "./address";

const bytes = (text: string) => new TextEncoder().encode(text);
const read = (...pieces: string[]) => {
  const reader = new AddressReader();
  return pieces.map((p) => reader.read(bytes(p)));
};

it("finds the address of a development server", () => {
  const vite = "  \x1b[32m➜\x1b[39m  \x1b[1mLocal\x1b[22m:   \x1b[36mhttp://localhost:\x1b[1m5173\x1b[22m/\x1b[39m\r\n";
  expect(read(vite)).toEqual(["http://localhost:5173/"]);
  expect(read("Serving HTTP on 0.0.0.0 port 8000 (http://0.0.0.0:8000/) ...\r\n")).toEqual(["http://localhost:8000/"]);
  expect(read("Listening on http://[::]:3000.\r\n")).toEqual(["http://localhost:3000"]);
  expect(read("on https://127.0.0.1:8443/app/a.html?x=1, ready\r\n")).toEqual(["https://127.0.0.1:8443/app/a.html?x=1"]);
  expect(read("http://localhost:4200\x1b[K\x1b[2;1H")).toEqual(["http://localhost:4200"]);
  expect(read("\x1b]0;http://localhost:1/ \x07http://localhost:2 ")).toEqual(["http://localhost:2"]);
});

it("waits for the end of an address cut in pieces, and gives only the first one", () => {
  expect(read("é http://loc", "alhost:5", "173/a.", "b", "\r\nhttp://localhost:6 ")).toEqual([null, null, null, null, "http://localhost:5173/a.b"]);
  expect(read("http://localhost:1 ", "http://localhost:2 ")).toEqual(["http://localhost:1", null]);
  const all = bytes("http://localhost:7 é ");
  const reader = new AddressReader();
  expect([...all].map((b) => reader.read(new Uint8Array([b]))).filter(Boolean)).toEqual(["http://localhost:7"]);
  expect(read("x".repeat(5000) + "http://local", "host:9 ")).toEqual([null, "http://localhost:9"]);
});

it("hides what may hold a token", () => {
  expect(withoutToken("http://localhost:8888/lab?token=abc#x")).toBe("http://localhost:8888/lab");
  expect(withoutToken("http://localhost:8888/")).toBe("http://localhost:8888/");
});

it("leaves the other addresses", () => {
  for (const other of ["http://192.168.1.4:5173/ ", "https://example.com/ ", "http://localhost.evil.example/ ", "http://localhost@evil.example/ ", "http://127.0.0.10/ ", "ws://localhost:3 "])
    expect(read(other)).toEqual([null]);
});
