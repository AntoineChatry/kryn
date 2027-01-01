import { create } from "zustand";
import { translateMessage } from "@/i18n/messages";
import { named } from "@/lib/mention";
import { taken } from "@/lib/waiting";
import { errorMessage, ipc, type AttachmentMeta, type Message, type PermissionLevel, type Session, type SessionEvent, type Summary, type ToolUpdate } from "@/lib/ipc";
import type { SummaryAnswered } from "@/lib/summary";
import { KEYS, settings } from "@/lib/settings";
import { useAgents } from "./agents";
import { applyDelta, keepSessions, sameSessions, upsertMessage, withTheirAgents } from "./session-messages";
import { closePanel, evenGrid, keepPanels, NO_PANEL, openPanel, panelIds, readGrid, type Grid } from "./session-panels";
import { useDrafts } from "./drafts";
import { useSide } from "./side";

export interface LastModel {
  providerId: number;
  model: string;
}

/** `at`: milliseconds since 1970. */
export interface Retry {
  at: number;
  error: string;
}

/** A message not sent yet. */
export interface Draft {
  text: string;
  attachments: AttachmentMeta[];
}

interface SessionsState {
  /** Project whose sessions are listed; `null`: those without a project; `undefined`: none yet. */
  projectId: number | null | undefined;
  sessions: Session[];
  selectedId: number | null;
  /** Sessions shown side by side, the selected one included, and their sizes. Kept for each project. */
  grid: Grid;
  /** Running sessions that wait for their turn (see `Slots` in the backend). */
  queued: ReadonlySet<number>;
  /** Those whose provider is busy: when it is asked again, and what it answered. */
  retries: Record<number, Retry>;
  /** Messages by session id, loaded on demand, forgotten once the session is neither in a panel nor running. */
  messages: Record<number, Message[]>;
  /** Summaries sent in place of old messages, by session, loaded with its messages. */
  summaries: Record<number, Summary[]>;
  /** The oldest first. */
  toolUpdates: Record<number, ToolUpdate[]>;
  /** What was answered to the proposal of a summary, by session. */
  summaryAnswered: Record<number, SummaryAnswered>;
  /** Sessions being summarized. */
  compacting: ReadonlySet<number>;
  /** Output of the commands in progress, by tool call id. */
  outputs: Record<number, string>;
  /** Last error of an action or of a turn, shown above the composer of its session. */
  error: { sessionId: number | null; text: string } | null;
  /** Incremented on every session status change, any project (Dashboard refresh). */
  statusTick: number;
  /** Messages written while a session works, by session: not yet given to the model. */
  waiting: Record<number, string[]>;
  /** Messages the turn did not take, to put back in the box of their session. */
  givenBack: Record<number, Draft>;

