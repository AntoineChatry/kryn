import { create } from "zustand";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type AttachmentMeta, type Message, type PermissionLevel, type Session, type SessionEvent } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { useAgents } from "./agents";
import { applyDelta, upsertMessage } from "./session-messages";
import { closePanel, openPanel } from "./session-panels";

export interface LastModel {
  providerId: number;
  model: string;
}

interface SessionsState {
  /** Project whose sessions are listed. */
  projectId: number | null;
  sessions: Session[];
  selectedId: number | null;
  /** Sessions shown side by side, the selected one included. */
  panels: number[];
  /** Running sessions that wait for their turn (see `Slots` in the backend). */
  queued: ReadonlySet<number>;
  /** Messages by session id, loaded on demand. */
  messages: Record<number, Message[]>;
  /** Output of the commands in progress, by tool call id. */
  outputs: Record<number, string>;
  /** Last error of an action or of a turn, shown above the composer of its session. */
  error: { sessionId: number | null; text: string } | null;
  /** Incremented on every session status change, any project (Dashboard refresh). */
  statusTick: number;

  loadProject(projectId: number | null): Promise<void>;
  select(id: number | null): Promise<void>;
  closePanel(id: number): void;
  create(providerId: number, model: string, agentId: number | null, ownCopy: boolean): Promise<Session | null>;
  send(id: number, text: string, attachments: AttachmentMeta[]): Promise<boolean>;
  cancel(id: number): Promise<void>;
  /** `loseChanges`: what is not committed in its copy of the project. */
  remove(id: number, loseChanges: boolean): Promise<void>;
  rename(id: number, title: string): Promise<void>;
  setModel(id: number, providerId: number, model: string): Promise<void>;
  setPermissionLevel(id: number, level: PermissionLevel): Promise<void>;
  /** Starts the conversation again from this message of the user, which is returned. */
  restart(id: number, messageId: number): Promise<Message | null>;
  apply(ev: SessionEvent): void;
  clearError(sessionId: number): void;
}

