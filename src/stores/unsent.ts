import { t } from "@/i18n";
import { errorMessage, ipc } from "@/lib/ipc";
import { type Draft, useSessions } from "./sessions";

/** What the end of Kryn may lose: WebView2 closes without `beforeunload`. Less than it takes to reach the close button. */
const DELAY_MS = 150;
const EMPTY: Draft = { text: "", attachments: [] };

/** What is in the message box of each session, kept while another view is shown and in `data.db`. */
const boxes = new Map<number, Draft>();
/** Sessions whose box is not written yet. */
const due = new Map<number, ReturnType<typeof setTimeout>>();
let writing = Promise.resolve();

export const unsent = (id: number): Draft => boxes.get(id) ?? EMPTY;

/** To call before a session is shown. */
export async function loadUnsent() {
  for (const { sessionId, text, attachments } of await ipc.unsentList())
    if (!boxes.has(sessionId)) boxes.set(sessionId, { text, attachments });
}

/** Written a little later, even if the box is no longer shown by then. */
export function keepUnsent(id: number, box: Draft) {
  const before = unsent(id);
  if (box.text === before.text && box.attachments === before.attachments) return;
  boxes.set(id, box);
  saveSoon(id);
}

// Not put off by the next key: someone who writes without a pause would lose everything.
function saveSoon(id: number) {
  if (!due.has(id)) due.set(id, setTimeout(() => void saveUnsent(id), DELAY_MS));
}

export function saveUnsent(id: number): Promise<void> {
  clearTimeout(due.get(id));
  due.delete(id);
  // One at a time: an older text must not take the place of a newer one.
  writing = writing.then(async () => {
    const box = unsent(id);
    const back = useSessions.getState().givenBack[id] ?? EMPTY;
    const text = [back.text, box.text].filter((x) => x.trim()).join("\n\n");
    try {
      await ipc.unsentKeep(id, text, [...back.attachments, ...box.attachments]);
    } catch (e) {
      useSessions.setState({ error: { sessionId: id, text: t("chat.notKept", { error: errorMessage(e) }) } });
    }
  });
  return writing;
}

// Given back while its box is not shown: it takes them when it is.
useSessions.subscribe(({ givenBack }, before) => {
  if (givenBack === before.givenBack) return;
  for (const id of Object.keys(givenBack).map(Number)) if (givenBack[id] !== before.givenBack[id]) saveSoon(id);
});

if (typeof window !== "undefined") window.addEventListener("beforeunload", () => [...due.keys()].forEach((id) => void saveUnsent(id)));
