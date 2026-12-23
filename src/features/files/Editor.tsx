import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, HighlightStyle, indentOnInput, indentUnit, LanguageDescription, syntaxHighlighting } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { search, searchKeymap } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import {
  drawSelection,
  dropCursor,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { tags as c } from "@lezer/highlight";
import { useEffect, useRef, type RefObject } from "react";
import { t } from "@/i18n";
import { indentOf } from "@/lib/indent";
import { languageOf } from "@/lib/language";
import { INVISIBLE, visibleText } from "@/lib/tool-calls";
import { useDrafts } from "@/stores/drafts";

/** Those of the themes of `src/lib/highlight.ts`, as close as the two parsers allow. */
const color = (light: string, dark: string) => ({ color: `light-dark(${light}, ${dark})` });
const colors = HighlightStyle.define([
  { tag: c.comment, ...color("#6e7781", "#8b949e") },
  { tag: [c.keyword, c.operator, c.modifier, c.escape, c.processingInstruction], ...color("#cf222e", "#ff7b72") },
  { tag: [c.string, c.special(c.string), c.regexp, c.link, c.url], ...color("#0a3069", "#a5d6ff") },
  { tag: [c.number, c.bool, c.null, c.atom, c.self, c.constant(c.variableName), c.propertyName, c.attributeName, c.labelName], ...color("#0550ae", "#79c0ff") },
  { tag: [c.typeName, c.className, c.namespace, c.definition(c.variableName)], ...color("#953800", "#ffa657") },
  { tag: [c.function(c.variableName), c.function(c.definition(c.variableName)), c.function(c.propertyName), c.macroName], ...color("#8250df", "#d2a8ff") },
  { tag: [c.tagName, c.definition(c.propertyName), c.inserted], ...color("#116329", "#7ee787") },
  { tag: [c.invalid, c.deleted], ...color("#82071e", "#ffa198") },
  { tag: c.heading, fontWeight: "bold", ...color("#0550ae", "#79c0ff") },
  { tag: c.strong, fontWeight: "bold" },
  { tag: c.emphasis, fontStyle: "italic" },
  { tag: c.strikethrough, textDecoration: "line-through" },
]);

const tint = (name: string, percent: number) => `color-mix(in oklab, var(${name}) ${percent}%, transparent)`;
const look = EditorView.theme({
  "&": { height: "100%", color: "var(--foreground)" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "inherit", lineHeight: "18px" },
  ".cm-content": { caretColor: "var(--foreground)" },
  ".cm-line": { padding: "0 12px 0 0" },
  ".cm-gutters": { backgroundColor: "var(--code)", color: "var(--muted-foreground)", border: "none" },
  ".cm-lineNumbers .cm-gutterElement": { minWidth: "48px", padding: "0 12px 0 8px" },
  ".cm-activeLine": { backgroundColor: tint("--accent", 45) },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--foreground)" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--foreground)" },
  ".cm-selectionBackground": { background: tint("--primary", 25) },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": { background: tint("--primary", 40) },
  "&.cm-focused .cm-matchingBracket": { backgroundColor: tint("--primary", 30) },
  "&.cm-focused .cm-nonmatchingBracket": { backgroundColor: tint("--destructive", 30) },
  ".cm-searchMatch": { backgroundColor: tint("--warn", 30) },
  ".cm-searchMatch-selected": { backgroundColor: tint("--warn", 60) },
  ".cm-specialChar": { color: "var(--warn)" },
  ".cm-panels": { backgroundColor: "var(--background)", color: "var(--foreground)", fontFamily: "var(--font-sans)" },
  ".cm-panels-top": { borderBottom: "1px solid var(--border)" },
  ".cm-panels-bottom": { borderTop: "1px solid var(--border)" },
  ".cm-textfield, .cm-button": { fontSize: "12px", border: "1px solid var(--input)", borderRadius: "6px", padding: "2px 8px" },
  ".cm-textfield": { backgroundColor: "var(--popover)" },
  ".cm-button": { backgroundImage: "none", "&:hover": { backgroundColor: "var(--accent)" } },
  ".cm-textfield:focus-visible, .cm-button:focus-visible": { outline: "none", borderColor: "var(--ring)" },
  ".cm-panel.cm-search label": { fontSize: "12px" },
  ".cm-panel.cm-search input[type=checkbox]": { verticalAlign: "middle" },
  ".cm-panel.cm-search [name=close]": { fontSize: "16px", padding: "2px 6px" },
});

