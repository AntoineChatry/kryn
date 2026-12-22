// Notifications of Windows: a turn ended or failed, a decision is awaited. Only when Kryn is
// not in front, and only for the sessions of the user (not those of the agents they asked).
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { sessionTitle } from "@/lib/format";
import { ipc, type ScheduleEvent, type SessionEvent } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";

/** Sessions of the user at work, all projects, with their title. */
const working = new Map<number, string>();
/** Calls already notified as awaited. */
const asked = new Set<number>();

const enabled = () => settings.get<boolean>(KEYS.notifications, true);
const away = () => !document.hasFocus();

function show(title: string, body: string) {
  if (enabled() && away()) void ipc.notify(title, body).catch(() => {});
}

async function remember() {
  try {
    for (const s of await ipc.sessionsActive()) working.set(s.id, sessionTitle(s.title));
  } catch {
    // Only less precise notifications.
  }
}

/** Sessions whose sleep has ended: asked by the user, so told even when Kryn is in front. */
export function notifyWoken(sessions: { title: string }[]) {
  if (!enabled()) return;
  for (const s of sessions) void ipc.notify(sessionTitle(s.title), t("notify.woken")).catch(() => {});
}

/** A scheduled task that did not start: the user may count on it, so told even when Kryn is in front. */
export function notifySchedule(ev: ScheduleEvent) {
  if (!enabled() || (!ev.missed && ev.error === null)) return;
  void ipc.notify(ev.name, ev.missed ? t("notify.missed") : translateMessage(ev.error ?? "")).catch(() => {});
}

export function notifyFor(ev: SessionEvent) {
  if (ev.type === "status" && ev.status === "running") {
    void remember();
    return;
  }
  if (ev.type === "status" || ev.type === "failed") {
    const title = working.get(ev.sessionId);
    // Not one of the user (an asked agent), or already told.
    if (title === undefined) return;
    working.delete(ev.sessionId);
    if (ev.type === "failed" || ev.status === "error") show(title, t("notify.failed"));
    else if (ev.status === "idle") show(title, t("notify.done"));
    return;
  }
  if (ev.type === "message") {
    for (const c of ev.message.toolCalls) {
      if (c.status !== "awaiting" || asked.has(c.id)) continue;
      asked.add(c.id);
      show(working.get(ev.sessionId) ?? "Kryn", t("notify.awaiting"));
    }
  }
}
