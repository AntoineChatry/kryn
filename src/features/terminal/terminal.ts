import { FitAddon } from "@xterm/addon-fit";
import { Terminal as Xterm, type ITheme } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { batch } from "@/lib/batch";
import { errorMessage, ipc, type Shell } from "@/lib/ipc";
import { createStore } from "zustand";
import { isTerminalSearch, isToggleTerminal } from "@/lib/shortcuts";
import { currentTheme, onTheme, type Theme } from "@/lib/theme";
import { AddressReader } from "./address";
import { openLinks } from "./links";
import { TerminalSearch } from "./search";

const FONT = '"JetBrains Mono Variable", monospace';

/** Palette of the interface (globals.css), completed for the 16 colours of a terminal. */
const NIGHT: ITheme = {
  background: "#08111d",
  foreground: "#e6ebf2",
  cursor: "#e6ebf2",
  cursorAccent: "#08111d",
  selectionBackground: "#2f74f066",
  black: "#1b2638",
  red: "#ef5a6f",
  green: "#22c08e",
  yellow: "#f2c744",
  blue: "#4a8cf5",
  magenta: "#b98cf2",
  cyan: "#45c4d6",
  white: "#c9d2e0",
  brightBlack: "#8b98af",
  brightRed: "#ff8091",
  brightGreen: "#4fdcb0",
  brightYellow: "#ffdd70",
  brightBlue: "#7fb0ff",
  brightMagenta: "#d2b0ff",
  brightCyan: "#7be0ee",
  brightWhite: "#ffffff",
};

const PALETTES: Record<Theme, ITheme> = {
  night: NIGHT,
  graphite: {
    ...NIGHT,
    background: "#161718",
    foreground: "#e8e8e9",
    cursor: "#e8e8e9",
    cursorAccent: "#161718",
    black: "#2e3033",
    brightBlack: "#9a9da3",
  },
  // Dark enough to be read on the light background.
  light: {
    background: "#f6f8fb",
    foreground: "#0f1a2a",
    cursor: "#0f1a2a",
    cursorAccent: "#f6f8fb",
    selectionBackground: "#2563eb40",
    black: "#24292f",
    red: "#cf222e",
    green: "#116329",
    yellow: "#4d2d00",
    blue: "#0969da",
    magenta: "#8250df",
    cyan: "#1b7c83",
    white: "#6e7781",
    brightBlack: "#57606a",
    brightRed: "#a40e26",
    brightGreen: "#1a7f37",
    brightYellow: "#633c01",
    brightBlue: "#218bff",
    brightMagenta: "#a475f9",
    brightCyan: "#3192aa",
    brightWhite: "#8c959f",
  },
};

/** Behind the matches of a search: the 16 colours have to be read on it. */
const MATCHES: Record<Theme, string> = { night: "#4a3a08", graphite: "#4a3a08", light: "#ffe58f" };

/**
 * Whether the user clicked or typed since the interface started. `navigator.userActivation`
 * does not tell: WebView2 says yes from the start.
 */
let used = false;
for (const type of ["pointerdown", "keydown"]) {
  window.addEventListener(type, () => (used = true), { once: true, capture: true });
}

/** What a terminal runs in the project instead of a shell. */
export interface Launched {
  /** In the copy of this session. */
  session: number | null;
  command: string;
  /** It wrote the address of its server. */
  onAddress(url: string): void;
}

/**
 * One terminal: the display and its link with the shell. It lives outside React, so that
 * changing tab or screen keeps its content.
 */
export class Terminal {
  private readonly element = document.createElement("div");
  private readonly xterm: Xterm;
  private readonly fit = new FitAddon();
  readonly search: TerminalSearch;
  /** Text of several lines that waits for a yes. */
  readonly pasting = createStore<string | null>(() => null);
  private readonly stopTheme: () => void;
  /** `null` before the shell starts and after it has ended. */
  private id: number | null = null;
  private state: "new" | "started" | "ended" | "closed" = "new";

  /**
   * `shell`: `null` for the default one. `copy`: opens it in the copy of a session and types
   * `command` in it.
   */
  constructor(
    private readonly projectId: number | null,
    private readonly shell: Shell | null,
    /** `null`: a command that could not start. */
    private readonly onExit: (code: number | null) => void,
    private readonly copy: { session: number; command: string } | null = null,
    private readonly launched: Launched | null = null,
  ) {
    this.element.className = "h-full w-full";
    this.xterm = new Xterm({
      fontFamily: FONT,
      fontSize: 12,
      cursorBlink: true,
      scrollback: 5000,
      theme: PALETTES[currentTheme()],
      // Asked by xterm.js for what the search highlights ("decorations").
      allowProposedApi: true,
    });
    this.xterm.loadAddon(this.fit);
    openLinks(this.xterm, this.element);
    this.search = new TerminalSearch(this.xterm, () => {
      const theme = currentTheme();
      return { match: MATCHES[theme], current: PALETTES[theme].foreground! };
    });
    this.element.addEventListener("pointerdown", () => this.search.leaveSelection());
    // Before xterm.js.
    this.element.addEventListener("paste", (e) => this.onPaste(e), { capture: true });
    this.stopTheme = onTheme((theme) => {
      this.xterm.options.theme = PALETTES[theme];
      this.search.refresh();
    });
    this.xterm.attachCustomKeyEventHandler((e) => this.isForShell(e));
  }

