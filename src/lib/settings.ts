// Application-wide settings cache backed by config.db.
import { errorMessage, ipc } from "@/lib/ipc";
import { createSettingsCache } from "@/lib/settings-cache";
import { useUi } from "@/stores/ui";

export const settings = createSettingsCache(
  {
    list: ipc.settingsList,
    set: ipc.settingsSet,
    delete: ipc.settingsDelete,
  },
  (key, e) => useUi.getState().setPersistError(`${key}: ${errorMessage(e)}`),
);

/** Keys used by the UI. All UI settings live under the "ui." prefix. */
export const KEYS = {
  density: "ui.density",
  /** Absent: that of the system. */
  theme: "ui.theme",
  /** Estimated cost: shown or not, currency, prices given by the user (src/lib/cost.ts). */
  costs: "ui.costs",
  /** Notifications of Windows when Kryn is not in front. Absent: yes. */
  notifications: "ui.notifications",
  /** Look for a new version at startup and once a day. Absent: yes. */
  updates: "ui.updates",
  /** Shortcuts changed by the user (src/lib/shortcuts.ts). Absent: the defaults. */
  shortcuts: "ui.shortcuts",
  /** Absent: language of the system. */
  language: "ui.language",
  /** First steps: to be done (`true`) or over (`false`). Absent: not known yet. */
  welcome: "ui.welcome",
  mainLayout: "ui.layout.main",
  /** What is shown of the menu, the top bar and the Dashboard (src/lib/arrangement.ts). Absent: everything. */
  arrangement: "ui.arrangement",
  /** Last expanded sidebar width (px), restored when expanding after a restart. */
  sidebarWidth: "ui.sidebar.width",
  /** Id of the project opened last (restored at startup if it still exists). */
  currentProject: "ui.currentProject",
  /** Provider and model of the last session created or switched: default for new ones. */
  lastModel: "ui.lastModel",
  /** Proportions of the Sessions workspace panels (list, conversation, inspector). */
  workspaceLayout: "ui.layout.workspace",
  /** Widths in pixels of the list and of the details. They replace `workspaceLayout`, read until the first change. */
  sessionsWidth: "ui.sessions.width",
  inspectorWidth: "ui.inspector.width",
  /** Sessions screen: one session or several side by side ("focus" | "grid"). */
  sessionsView: "ui.sessions.view",
  /** Those shown side by side and their sizes, by project ({ [id or "none"]: Grid }, see stores/session-panels.ts). */
  sessionsGrids: "ui.sessions.grids",
  /** Bottom panel (terminals and commands of the agent): shown or not, height in pixels. */
  terminalOpen: "ui.terminal.open",
  terminalHeight: "ui.terminal.height",
  /** Its width in pixels when it is beside the page. */
  terminalWidth: "ui.terminal.width",
  /** Web preview: width in pixels, last address of each project ({ [id]: url }). */
  previewWidth: "ui.preview.width",
  previewUrls: "ui.preview.urls",
  /** Terminals opened again after a restart ({ projects, active, shells }, see stores/terminals.ts). */
  terminalTabs: "ui.terminal.tabs",
  /** Shell chosen last for a new terminal. Absent: PowerShell. */
  terminalShell: "ui.terminal.shell",
  /** Model preselected for new sessions ({ providerId, model }). Not a UI setting. */
  defaultModel: "models.default",
  /** Small model for side work ({ providerId, model, titles, commits }), read by the Rust side. Absent: none. */
  smallModel: "models.small",
  /** Answers with tool calls in one turn at most, read by the Rust side. Absent: 25. */
  maxRounds: "models.maxRounds",
  /** When Kryn proposes to summarize a conversation (src/lib/summary.ts). Absent: the default. */
  summaryAt: "ui.summaryAt",
  /** Whether the assistant can ask the agents, read by the Rust side. Absent: yes. */
  assistantAsks: "agents.assistantAsks",
} as const;

// Do not lose a pending write when the window closes. No window in the unit tests.
if (typeof window !== "undefined") window.addEventListener("beforeunload", () => void settings.flush());
