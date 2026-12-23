import { SearchAddon } from "@xterm/addon-search";
import type { Terminal as Xterm } from "@xterm/xterm";
import { createStore } from "zustand";
import { t } from "@/i18n";

/** Matches highlighted and counted at most. One more is looked for, to know that there are others. */
const MAX_MATCHES = 1000;

interface SearchState {
  open: boolean;
  /** Changes each time the search is asked for: its field takes the keyboard. */
  asked: number;
  /** Never stored, like what the terminal displays. */
  text: string;
  /** Place of the current match from the top (-1: not known) and number of matches. `null`: not known now. */
  found: { index: number; count: number } | null;
}

/** Search in the text of a terminal. */
export class TerminalSearch {
  readonly state = createStore<SearchState>()(() => ({ open: false, asked: 0, text: "", found: null }));
  private readonly addon = new SearchAddon({ highlightLimit: MAX_MATCHES + 1 });
  /** Set when the terminal changed after the matches were counted. */
  private outdated: ReturnType<typeof setTimeout> | null = null;
  /** The text selected in the terminal is the current match, not a choice of the user. */
  private selecting = false;

  /** `colors` (#RRGGBB): behind the matches, and around the current one, which is also selected. */
  constructor(
    private readonly xterm: Xterm,
    private readonly colors: () => { match: string; current: string },
  ) {
    xterm.loadAddon(this.addon);
    this.addon.onDidChangeResults(({ resultIndex, resultCount }) => {
      if (this.outdated !== null) clearTimeout(this.outdated);
      this.outdated = null;
      if (this.text === "") return;
      this.selecting = true;
      this.state.setState({ found: { index: resultIndex, count: resultCount } });
    });
    xterm.onWriteParsed(() => this.changed());
    xterm.onResize(() => this.changed());
  }

  private get text() {
    return this.state.getState().text;
  }

  /** The add-on counts again once nothing was written for 200 ms: during a long output its number is wrong. */
  private changed() {
    if (this.text === "" || this.outdated !== null) return;
    this.outdated = setTimeout(() => this.state.setState({ found: null }), 400);
  }

  /** Opens the search, with the text selected by the user if it is on one line. */
  open() {
    const selected = this.hasMatchSelected() ? "" : this.xterm.getSelection();
    this.state.setState((s) => ({ open: true, asked: s.asked + 1 }));
    if (selected.trim() && !/[\r\n]/.test(selected)) this.find(selected);
  }

  close() {
    this.find("");
    this.state.setState({ open: false });
  }

  /** Looks for `text`, from the current match or from the end of the terminal. */
  find(text: string) {
    this.state.setState({ text, found: null });
    // Otherwise the add-on would not count the matches of the same text again.
    this.addon.clearDecorations();
    if (text === "") {
      this.selecting = false;
      this.xterm.clearSelection();
    } else {
      this.move("up");
    }
  }

  /** Same search again: other text in the terminal, or other colours. */
  refresh() {
    if (this.text !== "") this.find(this.text);
  }

  /** Goes to the match above (older) or below. After the last one, starts again from the other end. */
  step(direction: "up" | "down") {
    if (this.text === "") return;
    if (this.outdated !== null) this.refresh();
    // The add-on finds nothing above a match of the last line. Without a selection, it starts from the end.
    if (!this.move(direction)) this.move(direction);
  }

  private move(direction: "up" | "down") {
    const { match, current } = this.colors();
    // The two required colours are those of a ruler that is not shown.
    const decorations = {
      matchBackground: match,
      matchOverviewRuler: match,
      activeMatchBorder: current,
      activeMatchColorOverviewRuler: current,
    };
    return direction === "up"
      ? this.addon.findPrevious(this.text, { decorations })
      : this.addon.findNext(this.text, { decorations });
  }

  /** The user clicked in the terminal: what is selected there is their choice. */
  leaveSelection() {
    this.selecting = false;
  }

  hasMatchSelected() {
    return this.selecting && this.xterm.hasSelection();
  }
}

/** "3 / 12". Beyond the limit the number is not known, nor the place of the matches near the end. */
export function describeFound(found: SearchState["found"]): string {
  if (!found) return "…";
  if (found.count === 0) return t("terminals.noMatch");
  const count = found.count > MAX_MATCHES ? `${MAX_MATCHES}+` : `${found.count}`;
  return found.index < 0 ? count : `${found.index + 1} / ${count}`;
}