  /** Shows the terminal in `host`; the first time, starts the shell. */
  async attach(host: HTMLElement) {
    host.append(this.element);
    if (this.state !== "new") {
      this.resize();
      return;
    }
    this.state = "started";
    // The size of the characters is measured once: the font has to be there.
    await document.fonts.load(`12px ${FONT}`).catch(() => {});
    if (this.isClosed()) return;
    this.xterm.open(this.element);
    this.fit.fit();
    this.focus();
    await this.start();
  }

  detach() {
    this.element.remove();
  }

  focus() {
    // A terminal opened again at startup does not take the keyboard by itself.
    if (used) this.xterm.focus();
  }

  /** The answer about what waits in `pasting`. */
  answerPaste(yes: boolean) {
    const text = this.pasting.getState();
    this.pasting.setState(null, true);
    if (yes && text !== null && !this.hasEnded()) this.xterm.paste(text);
  }

  /**
   * A shell runs each line it receives, as if Enter was pressed. Bash too: it asks to be told what
   * is pasted ("bracketed paste"), but the console of Windows 10 does not pass it on.
   */
  private onPaste(e: ClipboardEvent) {
    const text = e.clipboardData?.getData("text/plain") ?? "";
    if (this.hasEnded() || !/[\r\n]/.test(text)) return;
    e.preventDefault();
    e.stopPropagation();
    // A line copied with its end: Enter is left to the user.
    const line = text.replace(/[\r\n]+$/, "");
    if (/[\r\n]/.test(line)) this.pasting.setState(text, true);
    else this.xterm.paste(line);
  }

  closeSearch() {
    this.search.close();
    this.focus();
  }

  resize() {
    // Hidden or not opened yet: nothing to measure.
    if (this.xterm.element && this.element.clientHeight > 0) this.fit.fit();
  }

  close() {
    this.state = "closed";
    if (this.id !== null) void ipc.terminalClose(this.id);
    this.id = null;
    this.element.remove();
    this.stopTheme();
    this.xterm.dispose();
  }

  // A method, as TypeScript believes that the state does not change during an `await`.
  private isClosed() {
    return this.state === "closed";
  }

  private hasEnded() {
    return this.state === "ended" || this.isClosed();
  }

  private async start() {
    const seen = batch<number>(
      (a, b) => a + b,
      async (bytes) => this.id !== null && ipc.terminalSeen(this.id, bytes),
    );
    let early = 0;
    const type = batch<string>(
      (a, b) => a + b,
      async (text) => this.id !== null && ipc.terminalWrite(this.id, text),
    );
    // What is typed while the shell starts is kept for it.
    let typed = this.copy ? `${this.copy.command}\r` : "";
    this.xterm.onData((text) => {
      if (this.id === null) typed += text;
      else type(text);
    });
    const size = { cols: this.xterm.cols, rows: this.xterm.rows };
    const { launched } = this;
    const addresses = launched && new AddressReader();
    try {
      const session = (launched ?? this.copy)?.session ?? null;
      const opened = await ipc.terminalOpen(this.projectId, session, this.shell, launched?.command ?? null, size, (m) => {
        if (this.isClosed()) return;
        if (m instanceof ArrayBuffer) {
          const address = addresses?.read(new Uint8Array(m));
          if (address) launched?.onAddress(address);
          this.xterm.write(new Uint8Array(m), () => {
            // The first output may come before the id.
            if (this.id === null) early += m.byteLength;
            else seen(m.byteLength);
          });
        } else {
          this.state = "ended";
          if (this.id !== null) void ipc.terminalClose(this.id);
          this.id = null;
          this.notice(t("terminals.ended", { code: m.exitCode }));
          this.onExit(m.exitCode);
        }
      });
      if (this.hasEnded()) {
        void ipc.terminalClose(opened.id);
        return;
      }
      this.id = opened.id;
      this.xterm.options.windowsPty = { backend: "conpty", buildNumber: opened.windowsBuild };
      if (early > 0) seen(early);
      if (typed) type(typed);
    } catch (e) {
      if (this.isClosed()) return;
      this.notice(translateMessage(errorMessage(e)));
      if (launched) {
        this.state = "ended";
        this.onExit(null);
      }
      return;
    }
    const resize = batch<{ cols: number; rows: number }>(
      (_, last) => last,
      async (s) => this.id !== null && ipc.terminalResize(this.id, s),
    );
    this.xterm.onResize(resize);
    // The panel may have changed while the shell was starting.
    if (this.xterm.cols !== size.cols || this.xterm.rows !== size.rows) {
      resize({ cols: this.xterm.cols, rows: this.xterm.rows });
    }
  }

  private notice(text: string) {
    this.xterm.write(`\r\n\x1b[90m[${text}]\x1b[0m\r\n`);
  }

  /** Copy and paste are left to the browser, the rest goes to the shell. */
  private isForShell(e: KeyboardEvent) {
    if (isToggleTerminal(e)) return false;
    if (isTerminalSearch(e)) {
      e.preventDefault();
      if (e.type === "keydown") this.search.open();
      return false;
    }
    if (e.ctrlKey && !e.altKey && !e.shiftKey) {
      const key = e.key.toLowerCase();
      if (key === "v") return false;
      // The match selected by a search does not keep Ctrl+C from stopping a program.
      if (key === "c" && this.xterm.hasSelection() && !this.search.hasMatchSelected()) {
        // Once copied, the next Ctrl+C stops the program.
        if (e.type === "keydown") setTimeout(() => this.xterm.clearSelection());
        return false;
      }
    }
    return true;
  }
}
