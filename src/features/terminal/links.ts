import { WebLinksAddon } from "@xterm/addon-web-links";
import type { Terminal as Xterm } from "@xterm/xterm";
import { t } from "@/i18n";
import { ipc } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";

/**
 * Ctrl+click opens the http(s) addresses displayed by `xterm` in `element`, and those hidden behind
 * a text (OSC 8). The backend checks them again.
 */
export function openLinks(xterm: Xterm, element: HTMLElement) {
  // With Ctrl: xterm.js also activates a link at the end of a selection, and with any button.
  const activate = (e: MouseEvent, url: string) => {
    if (e.ctrlKey && e.button === 0) void ipc.openExternal(url).catch(() => {});
  };
  const hover = (_: MouseEvent, url: string) => {
    element.title = `${visibleText(url)}\n${t("terminals.openLink")}`;
  };
  const leave = () => element.removeAttribute("title");
  xterm.options.linkHandler = { activate, hover, leave };
  xterm.loadAddon(new WebLinksAddon(activate, { hover, leave }));

  // xterm.js keeps the links of the line under the mouse until the mouse changes line, even if
  // another text is displayed there meanwhile: it would open an address that is no longer shown.
  let changed = false;
  xterm.onRender(() => (changed = true));
  const readAgain = (e: MouseEvent) => {
    const screen = (e.target as Element).closest(".xterm-screen");
    if (!changed || !e.isTrusted || !screen) return;
    changed = false;
    const { top, height } = screen.getBoundingClientRect();
    const line = height / xterm.rows;
    const elsewhere = e.clientY - line > top ? e.clientY - line : e.clientY + line;
    // Not bubbling: only for the links, not for a program that follows the mouse.
    for (const clientY of [elsewhere, e.clientY]) screen.dispatchEvent(new MouseEvent("mousemove", { clientX: e.clientX, clientY }));
  };
  for (const type of ["mousemove", "mousedown"] as const) element.addEventListener(type, readAgain, true);
}