  loadProject(projectId: number | null): Promise<void>;
  select(id: number | null): Promise<void>;
  /** Loads the messages of a session that is not in the list: an agent asked by another one. */
  load(id: number): Promise<void>;
  closePanel(id: number): void;
  /** Shows these sessions, and only them, side by side. */
  showTogether(ids: number[]): void;
  /** Sizes and places of the sessions side by side, as the user puts them. */
  arrange(grid: Grid): void;
  /** Once the sessions are side by side: adds the selected one, and reads the conversations not loaded yet. */
  showPanels(): void;
  /** Reads the list again: a session was made elsewhere. */
  refresh(): Promise<void>;
  create(providerId: number, model: string, agentId: number | null, ownCopy: boolean): Promise<Session | null>;
  send(id: number, text: string, attachments: AttachmentMeta[]): Promise<boolean>;
  /** Sessions whose message is on its way: reading a resource of an MCP server may take time. */
  sending: ReadonlySet<number>;
  cancel(id: number): Promise<void>;
  /** `/compact`: the next requests start from a summary of the conversation. `instruction`: what to keep. Whether it is done. */
  compact(id: number, instruction?: string): Promise<boolean>;
  removeSummary(id: number, summary: number): Promise<void>;
  /** `loseChanges`: what is not committed in its copy of the project. */
  remove(id: number, loseChanges: boolean): Promise<void>;
  rename(id: number, title: string): Promise<void>;
  setPinned(id: number, pinned: boolean): Promise<void>;
  setArchived(id: number, archived: boolean): Promise<void>;
  /** `null`: wakes it now. */
  setSnoozed(id: number, until: string | null): Promise<void>;
  /** Wakes the sessions whose time has come, all projects, and gives them. */
  wakeDue(): Promise<Session[]>;
  setModel(id: number, providerId: number, model: string): Promise<void>;
  /** Whether the level was changed. */
  setPermissionLevel(id: number, level: PermissionLevel): Promise<boolean>;
  /** Gives a session without agent the tools chosen for the assistant now. */
  updateTools(id: number): Promise<void>;
  /**
   * A message written while the session works: the model reads it after the current step. One for
   * another agent (`@name`) waits for the end of the answer.
   */
  tell(id: number, text: string): Promise<boolean>;
  /** Whether a message written during an answer names an agent that is not the one answering. */
  waitsForEnd(id: number, text: string): boolean;
  takeGivenBack(id: number): Draft | null;
  /** Puts this in the message box of the session, before what is being written. */
  giveBack(id: number, text: string, attachments?: AttachmentMeta[]): void;
  /** Starts the conversation again from this message of the user, which is returned. */
  restart(id: number, messageId: number, undo: boolean): Promise<Message | null>;
  apply(ev: SessionEvent): void;
  clearError(sessionId: number): void;
}

/** Between two displays of the answers being written, in milliseconds. */
const MIN_REST = 50;
const MAX_REST = 1000;
/** Before the messages of a session are read again when the last reading was not enough. */
const RELOAD_REST = 500;