export const useSessions = create<SessionsState>((set, get) => {
  const fail = (e: unknown, sessionId: number | null = null) => set({ error: { sessionId, text: errorMessage(e) } });

  const setQueued = (id: number, waits: boolean) => {
    if (get().queued.has(id) === waits) return;
    const queued = new Set(get().queued);
    if (waits) queued.add(id);
    else queued.delete(id);
    set({ queued });
  };

  const reloadList = async () => {
    const pid = get().projectId;
    if (pid === null) return;
    const sessions = await ipc.sessionsList(pid);
    if (get().projectId === pid) set({ sessions });
  };

  const reloadMessages = async (id: number) => {
    const msgs = await ipc.sessionsMessages(id);
    set((s) => ({ messages: { ...s.messages, [id]: msgs } }));
  };

  return {
    projectId: null,
    sessions: [],
    selectedId: null,
    panels: [],
    queued: new Set(),
    messages: {},
    outputs: {},
    error: null,
    statusTick: 0,

    async loadProject(projectId) {
      if (projectId === get().projectId && get().sessions.length > 0) return;
      set({ projectId, sessions: [], selectedId: null, panels: [], error: null });
      if (projectId === null) return;
      try {
        const sessions = await ipc.sessionsList(projectId);
        if (get().projectId !== projectId) return;
        set({ sessions });
        if (sessions[0]) await get().select(sessions[0].id);
      } catch (e) {
        fail(e);
      }
    },

    async select(id) {
      set((s) => ({
        selectedId: id,
        panels: id === null ? s.panels : openPanel(s.panels, id, s.selectedId),
        error: s.error?.sessionId == null ? null : s.error,
      }));
      if (id !== null && !get().messages[id]) {
        try {
          await reloadMessages(id);
        } catch (e) {
          fail(e, id);
        }
      }
    },

    closePanel(id) {
      const { panels, next } = closePanel(get().panels, id);
      set({ panels });
      if (get().selectedId === id) void get().select(next);
    },

    async create(providerId, model, agentId, ownCopy) {
      const pid = get().projectId;
      if (pid === null) return null;
      try {
        const s = await ipc.sessionsCreate(pid, providerId, model, agentId, ownCopy);
        // The model of an agent is not a choice for the other sessions.
        const agent = useAgents.getState().agents.find((a) => a.id === agentId);
        if (agent?.providerId !== providerId || agent.model !== model)
          settings.set(KEYS.lastModel, { providerId, model } satisfies LastModel);
        set((st) => ({ sessions: [s, ...st.sessions], messages: { ...st.messages, [s.id]: [] } }));
        await get().select(s.id);
        return s;
      } catch (e) {
        fail(e);
        return null;
      }
    },

    async send(id, text, attachments) {
      try {
        get().clearError(id);
        await ipc.sessionsSend(id, text, attachments.map((a) => a.path));
        return true;
      } catch (e) {
        fail(e, id);
        return false;
      }
    },

    async cancel(id) {
      try {
        await ipc.sessionsCancel(id);
      } catch (e) {
        fail(e, id);
      }
    },

    async remove(id, loseChanges) {
      try {
        await ipc.sessionsDelete(id, loseChanges);
        set((s) => {
          const { [id]: _gone, ...messages } = s.messages;
          return { sessions: s.sessions.filter((x) => x.id !== id), messages, panels: s.panels.filter((x) => x !== id) };
        });
        if (get().selectedId === id) await get().select(get().panels[0] ?? get().sessions[0]?.id ?? null);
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

    async setModel(id, providerId, model) {
      try {
        const s = await ipc.sessionsSetModel(id, providerId, model);
        settings.set(KEYS.lastModel, { providerId, model } satisfies LastModel);
        set((st) => ({ sessions: st.sessions.map((x) => (x.id === id ? s : x)) }));
      } catch (e) {
        fail(e, id);
      }
    },

    async setPermissionLevel(id, level) {
      try {
        const s = await ipc.sessionsSetPermissionLevel(id, level);
        set((st) => ({ sessions: st.sessions.map((x) => (x.id === id ? s : x)) }));
      } catch (e) {
        fail(e, id);
      }
    },

    async restart(id, messageId) {
      let m: Message;
      try {
        m = await ipc.sessionsRestart(id, messageId);
      } catch (e) {
        fail(e, id);
        return null;
      }
      // The message is hidden: it is given back even if the display cannot follow.
      await Promise.all([reloadMessages(id), reloadList()]).catch((e) => fail(e, id));
      return m;
    },

    apply(ev) {
      const msgs = get().messages[ev.sessionId];
      switch (ev.type) {
        case "output":
          set((s) => ({ outputs: { ...s.outputs, [ev.callId]: ev.text } }));
          break;
        case "message":
          if (ev.message.toolCalls.some((c) => c.id in get().outputs && c.status !== "running")) {
            const ended = new Set(ev.message.toolCalls.filter((c) => c.status !== "running").map((c) => c.id));
            set((s) => ({ outputs: Object.fromEntries(Object.entries(s.outputs).filter(([id]) => !ended.has(Number(id)))) }));
          }
          if (msgs) set((s) => ({ messages: { ...s.messages, [ev.sessionId]: upsertMessage(msgs, ev.message) } }));
          break;
        case "delta": {
          if (!msgs) break;
          const next = applyDelta(msgs, ev);
          if (next) set((s) => ({ messages: { ...s.messages, [ev.sessionId]: next } }));
          else void reloadMessages(ev.sessionId).catch(fail);
          break;
        }
        case "queued":
          setQueued(ev.sessionId, ev.queued);
          break;
        case "status":
          if (ev.status !== "running") setQueued(ev.sessionId, false);
          set((s) => ({
            statusTick: s.statusTick + 1,
            sessions: s.sessions.map((x) => (x.id === ev.sessionId ? { ...x, status: ev.status } : x)),
          }));
          // Title (first message) and ordering change during a turn.
          void reloadList().catch(fail);
          break;
        case "failed":
          setQueued(ev.sessionId, false);
          set({ error: { sessionId: ev.sessionId, text: translateMessage(ev.error) } });
          void reloadList().catch(fail);
          if (msgs) void reloadMessages(ev.sessionId).catch(fail);
          break;
      }
    },

    clearError: (id) => set((s) => ({ error: s.error && (s.error.sessionId ?? id) === id ? null : s.error })),
  };
});