/** The words of the editor itself. */
const words = () => ({
  Find: t("files.editor.find"),
  Replace: t("files.editor.replaceWith"),
  next: t("files.editor.next"),
  previous: t("files.editor.previous"),
  all: t("files.editor.all"),
  "match case": t("files.editor.matchCase"),
  regexp: t("files.editor.regexp"),
  "by word": t("files.editor.byWord"),
  replace: t("files.editor.replace"),
  "replace all": t("files.editor.replaceAll"),
  close: t("files.editor.close"),
  "current match": t("files.editor.currentMatch"),
  "on line": t("files.editor.onLine"),
  "replaced match on line $": t("files.editor.replacedOne"),
  "replaced $ matches": t("files.editor.replacedAll"),
  "Go to line": t("files.editor.goToLine"),
  go: t("files.editor.go"),
  "Selection deleted": t("files.editor.selectionDeleted"),
});

/** Spelled out as in the text that is only read. */
function specialChar(code: number, description: string | null) {
  const span = document.createElement("span");
  span.className = "cm-specialChar";
  span.textContent = visibleText(String.fromCodePoint(code));
  if (description) span.title = description;
  return span;
}

/** A text ready to be edited, with the cursor on the line `top` (from 0). */
export async function stateOf(path: string, text: string, top: number): Promise<EditorState> {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const known = LanguageDescription.matchFilename(languages, name) ?? LanguageDescription.matchLanguageName(languages, languageOf(path), false);
  // Without its colours, a text can still be edited.
  const language = await known?.load().catch(() => null);
  const state = EditorState.create({
    doc: text,
    extensions: [
      lineNumbers(),
      highlightActiveLine(),
      highlightActiveLineGutter(),
      highlightSpecialChars({ specialChars: INVISIBLE, render: specialChar }),
      history(),
      drawSelection(),
      dropCursor(),
      EditorState.allowMultipleSelections.of(true),
      indentUnit.of(indentOf(text)),
      indentOnInput(),
      bracketMatching(),
      syntaxHighlighting(colors),
      search({ top: true }),
      keymap.of([...searchKeymap, ...historyKeymap, ...defaultKeymap, indentWithTab]),
      EditorState.phrases.of(words()),
      EditorView.contentAttributes.of({ "aria-label": path }),
      look,
      language ?? [],
    ],
  });
  return state.update({ selection: { anchor: state.doc.line(Math.min(top + 1, state.doc.lines)).from } }).state;
}

/** Edits the draft `file`. `top`: the first line in sight, from 0. */
export default function Editor({ file, top }: { file: string; top: RefObject<number> }) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const { byFile, change } = useDrafts.getState();
    const { state } = byFile[file];
    const view = new EditorView({
      state,
      parent: host.current!,
      scrollTo: EditorView.scrollIntoView(state.selection.main.head, { y: "start", yMargin: 0 }),
      dispatchTransactions: (transactions, view) => {
        view.update(transactions);
        change(file, view.state);
      },
    });
    const onScroll = () => {
      top.current = view.state.doc.lineAt(view.lineBlockAtHeight(view.scrollDOM.scrollTop).from).number - 1;
    };
    view.scrollDOM.addEventListener("scroll", onScroll);
    view.focus();
    return () => view.destroy();
  }, [file, top]);
  return <div ref={host} className="min-h-0 flex-1 overflow-hidden bg-(--code) font-mono text-xs" />;
}