export const useSessions = create<SessionsState>((set, get) => {
  const fail = (e: unknown, sessionId: number | null = null) => set({ error: { sessionId, text: errorMessage(e) } });

  const setRetry = (id: number, retry: Retry | null) => {
    const { [id]: before, ...others } = get().retries;
    if (retry) set({ retries: { ...others, [id]: retry } });
    else if (before) set({ retries: others });
  };

  const setQueued = (id: number, waits: boolean) => {
    if (get().queued.has(id) === waits) return;
    const queued = new Set(get().queued);
    if (waits) queued.add(id);
    else queued.delete(id);
    set({ queued });
  };

  const reloadList = async () => {
    const pid = get().projectId;
    if (pid === undefined) return;
    const sessions = await ipc.sessionsList(pid);
    if (get().projectId === pid) set((s) => ({ sessions: sameSessions(s.sessions, sessions) }));
  };

  /** Sessions that work, any project: `sessions` only has those of the current one. */
  const working = new Set<number>();
  /** Frees the conversations neither shown, in a panel nor running: read again when they are shown. */
  const forgetHidden = () =>
    set((s) => {
      const running = s.sessions.filter((x) => x.status === "running").map((x) => x.id);
      const kept = withTheirAgents(s.messages, [...panelIds(s.grid), ...(s.selectedId === null ? [] : [s.selectedId]), ...running, ...working, ...s.compacting]);
      return { messages: keepSessions(s.messages, kept), summaries: keepSessions(s.summaries, kept), toolUpdates: keepSessions(s.toolUpdates, kept) };
    });

  const giveBack = (id: number, text: string, attachments: AttachmentMeta[] = []) =>
    set((s) => {
      const before = s.givenBack[id];
      const all = before ? { text: `${before.text}\n\n${text}`, attachments: [...before.attachments, ...attachments] } : { text, attachments };
      return { givenBack: { ...s.givenBack, [id]: all } };
    });

  const ownAgent = (id: number) => get().sessions.find((x) => x.id === id)?.agent?.id ?? null;
  const namedAgent = (text: string) => named(text, useAgents.getState().agents)?.id ?? null;
  /** Agent of the last message sent by session, `null`: that of the session. It may still be answering. */
  const answering = new Map<number, number | null>();

  // Written as a turn was ending, or for another agent: sent once it has ended well, as one
  // message up to the next one for an agent; otherwise (stopped, failed) back in the box, as
  // those the turn gave back.
  const later = new Map<number, string[]>();
  const turnEnded = (id: number, status: string) => {
    // The turn takes no more: what was shown as waiting was taken, or given back.
    set((s) => {
      const { [id]: _done, ...waiting } = s.waiting;
      return { waiting };
    });
    const texts = later.get(id);
    if (!texts) return;
    later.delete(id);
    if (status !== "idle") return giveBack(id, texts.join("\n\n"));
    const next = texts.findIndex((text, i) => i > 0 && namedAgent(text) !== null);
    const [now, rest] = next === -1 ? [texts, []] : [texts.slice(0, next), texts.slice(next)];
    if (rest.length > 0) {
      later.set(id, rest);
      set((s) => ({ waiting: { ...s.waiting, [id]: rest } }));
    }
    void get()
      .send(id, now.join("\n\n"), [])
      .then((sent) => {
        if (sent) return;
        giveBack(id, now.join("\n\n"));
        // Nothing would send them any more.
        turnEnded(id, "error");
      });
  };

  /** Times the messages of a session changed: what was read before a change would undo it. */
  const changes = new Map<number, number>();
  const changed = (id: number) => changes.set(id, (changes.get(id) ?? 0) + 1);
  const reloadMessages = async (id: number) => {
    const before = changes.get(id);
    const [msgs, summaries, updates] = await Promise.all([ipc.sessionsMessages(id), ipc.sessionsSummaries(id), ipc.sessionsToolUpdates(id)]);
    if (changes.get(id) !== before) return reloadMessages(id);
    set((s) => ({
      messages: { ...s.messages, [id]: msgs },
      summaries: { ...s.summaries, [id]: summaries },
      toolUpdates: { ...s.toolUpdates, [id]: updates },
    }));
  };
  const reloadSummaries = async (id: number) => {
    const summaries = await ipc.sessionsSummaries(id);
    changed(id);
    if (get().messages[id]) set((s) => ({ summaries: { ...s.summaries, [id]: summaries } }));
  };

  type Piece = Extract<SessionEvent, { type: "delta" }>;
  /** Pieces of answers not shown yet. Shown together: several long answers at once would freeze the interface. */
  let pieces: Piece[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  let rest = MIN_REST;
  const reloading = new Set<number>();
  /** Adds them to their messages. Returns the sessions where something is missing before them. */
  const add = (some: Piece[]) => {
    const before = get().messages;
    let messages = before;
    const lost = new Set<number>();
    for (const p of some) {
      const msgs = messages[p.sessionId];
      if (!msgs || lost.has(p.sessionId)) continue;
      const next = applyDelta(msgs, p);
      if (next) messages = { ...messages, [p.sessionId]: next };
      else lost.add(p.sessionId);
    }
    if (messages !== before) set({ messages });
    return lost;
  };
  const take = (which: (p: Piece) => boolean) => {
    const taken = pieces.filter(which);
    if (taken.length) pieces = pieces.filter((p) => !which(p));
    return taken;
  };
  const showPieces = () => {
    const now = take((p) => !reloading.has(p.sessionId));
    for (const id of add(now)) {
      reloading.add(id);
      void reloadMessages(id)
        .catch(fail)
        .finally(() => {
          const lost = add([...now.filter((p) => p.sessionId === id), ...take((p) => p.sessionId === id)]);
          // Those still missing something are dropped. The database is up to 2 s late: it is not read without a pause.
          setTimeout(
            () => {
              reloading.delete(id);
              if (pieces.some((p) => p.sessionId === id)) showSoon();
            },
            lost.size ? RELOAD_REST : 0,
          );
        });
    }
  };
  const showSoon = () => {
    timer ??= setTimeout(() => {
      timer = undefined;
      const start = performance.now();
      showPieces();
      // Once drawn: the interface keeps two thirds of its time for the user.
      setTimeout(() => (rest = Math.min(MAX_REST, Math.max(MIN_REST, 2 * (performance.now() - start)))));
    }, rest);
  };

  const loading = new Set<number>();

  const savedGrids = () => settings.get<Record<string, Grid>>(KEYS.sessionsGrids, {});
  const savedGrid = () => {
    const { projectId, sessions } = get();
    return readGrid(savedGrids()[projectId ?? "none"], (id) => sessions.some((s) => s.id === id && !s.archived && !s.snoozedUntil));
  };
  /** The grid only compares the sessions of a duel: the one of the user is given back with the next session chosen. */
  let comparing = false;
  const saveGrid = () => {
    if (comparing) return;
    const { projectId, sessions } = get();
    // Nothing is known of the project while its list is read: a session of the one before may still arrive.
    if (projectId === undefined || sessions.length === 0) return;
    const key = projectId ?? "none";
    const grid = keepPanels(get().grid, (id) => sessions.some((s) => s.id === id));
    if (savedGrids()[key] !== grid) settings.set(KEYS.sessionsGrids, { ...savedGrids(), [key]: grid });
  };
  /** Whether the sessions are shown side by side. Otherwise, choosing one leaves them as they were put. */
  const together = () => settings.get<string>(KEYS.sessionsView, "focus") === "grid";
  const ownGrid = () => {
    comparing = false;
    set({ grid: savedGrid() });
  };
  /** `but`: read by the caller. */
  const loadPanels = (but?: number | null) => {
    const missing = panelIds(get().grid).filter((id) => id !== but && !get().messages[id]);
    // Some may have been closed meanwhile.
    void Promise.all(missing.map((id) => get().load(id))).then(forgetHidden);
  };

  return {
    projectId: undefined,
    sessions: [],
    selectedId: null,
    grid: NO_PANEL,
    queued: new Set(),
    retries: {},
    messages: {},
    summaries: {},
    toolUpdates: {},
    summaryAnswered: {},
    compacting: new Set<number>(),
    outputs: {},
    error: null,
    statusTick: 0,
    waiting: {},
    givenBack: {},

    async loadProject(projectId) {
      if (projectId === get().projectId && get().sessions.length > 0) return;
      comparing = false;
      set({ projectId, sessions: [], selectedId: null, grid: NO_PANEL, error: null });
      forgetHidden();
      try {
        const sessions = await ipc.sessionsList(projectId);
        if (get().projectId !== projectId) return;
        set({ sessions });
        comparing = false;
        const grid = savedGrid();
        set({ grid });
        // Side by side, the last session that was there: another one would be added to them.
        const first = (together() && sessions.find((s) => panelIds(grid).includes(s.id))) || sessions[0];
        if (first) await get().select(first.id);
        if (together() && get().projectId === projectId) get().showPanels();
      } catch (e) {
        fail(e);
      }
    },

    async select(id) {
      if (comparing && (id === null || !panelIds(get().grid).includes(id))) {
        ownGrid();
        if (together()) loadPanels(id);
      }
      set((s) => ({
        selectedId: id,
        grid: id === null || !together() ? s.grid : openPanel(s.grid, id, s.selectedId),
        error: s.error?.sessionId == null ? null : s.error,
      }));
      saveGrid();
      forgetHidden();
      if (id !== null && !get().messages[id]) {
        try {
          await reloadMessages(id);
          // Closed meanwhile.
          forgetHidden();
        } catch (e) {
          fail(e, id);
        }
      }
    },

    async load(id) {
      // Several places may ask: an older answer would replace what came since.
      if (loading.has(id)) return;
      loading.add(id);
      try {
        await reloadMessages(id);
      } catch (e) {
        fail(e, id);
      } finally {
        loading.delete(id);
      }
    },

    closePanel(id) {
      const { grid, next } = closePanel(get().grid, id);
      get().arrange(grid);
      if (get().selectedId === id) void get().select(next);
      else forgetHidden();
    },

    arrange(grid) {
      set({ grid });
      saveGrid();
    },

    showPanels() {
      const { grid, selectedId } = get();
      if (selectedId !== null) get().arrange(openPanel(grid, selectedId, null));
      loadPanels();
    },

    showTogether(ids) {
      if (ids.length === 0) return;
      comparing = true;
      set({ grid: evenGrid(ids), selectedId: ids[0] });
      loadPanels();
      forgetHidden();
    },

    refresh: reloadList,

    async create(providerId, model, agentId, ownCopy) {
      const pid = get().projectId;
      if (pid === undefined) return null;
      try {
        const s = await ipc.sessionsCreate(pid, providerId, model, agentId, ownCopy);
        // The model of an agent is not a choice for the other sessions.
        const agent = useAgents.getState().agents.find((a) => a.id === agentId);
        // Antigravity is chosen each time.
        if (!s.antigravity && (agent?.providerId !== providerId || agent.model !== model))
          settings.set(KEYS.lastModel, { providerId, model } satisfies LastModel);
        set((st) => ({ sessions: [s, ...st.sessions], messages: { ...st.messages, [s.id]: [] } }));
        await get().select(s.id);
        return s;
      } catch (e) {
        fail(e);
        return null;
      }
    },

    sending: new Set<number>(),

    async send(id, text, attachments) {
      if (get().sending.has(id)) return false;
      set((s) => ({ sending: new Set(s.sending).add(id) }));
      try {
        get().clearError(id);
        const asked = namedAgent(text);
        // Antigravity does not take the agents of Kryn: their name is only text for it.
        const held = get().sessions.find((s) => s.id === id)?.antigravity;
        const agent = held || asked === ownAgent(id) ? null : asked;
        await ipc.sessionsSend(id, text, attachments.map((a) => a.path), agent);
        answering.set(id, agent);
        return true;
      } catch (e) {
        fail(e, id);
        return false;
      } finally {
        set((s) => ({ sending: new Set([...s.sending].filter((x) => x !== id)) }));
      }
    },

    async cancel(id) {
      try {
        await ipc.sessionsCancel(id);
      } catch (e) {
        fail(e, id);
      }
    },

    async compact(id, instruction = "") {
      if (get().compacting.has(id)) {
        if (instruction) giveBack(id, `/compact ${instruction}`);
        return false;
      }
      get().clearError(id);
      set((s) => ({ compacting: new Set(s.compacting).add(id) }));
      let done = false;
      try {
        done = (await ipc.sessionsCompact(id, instruction)) !== null;
        if (done) await reloadSummaries(id);
      } catch (e) {
        fail(e, id);
      } finally {
        set((s) => ({ compacting: new Set([...s.compacting].filter((x) => x !== id)) }));
        if (!done && instruction) giveBack(id, `/compact ${instruction}`);
        // Without a summary, what was written meanwhile goes back to the box: sent now, the whole
        // conversation would go with it.
        turnEnded(id, done ? "idle" : "cancelled");
        forgetHidden();
      }
      return done;
    },

    async removeSummary(id, summary) {
      try {
        await ipc.sessionsSummaryRemove(summary);
        await reloadSummaries(id);
      } catch (e) {
        fail(e, id);
      }
    },

    async remove(id, loseChanges) {
      try {
        await ipc.sessionsDelete(id, loseChanges);
        useSide.getState().forget(id);
        useDrafts.getState().forget((place) => place.session === id);
        set((s) => {
          const { [id]: _waiting, ...waiting } = s.waiting;
          const { [id]: _back, ...givenBack } = s.givenBack;
          return { sessions: s.sessions.filter((x) => x.id !== id), waiting, givenBack, grid: closePanel(s.grid, id).grid };
        });
        later.delete(id);
        answering.delete(id);
        working.delete(id);
        setQueued(id, false);
        setRetry(id, null);
        forgetHidden();
        // The last one compared: one of the sessions of the user, another one would be added to them.
        if (comparing && panelIds(get().grid).length === 0) {
          ownGrid();
          if (together()) loadPanels();
        }
        if (get().selectedId === id) await get().select(panelIds(get().grid)[0] ?? get().sessions[0]?.id ?? null);
      } catch (e) {
        fail(e);
      }
    },

    async rename(id, title) {
      try {
        const s = await ipc.sessionsRename(id, title);
        set((st) => ({ sessions: st.sessions.map((x) => (x.id === id ? s : x)) }));
      } catch (e) {
        fail(e, id);
      }
    },

    async setPinned(id, pinned) {
      try {
        await ipc.sessionsSetPinned(id, pinned);
        // Its place in the list changes.
        await reloadList();
      } catch (e) {
        fail(e, id);
      }
    },

    async setSnoozed(id, until) {
      try {
        await ipc.sessionsSetSnoozed(id, until);
        await reloadList();
      } catch (e) {
        fail(e, id);
      }
    },

    async wakeDue() {
      const woken = await ipc.sessionsWakeDue();
      if (woken.length > 0) await reloadList();
      return woken;
    },

    async setArchived(id, archived) {
      try {
        await ipc.sessionsSetArchived(id, archived);
        await reloadList();
      } catch (e) {
        fail(e, id);
      }
    },

    async setModel(id, providerId, model) {
      try {
        const s = await ipc.sessionsSetModel(id, providerId, model);
        if (!s.antigravity) settings.set(KEYS.lastModel, { providerId, model } satisfies LastModel);
        set((st) => ({ sessions: st.sessions.map((x) => (x.id === id ? s : x)) }));
      } catch (e) {
        fail(e, id);
      }
    },

    async setPermissionLevel(id, level) {
      try {
        const s = await ipc.sessionsSetPermissionLevel(id, level);
        set((st) => ({ sessions: st.sessions.map((x) => (x.id === id ? s : x)) }));
        return true;
      } catch (e) {
        fail(e, id);
        return false;
      }
    },

    async updateTools(id) {
      get().clearError(id);
      try {
        const s = await ipc.sessionsUpdateTools(id);
        set((st) => ({ sessions: st.sessions.map((x) => (x.id === id ? s : x)) }));
        const updates = await ipc.sessionsToolUpdates(id);
        changed(id);
        if (get().messages[id]) set((st) => ({ toolUpdates: { ...st.toolUpdates, [id]: updates } }));
      } catch (e) {
        fail(e, id);
      }
    },

    waitsForEnd(id, text) {
      const asked = namedAgent(text);
      return asked !== null && asked !== (answering.get(id) ?? ownAgent(id));
    },

    async tell(id, text) {
      get().clearError(id);
      // Shown at once: the turn may store it before this call returns. Before those that the
      // turn does not take.
      const other = get().waitsForEnd(id, text);
      set((s) => {
        const all = s.waiting[id] ?? [];
        const place = other ? all.length : Math.max(all.length - (later.get(id)?.length ?? 0), 0);
        return { waiting: { ...s.waiting, [id]: [...all.slice(0, place), text, ...all.slice(place)] } };
      });
      try {
        // Taken by the turn under way; otherwise it is ending: sent when it has ended.
        if (other || !(await ipc.sessionsTell(id, text))) {
          later.set(id, [...(later.get(id) ?? []), text]);
          const status = get().sessions.find((x) => x.id === id)?.status;
          if (status !== "running" && !get().compacting.has(id)) turnEnded(id, status ?? "idle");
        }
        return true;
      } catch (e) {
        set((s) => ({ waiting: { ...s.waiting, [id]: (s.waiting[id] ?? []).filter((t) => t !== text) } }));
        fail(e, id);
        return false;
      }
    },

    giveBack,

    takeGivenBack(id) {
      const back = get().givenBack[id];
      if (back === undefined) return null;
      set((s) => {
        const { [id]: _taken, ...givenBack } = s.givenBack;
        return { givenBack };
      });
      return back;
    },

    async restart(id, messageId, undo) {
      let m: Message;
      try {
        m = await ipc.sessionsRestart(id, messageId, undo);
        changed(id);
        // They were about what is hidden now.
        useSide.getState().clear(id);
      } catch (e) {
        // Some changes may be undone already.
        if (undo) await reloadMessages(id).catch(() => {});
        fail(e, id);
        return null;
      }
      // The message is hidden: it is given back even if the display cannot follow.
      await Promise.all([reloadMessages(id), reloadList()]).catch((e) => fail(e, id));
      return m;
    },

    apply(ev) {
      if (ev.type === "delta") {
        if (!get().messages[ev.sessionId]) return;
        pieces.push(ev);
        return showSoon();
      }
      // What was written before it comes first. If something is missing there, a message brings all of its text.
      const late = take((p) => p.sessionId === ev.sessionId);
      if (add(late).size && ev.type !== "message") void reloadMessages(ev.sessionId).catch(fail);
      const msgs = get().messages[ev.sessionId];
      switch (ev.type) {
        case "output":
          set((s) => ({ outputs: { ...s.outputs, [ev.callId]: ev.text } }));
          break;
        case "message":
          changed(ev.sessionId);
          if (ev.message.toolCalls.some((c) => c.id in get().outputs && c.status !== "running")) {
            const ended = new Set(ev.message.toolCalls.filter((c) => c.status !== "running").map((c) => c.id));
            set((s) => ({ outputs: Object.fromEntries(Object.entries(s.outputs).filter(([id]) => !ended.has(Number(id)))) }));
          }
          if (msgs) set((s) => ({ messages: { ...s.messages, [ev.sessionId]: upsertMessage(msgs, ev.message) } }));
          if (ev.message.role === "user") {
            const left = taken(get().waiting[ev.sessionId] ?? [], ev.message.content);
            if (left) set((s) => ({ waiting: { ...s.waiting, [ev.sessionId]: left } }));
          }
          break;
        case "unsent":
          giveBack(ev.sessionId, ev.text);
          break;
        case "queued":
          setQueued(ev.sessionId, ev.queued);
          break;
        case "retry":
          setRetry(ev.sessionId, ev.seconds === null ? null : { at: Date.now() + ev.seconds * 1000, error: translateMessage(ev.error) });
          break;
        case "status":
          if (ev.status === "running") working.add(ev.sessionId);
          else {
            working.delete(ev.sessionId);
            setQueued(ev.sessionId, false);
            setRetry(ev.sessionId, null);
            if (!get().compacting.has(ev.sessionId)) turnEnded(ev.sessionId, ev.status);
          }
          set((s) => ({
            statusTick: s.statusTick + 1,
            sessions: s.sessions.map((x) => (x.id === ev.sessionId && x.status !== ev.status ? { ...x, status: ev.status } : x)),
          }));
          if (ev.status !== "running") forgetHidden();
          // Title (first message) and ordering change during a turn.
          void reloadList().catch(fail);
          // Nothing when no small model writes the titles. A failure only leaves the title.
          if (ev.status === "idle")
            void ipc.assistTitle(ev.sessionId).then(
              (s) => s && reloadList(),
              () => {},
            );
          break;
        case "failed":
          working.delete(ev.sessionId);
          setQueued(ev.sessionId, false);
          setRetry(ev.sessionId, null);
          turnEnded(ev.sessionId, "error");
          set({ error: { sessionId: ev.sessionId, text: translateMessage(ev.error) } });
          void reloadList().catch(fail);
          if (msgs) void reloadMessages(ev.sessionId).then(forgetHidden, fail);
          break;
      }
    },

    clearError: (id) => set((s) => ({ error: s.error && (s.error.sessionId ?? id) === id ? null : s.error })),
  };
});
