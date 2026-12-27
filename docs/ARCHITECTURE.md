# Kryn: architecture (current state)

This document describes **what is implemented**. The target and the reasons are in
[DESIGN.md](DESIGN.md). Updated at every step.

**Current version: 0.3.0. MVP 1 to 4 are finished (external agents paused, except Antigravity); what each version adds is in its release notes ([release-notes.md](release-notes.md)).**

## Frontend

| File | Role |
|---|---|
| `src/App.tsx` | Startup: `app_status`, loading of the `ui.*` settings, projects and providers, then the shell; listens to `kryn://session` events; refreshes the runtime state every 30 s and at the end of each answer |
| `src/components/layout/AppShell.tsx` | Horizontal `Group` (`react-resizable-panels` v4): sidebar in pixels (240 by default, 180–360, 48 when collapsed) + central area, itself above the bottom panel. Each side can be changed (see Customization). Shortcuts |
| `src/components/layout/Sidebar.tsx`, `TopBar.tsx` | Navigation, state of the providers turned on (reachable, loaded models, VRAM) and "Current project" card at the bottom of the sidebar, top bar (current project and branch) |
| `src/features/dashboard/DashboardPage.tsx` | Active sessions (`sessions/ActiveSessions.tsx`, also in Monitoring: generating an answer, all projects, each followed by the agents it asked that are working, with their task (`sessions_active_asked`); live duration; click = open the session, or the one an agent works for), plans under way, recent projects (last 5 opened), model servers (reachable, loaded models, VRAM, loaded context), recent activity (`events` journal) |
| `src/features/welcome/Welcome.tsx`, `first-steps.ts` | First steps of a new user, in place of the Dashboard: a model, a folder, a first request (see "First steps") |
| `src/features/monitoring/MonitoringPage.tsx`, `History.tsx` | Load of the computer (measured every 2 s while the screen is shown, curves of the last 2 minutes, not stored), active sessions, use of each model over a period |
| `src/features/logs/LogsPage.tsx`, `src/lib/log.ts` | Log by pages of 100, by source or problems only; the first page is read again when a session changes state, the older ones stay; click on a session = open it |
| `src/features/projects/ProjectsPage.tsx` | Project list (name, path, git state, last opening), details and actions, confirmation before removal |
| `src/features/plans/PlansPage.tsx`, `src/stores/plans.ts`, `src/lib/plans.ts` | Plans of the current project: request, draft to change and approve, progress of the tasks; refreshed by `kryn://plan` events |
| `src/features/duels/`, `src/stores/duels.ts`, `src/lib/duels.ts` | Duels, in the Sessions screen: form of a new one, comparison, their sessions grouped in the list; refreshed by `kryn://duel` events |
| `src/features/sessions/UntilPasses.tsx`, `src/stores/loops.ts` | "Until it passes", above the message being written; kept up to date by `kryn://loop` events |
| `src/features/schedules/SchedulesPage.tsx`, `src/stores/schedules.ts`, `src/lib/schedules.ts` | Scheduled tasks of every project: form, next time, missed one to launch or ignore, last 5 runs with their tokens and cost; refreshed by `kryn://schedule` events |
| `src/features/updates/UpdateDialog.tsx`, `src/features/settings/UpdatesSection.tsx`, `src/stores/updates.ts` | New versions of Kryn: button of the top bar, window with the notes, progress of the download; check at startup and once a day, unless turned off (`ui.updates`) |
| `src/stores/projects.ts` | Project state (zustand): list, current project, git state per project, last error |
| `src/features/git/GitPage.tsx`, `files.tsx` | Git screen of the current project: changes and commit, history, branches; file name and diff, also used by the question before a commit of the agent |
| `src/features/files/FilesPage.tsx`, `FileDialogs.tsx`, `FileView.tsx`, `CodeView.tsx`, `Editor.tsx`, `UnsavedDialog.tsx`, `shown.ts`, `src/stores/drafts.ts`, `src/lib/language.ts`, `src/lib/indent.ts` | Files screen: tree, search by name, creation, renaming and deletion, text of a file with its colours, editor, texts not saved; opening a file from another screen (`editFile`). The choice of a copy (`features/git/Places.tsx`) is shared with the Git screen |
| `src/features/git/Github.tsx`, `GithubDetail.tsx`, `GithubNew.tsx`, `src/lib/github-text.ts` | GitHub tab of the Git screen: lists, an issue or a pull request, creation of a pull request; the text given to a session |
| `src/features/preview/PreviewPanel.tsx`, `src/stores/preview.ts`, `src/lib/preview-text.ts` | Web preview: its bar and the place of the page; what is remembered; the address typed and the text of the element chosen |
| `src/features/providers/ProvidersPage.tsx` | Provider list with a switch to turn each one on or off, form (type, name, address; presets only fill the form), API key, connection test, model table (click = model parameters, star = default model), confirmed deletion |
| `src/features/providers/ModelParamsPanel.tsx`, `src/lib/model-params.ts` | Generation parameters of a model: empty fields = value of the server, decimal comma accepted, `num_ctx` shown for Ollama only, back to the server values |
| `src/features/agents/AgentsPage.tsx`, `identity.tsx`, `LookPicker.tsx`, `src/stores/agents.ts` | Agents: cards, form (name, role, look, instructions, model, tools, level), duplicate, original settings of a preset, confirmed deletion; changes not saved are kept until the application closes; tile, colour and name of an agent, used on the other screens |
| `src/features/mcp/McpPage.tsx`, `src/stores/mcp.ts` | MCP servers: list with a switch, form (name; program, arguments and variables, or address and headers), signing in, state, error, tools, messages of the server, restart, confirmed deletion |
| `src/stores/providers.ts` | Provider state (zustand): configuration, test result, models, runtime state |
| `src/features/sessions/SessionsPage.tsx` | Agent workspace: nested `Group` (session list 230 px, conversation, inspector 300 px; widths kept in `ui.sessions.width` and `ui.inspector.width`; the older `ui.layout.workspace` is read until the first change), session creation (agent, then model: that of the agent, the default one or the last choice, kept in `ui.lastModel`), confirmed deletion |
| `src/features/sessions/Conversation.tsx` | Header (title that can be renamed, status, model picker), messages (Markdown, collapsible reasoning, tool calls, errors, stops, metrics), input area (Enter sends, Shift+Enter adds a line, attached files, Stop) |
| `src/features/sessions/shown.ts` | Only the last 60 messages of a conversation are drawn; twice as many each time the user comes near the top, without moving what is in sight. Older ones go again at the end of the conversation, except while text is selected. The search draws up to the message found |
| `src/features/sessions/ToolCallView.tsx`, `DiffView.tsx` | A tool call: state, arguments, result, question to the user; diff of a proposed change |
| `src/features/terminal/BottomPanel.tsx`, `src/stores/terminals.ts` | Bottom panel, on every screen: tab of the agent commands (Sessions screen) and one tab per terminal of the user |
| `src/features/terminal/terminal.ts`, `src/lib/batch.ts` | One terminal (xterm.js) and its link with the shell, kept outside React so that changing tab or screen loses nothing; calls sent one at a time, in order |
| `src/features/terminal/search.ts`, `SearchBar.tsx` | Search in one terminal (`@xterm/addon-search`): its state belongs to the terminal, its bar is drawn over it |
| `src/features/terminal/links.ts` | Addresses of a terminal opened with Ctrl+click (`@xterm/addon-web-links`) |
| `src/features/terminal/RunMenu.tsx`, `address.ts` | Play button of the top bar: launches a command of the project; the address its server writes |
| `src/features/sessions/AgentTerminal.tsx` | Tab "Agent commands", read-only: what the agent ran in the session and its output, live. It appears with the first command; a button in the header of the session shows or hides it |
| `src/features/providers/ChatgptSection.tsx`, `src/features/sessions/ChatgptPlan.tsx` | Sign-in to ChatGPT in Providers; "Using ChatGPT plan" next to the message |
| `src/features/sessions/AgyCall.tsx`, `AgyQuota.tsx`, `src/stores/antigravity.ts` | Conversation of Antigravity: what it does and asks, what is left of its quota |
| `src/features/sessions/Inspector.tsx`, `WorkTabs.tsx` | Tabs of the session: Context (project instructions, maximum and loaded context), Files (attached, read and changed by the agent), Changes (diffs, undo), Tools (tools offered, what is allowed for the session), Details (model, provider, duration, tokens, throughput and its source, VRAM), which says when the server does not give a value |
| `src/features/sessions/ModelPicker.tsx`, `useChatModels.ts` | Model picker grouped by provider turned on (chat or unknown models, loaded models marked) |
| `src/features/sessions/ContextGauge.tsx`, `src/lib/context.ts` | Gauge next to the message being written: tokens the server counted for the last answer (sent and generated) out of the context loaded, warning from 80%, or when a local server counts at least 10% less than before (it left the beginning out). The maximum of a model is only used for servers that do not say what they have loaded (remote APIs); without a known size, only the tokens are shown |
| `src/features/sessions/Summary.tsx`, `src/lib/summary.ts` | `/compact`: progress, mark after the last message summarized (text, tokens before and after, whether it is used, removal), summary that the requests to a server start from |
| `src/stores/sessions.ts`, `session-messages.ts` | Session state (zustand): list of the current project, messages per session, deltas applied with a check of positions (reload from the database on a gap); a conversation neither in a panel nor running is forgotten, and read again when shown |
| `src/stores/unsent.ts` | What is written in the message box of each session and not sent: kept while another view is shown, and found again after a restart |
| `src/lib/mermaid/`, `src/components/Diagram.tsx` | Mermaid diagrams of the answers, without the Mermaid library: `flow.ts`, `classes.ts`, `state.ts` and `er.ts` read a text that `layout.ts` places (ranks, order, positions; subgraphs as frames, laid out alone when they have a direction of their own); `sequence.ts`, `pie.ts`, `mindmap.ts`, `timeline.ts` and `gantt.ts` read and place theirs; `Diagram.tsx` draws it as SVG elements made by React (**no HTML from the model**, only plain colours kept from its styles, links and `click` ignored). `draw` returns `null` for another type, a line not understood or a diagram too large (150 nodes, 500 attributes, 12 slices, 100 tasks, 1000 characters in a line): the block then stays as code and says so. Refused too: a state named in two composite states, two different links from an entity to itself, and, in a Gantt chart, dates that cannot be computed, a word of `excludes` or `includes` that is neither a day nor a date, and a plan where more than 50,000 days have to be gone through (all of them excluded, for instance). The excluded days lengthen the tasks by the rule of Mermaid 11 (`checkTaskDates` and `fixTaskDates` of `ganttDb.js`), whose oddities are kept: a second `excludes` line replaces the first, and only an end written as `YYYY-MM-DD` is never moved. Not followed: the `direction` of a subgraph with a link from the outside to one of its nodes (as in Mermaid), the width of a line in `linkStyle`, the colours of `rect`, the side of a note on a state, the styles of a composite state, the clouds and explosions of a mindmap (drawn as plainer shapes) and its icons, the `tickInterval` and today line of a Gantt chart, and an `axisFormat` with other codes than the plain ones (`%Y %m %d %b %H:%M`…). Drawn once the answer is complete |
| `src/components/Markdown.tsx`, `src/lib/highlight.ts` | Markdown (`react-markdown` + `remark-gfm`, **no raw HTML**, images not loaded, links opened in the system browser through `open_external`, http(s) only); Shiki highlighting (`shiki/core` + JavaScript regular expression engine, no WebAssembly; languages loaded on demand; no highlighting while streaming) |
| `src/i18n/` | Translations, see "Languages" |
| `src/lib/format.ts` | Event labels, relative time, git summary, sizes, context (k tokens) |
| `src/features/settings/SettingsPage.tsx` | Language, theme, density, layout reset, customization, updates, notifications, answers in a row of an agent, small model, estimated cost, shortcuts, vault, data folder |
| `src/features/settings/VaultSection.tsx` | Vault: where its key is and moving it, what each secret is for (never its value), deleting one that nothing uses, new vault when the key is lost |
| `src/features/settings/DataSection.tsx` | Data folder, saving and restoring a backup (see "Backup") |
| `src/features/settings/RestoredDialog.tsx` | After a restart: what was restored and where what was there before is, or why nothing was; why an update could not save the data first |
| `src/lib/settings-cache.ts` | Settings cache: synchronous reads, writes grouped by key (300 ms), errors reported |
| `src/lib/settings.ts` | The cache connected to the IPC; `KEYS`; pending writes sent when the window closes |
| `src/lib/shortcuts.ts` | Single list of shortcuts with their defaults, changes of the user (`useShortcutKeys`), matching and recording of keys |
| `src/features/settings/ArrangementSection.tsx`, `src/lib/arrangement.ts` | Customization: what is shown of the menu, the top bar and the Dashboard, in which order, and the screen at startup (see "Customization") |
| `src/stores/ui.ts` | UI state (zustand): view, density, language, sidebar, errors |
| `src/components/ui/` | shadcn/ui components (Radix, `radix-nova` style), theme in `globals.css`; `status-pill.tsx` (DESIGN §5.0), `switch.tsx` |
| `src/components/layout/SectionCard.tsx` | Bordered panel with an icon + title header (DESIGN §5.0) |

Existing screens: **Dashboard**, **Projects**, **Sessions**, **Git**, **Plans**, **Scheduled**, **Agents**, **Providers**, **MCP servers**, **Monitoring**, **Logs** and **Settings**. There is no separate "Models" screen: the model list, parameters and default model are in Providers.

Top bar: current project and branch (or "No project open"), title of the view, real state (ready, storage unavailable or failed save), access to Settings. The model of a session is shown in the conversation header.

### Languages

- `i18next`, with one file of texts per language (`src/i18n/en.json`, `fr.json`, `es.json`, `pt.json`), bundled. `t()` is typed: an unknown key does not compile.
- Language: that of the system if available, English otherwise, unless chosen in Settings (`ui.language`). The shell is mounted again when it changes, so texts must be read while rendering, never when a module loads.
- **The Rust side only writes English**: errors, reasons of the permission questions, exports. The same text goes to the model and to the history. `translateMessage` (`src/i18n/messages.ts`) recognises the known messages when they are displayed and translates them with `fr.messages.json`, `es.messages.json` or `pt.messages.json`, whose keys are the texts of the sources; an unknown message stays in English.
- Tool results are shown as they were sent to the model, in English.
- Tests check that all languages have the same texts, variables and plurals, that the messages written directly in a `CoreError` or a permission decision are translated, and that no translation is outdated. A message built elsewhere (`git.rs`, `llm/http.rs`) must be added to the catalogue by hand.

### What is remembered

| Data | Where |
|---|---|
| Density | `config.db` → `ui.density` (`compact` \| `comfortable`) |
| Theme | `config.db` → `ui.theme` (`night` \| `graphite` \| `light`; absent: that of Windows) |
| Estimated cost | `config.db` → `ui.costs` (`{ enabled, currency, prices: [{ model, providerId, input, output, cacheRead, cacheWrite }] }`, per million tokens) |
| Notifications | `config.db` → `ui.notifications` (`false` when turned off; absent: on) |
| Small model | `config.db` → `models.small` (`{ providerId, model, titles, commits }`; absent: none) |
| Shortcuts | `config.db` → `ui.shortcuts` (`{ [action]: { ctrl, alt, shift, key, code } | null }`, only the changed ones; `null`: none) |
| Customization | `config.db` → `ui.arrangement` (`{ menu, menuHidden, blocks, blocksHidden, buttonsHidden, footerHidden, start, menuSide, terminalSide, previewSide, listSide, inspectorSide, inspector }`; absent: everything, in the usual order) |
| Language | `config.db` → `ui.language` (absent: that of the system) |
| Panel proportions | `config.db` → `ui.layout.main` (`{ panelId: % }`, `requestedLayout` of the library) |
| First steps | `config.db` → `ui.welcome` (`true`: to be done, `false`: over; written at the first startup) |
| Current project | `config.db` → `ui.currentProject` (id; ignored at startup if the project is gone) |
| Last open width of the sidebar | `config.db` → `ui.sidebar.width` (px): the library only remembers the size before collapsing in memory |
| Bottom panel | `config.db` → `ui.terminal.open`, `ui.terminal.height` and `ui.terminal.width` (px, under the page or beside it), `ui.terminal.tabs` (project and shell of each terminal, tab on screen), `ui.terminal.shell` (the one chosen last; absent: PowerShell) |
| Messages not sent yet, with the paths of their attached files | `data.db` → `unsent_messages`, one row by session |
| Captures of the web preview, images pasted | `%LOCALAPPDATA%\dev.kryn.app\captures\`, removed after a day, at startup or at the next capture, unless a message not sent yet has them |
| Web preview | `config.db` → `ui.preview.width` (px), `ui.preview.urls` (`{ [project id]: last address }`); closed at startup |
| Size, position, maximised state of the window | `.window-state.json` in the data folder (official plugin `tauri-plugin-window-state`, saved on close) |

Density changes the root text size (16 px in compact, 18 px in comfortable) and the Tailwind spacing variable (`--spacing`: 0.2 rem, then 0.25 rem). Text sizes and widths are therefore written in rem, never in px. The terminal and the panels sized by hand keep their size.

### First steps

Shown in place of the Dashboard until a first session is created or the user skips them; closing Kryn in between does not end them. At the first startup with this setting, someone who already has a provider and a project does not see them, and removing everything later does not bring them back.

- **Model**: `providers_find` asks the usual addresses of Ollama and LM Studio (`LOCAL` in `providers/presets.ts`, the presets of the Providers screen) which models that can chat they have. This is the only time a server is contacted without being registered, and only on this computer. The provider is saved when the user clicks. For an online one, it is saved turned off, then its key goes to the vault, then it is turned on: nothing is asked without the key. "Other…" takes the address of any OpenAI-compatible service, with or without a key; its name is that of the server, and correcting the address changes the same provider.
- **Folder**: the usual picker, with a note if the folder is not a Git repository or if Git is missing. "Continue without a folder" leads to a request without a project.
- **Request**: a session with the assistant, at the Confirm level. The model is only proposed if there is a reason to (`proposedModel`): already used, the only one, or loaded and able to use tools. A warning tells when it will not be able to read the files.

### Small model

Optional, off until the user chooses one in Settings (`models.small`, read by `kryn_core::assist`): a second model, quick and cheap, for side work, with no tools and its own parameters (`model_params`).

- **Titles** (`titles`): when a turn of a session of the user ends, `assist_title` sends the first message and the first answer (cut to 2000 and 1500 characters) and asks for at most 6 words. Only while the title is still the one taken from the first message (`sessions::first_title`): a session renamed by the user is never touched, and `sessions::retitle` changes it only if it has not changed meanwhile. The answer loses its reasoning (`</think>`), quotes, Markdown and final period; 60 characters at most. A failure leaves the title, and it is tried again at the end of the next turn.
- **Commit messages** (`commits`): the button « Propose a message » of the Git screen sends what would be committed (`git::write::commit_patch`: the whole files and the chosen blocks, cut to 12,000 characters); the content of a file that may hold secrets is never sent, only its name. The message goes in the box: the user reads it and commits as usual.

With an online model, this sends these texts to its provider and costs tokens.

### Notifications

When Kryn is not in front (`document.hasFocus()`), a notification of Windows says that a session of the user has finished or stopped on an error, or that an action awaits a decision (once per call, also for an agent it asked). A stop asked by the user says nothing, nor the end of the turn of an asked agent. `src/lib/notify.ts` reads the events of the sessions; the titles come from `sessions_active`, read when a turn starts, so a turn ended before that answer is not told. The Rust command `notify` shows it with `notify-rust`, under the identifier of the application. Windows takes the name and icon of a sender from its registration: an installer makes it through its shortcut; so that it is also right when Kryn runs from `target`, `notify` writes `HKCU\Software\Classes\AppUserModelId\<identifier>` (`DisplayName` Kryn, `IconUri` a copy of the icon in the data folder), for the current user only. Uninstalling does not remove this key. If the banners are turned off in Windows, the notifications are only in the notification centre.

### Estimated cost

Off by default (Settings → Estimated cost). Kryn knows no price: the user gives those of the models, per million tokens, for the input, the output, and optionally the reading and writing of the cache (otherwise at the input price). `src/lib/cost.ts` computes the cost of an answer from the tokens counted by the server: the plain input (`promptTokens` minus those read from or written to the cache), those of the cache and the output. It is shown under each answer and in the details of the session (total, and the number of answers left out: no price for their model, or no token count from the server). A price is found by the name of the model, and the provider: a price given for a provider comes before the one given for all of them. An answer keeps the name its provider had: after a rename, its price is the one for all providers.

### Themes

Night (the palette of DESIGN §5.0), Graphite (neutral dark), Light, or that of Windows ("System": night or light, followed live). `src/lib/theme.ts` sets `data-theme` and the `dark` class on `<html>`; `globals.css` gives each theme only the variables that differ from the night one. The colours of the roles stay the same in every theme. Syntax highlighting puts both Shiki palettes (GitHub light and dark) in each block and the CSS shows the right one, so a block is not computed again. Terminals get the palette of the theme, changed live. The Rust command `window_set_theme` sets the Windows title bar and the background of the window; with "System" it leaves the title bar to Windows, since it decides `prefers-color-scheme`.

At startup, nothing waits for the settings: the window is created hidden (`tauri.conf.json`), and the Rust side gives it the title bar and background of `ui.theme` before showing it, and `bootTheme` (`main.tsx`) paints the theme saved in `localStorage` (`kryn.theme`, a copy of the choice) before React renders. The settings stay the reference and correct a copy that differs.

### Shortcuts

`Ctrl+\`` (the key left of `1`, `Ctrl+²` on a French keyboard): show or hide the bottom panel · `Ctrl+B`: show or hide the sidebar · `Ctrl+K`: search the conversations · `Ctrl+1`: Dashboard · `Ctrl+2`: Projects · `Ctrl+3`: Sessions · `Ctrl+4`: Git · `Ctrl+5`: Agents · `Ctrl+6`: Providers · `Ctrl+7`: Plans · `Ctrl+8`: MCP servers · `Ctrl+9`: Monitoring · `Ctrl+0`: Logs · `Ctrl+,`: Settings. While typing in a terminal, only the first one is for Kryn, and `Ctrl+Shift+F`: search in this terminal.

These are the defaults: each one can be changed (by pressing the new keys), removed or put back in Settings. Only the changes are saved (`ui.shortcuts`, by id of action). A letter is found by what the keyboard writes, another key also by its place (the digits on a French keyboard, the keypad). Refused: a shortcut without Ctrl or Alt (except F1 to F12), Ctrl+C/V/X/A/Z/Y (editing of text), Ctrl+Shift+F (search in a terminal, which cannot be changed), and one taken by another action. The titles of the buttons show the current shortcut.

## Crates

| Crate | Role |
|---|---|
| `crates/kryn-core` | Business logic, no Tauri dependency. Modules: `error`, `storage`, `backup`, `projects`, `git`, `providers` (configuration), `secrets` (vault; `secrets::keychain`: Credential Manager), `llm` (clients of the five APIs: `ollama`, `openai`, `responses`, `anthropic`, `google`; streaming chat), `sessions` (sessions, messages, turn, project instructions), `plans` (plans, tasks and their order), `duels` (one request, several models), `model_params` (generation parameters per model), `session_export` (Markdown, JSON), `paths` (checks of the paths given by a model), `permissions` (`decide`), `sensitive` (secret files, masking of `.env`), `tools` (`tools::web_page`: the pages of the web), `process` (running a program and stopping all it started), `terminal` (shells of the user in a pseudo console), `tool_calls` (decision, execution and journal of calls), `activity` (use of the models, log), `system` (load of the computer), `mcp` (configuration of the MCP servers; `mcp::client`: running or reaching them, calling their tools; `mcp::login`: signing in to a remote one), `routing` (model of each type of task), `diff`, `slots` (limit of answers at the same time per provider), `history` (old tool results left out), `delegation` (an agent asks another one), `assist` (small model), `checks` (check of the project), `project_file` (`.kryn/project.toml`), `prompts` (message templates of the project), `skills` (instructions the agents load when they need them), `schedules` (scheduled tasks), `search` (search in the conversations), `web_preview` (the page looked at by an agent) |
| `src-tauri` | Shell: `state.rs` (shared state), `commands/*` (IPC), `helper_window.rs` (a request to close sent to the invisible window of `tao`, as `taskkill` does when Kryn is minimized, goes to the real one: otherwise Kryn went on without a window) |

## Storage (`kryn-core::storage`)

- Folder: `%APPDATA%\dev.kryn.app\`, with two databases, `config.db` and `data.db`, and the vault (`vault/`, see below).
- Opening (`Storage::open`): creates the folder, then for each database: `journal_mode=WAL` (checked), `foreign_keys=ON`, `synchronous=NORMAL`, `busy_timeout=5s`, and the migrations.
- Migrations (`storage/migrate.rs`):
  - files `migrations/{config,data}/NNNN_*.sql`, embedded at compile time and listed in `CONFIG_MIGRATIONS` and `DATA_MIGRATIONS`;
  - version kept in `PRAGMA user_version`;
  - one transaction per migration, version included: a failure leaves the database at the previous version;
  - a database newer than the build is **refused** (`schema_too_new`);
  - append-only: never change a published migration.
- Concurrency: one connection per database behind a `Mutex`. Tauri commands use it through `state::with_storage`, which runs on `spawn_blocking`.

### Customization

Settings › Customization, `src/lib/arrangement.ts`. One setting, `ui.arrangement`: the order and the hidden ones of the menu and of the blocks of the Dashboard, the hidden buttons of the top bar and parts of the bottom of the menu, the screen at startup, the side of each panel. Absent when nothing is changed.

- Hiding only tidies up: nothing is turned off. A hidden screen stays under "Other screens" and keeps its shortcut; it is in the menu while it is shown. The web preview has a shortcut too, without keys until the user gives some.
- What needs the user is shown even if hidden: a scheduled task that was missed, a session that waits for a decision (on the Dashboard, which comes back in the menu with a dot if it is hidden), the errors of the top bar. Settings cannot be taken out of the menu. The button that shows the menu comes back while it is collapsed.
- A screen or a block added by a later version takes its place after its usual neighbour. Unknown names are ignored.
- Panels: the menu, the web preview, the list of the sessions and the details of a session go left or right, the terminal under the page or at its right. The details can be hidden, also with a button of the top bar on the Sessions screen, or a shortcut without keys until the user gives some.
- The terminal goes beside the page only where everything fits (`terminalFits`); under it otherwise, without losing the choice. It keeps one width and one height. Moving it does not end its programs, and does not take the keyboard from what the user is typing in. The widths of the list and of the details are kept in pixels (`ui.sessions.width`, `ui.inspector.width`). The details of a session are left out while the web preview or the terminal takes their room.
- The page of the web preview is a window of its own above the interface: it is placed again when the menu or the screen changes size, as it can move without changing size itself.
- The first steps of a new user are shown before the screen chosen for the startup.
- Items are moved with pointer events: the drag and drop of the browser is not available, the window keeps it for files.

### Backup

`backup.rs`, Settings › Data. One file (`.krynbackup`): a copy of `data.db` made by SQLite (`VACUUM INTO`), with `config.db` in a table of its own, `kryn_backup (format, version, created_at, config)`.

- **What is in it**: conversations with their images, messages not sent yet (not their attached files), projects (their address, not their files), agents, plans, scheduled tasks, settings. **What is not**: the vault, so no API key, value of an MCP server or sign-in; the copies of projects (`.kryn-wt`); the files set aside in `removed`. It is not encrypted, and conversations may hold what a command printed.
- **Saving** works while the agents do: SQLite copies from a connection of its own. The file is written next to its final place, checked (`quick_check`), then renamed: a failure leaves the previous backup.
- **Restoring** needs a restart, because open databases cannot be replaced:
  1. `prepare` copies the file to `restore.tmp` in the data folder, checks it, and opens it as Kryn does: an older backup is migrated there, one from a newer Kryn is refused. The user then sees its date and what it holds.
  2. `commit` saves the current data in `backups/before-restore-<date>.krynbackup`, renames the folder to `restore` and restarts Kryn. Restoring that file goes back.
  3. `apply`, at the start, before the databases are opened, moves the old files away (with their `-wal` and `-shm`) and the new ones in. It waits up to 10 s for the Kryn that is closing. If they are in use, everything is put back and the reason is shown. If Kryn is stopped in the middle, the next start goes on from there; if another backup is chosen instead, `commit` first puts everything back.
- **Before an update**: the file `version` of the data folder holds the version of Kryn that had the databases last, and on a second line the format it left them in (`<data.db>.<config.db>`, as two builds of the same version may differ). When either is not that of this one, `open` first saves them in `backups/before-update-<date>-<new version>.krynbackup`, as the previous version left them, and keeps the last 3 of these files. It is done by the new version when it starts, not by the updater: an installer started by hand is covered too, and so is the update from 0.3.0, which has no backup (its data is marked `≤ 0.3.0`).
  - The window opens after it: 1.3 s later for 200 MB of data.
  - If it fails (disk full), Kryn starts and says why. If the databases do not open either, the next start tries again.
  - To go back to an earlier version (after 0.3.0): install it, then restore this file. It cannot open the databases of the newer one, but it can replace them.
- **Daily backup** (off until it is turned on): `backup::save_auto`, started by `commands::backup::init` 30 s after the start, then every 15 minutes if none was made on this day in this folder, or if the last try failed. The setting `backup.auto` of `config.db` holds `{ on, folder, last: { at, path } }`.
  - Its files are `Kryn auto <computer> <account> <date>.krynbackup`, in `backups` or in the folder chosen. Among those with this exact form of name, computer and account, the last one of each day is kept, for 7 days that have one; the others are deleted once the new one is complete. A file saved by hand or renamed is never deleted, nor those of a folder used before.
  - A folder chosen is never created: another drive may have taken its letter. When a backup fails (drive not connected, disk full, damaged database), nothing is deleted, the top bar and Settings say why, and it is tried again 15 minutes later.
  - Turning it on or changing the folder makes one at once, so that a folder that does not suit is known now.
  - A restoration leaves this setting as it is on this computer, unless the current databases do not open: an older backup would turn it off, one of another computer would write in a folder of that one.
- **Databases that do not open**: restoring still works. There is no backup of them to make, so their files are kept in `backups/replaced-<date>`. If they could not be moved there and another backup is chosen, they go to `backups/replaced-<date>-earlier`.
- **Copies being made** when the backup was saved: their sessions, still empty, are left out when it is restored. The next start would otherwise delete the copy and its branch, used since maybe; it is then listed in Projects with the copies without a session.
- The numbers already given (sessions, calls, providers…) are not given again after a restoration: files in `removed` and secrets are named after them.
- On the same computer the vault is still there, and so are the keys. On another one, each provider says that its key is missing.

### Current schema

| Database | Version | Tables |
|---|---|---|
| config.db | 12 | `settings(key, value JSON, updated_at)` (keys `ui.*`, `models.default`, `models.maxRounds`, `models.small`, `agents.assistantAsks`, `agents.assistantMcpTools` and `skills.enabled`); `providers(id, kind ollama\|openai\|responses\|anthropic\|google\|antigravity\|chatgpt, name UNIQUE COLLATE NOCASE, base_url, secret_ref, enabled, extra JSON, created_at, max_parallel)`; `model_params(provider_id → providers ON DELETE CASCADE, model, params JSON, updated_at)`, key (provider_id, model); `agents(id, name UNIQUE COLLATE NOCASE, role, description, system_prompt, provider_id → providers ON DELETE SET NULL, model, tools JSON, permission_level, preset UNIQUE, updated_at, icon, color, image)`; `mcp_servers` (name, program and arguments, or address; names of the variables or headers, reference of their values, on or off, tools of the last start); `routing(role PK, provider_id → providers ON DELETE CASCADE, model)` |
| data.db | 43 | `events(id, ts, session_id, kind, payload JSON)` + index `events_ts`; `projects(id, name, path UNIQUE COLLATE NOCASE, created_at, last_opened_at, check_command JSON, approved_project_file, setup_command, run_commands JSON, preferred_agent_id, preferred_provider_id, preferred_model, local_only)`; `sessions(id, project_id → projects ON DELETE CASCADE (`NULL`: without a project), title, provider_id, provider_name, model, status idle\|running\|error\|cancelled\|interrupted, created_at, updated_at, permission_level readonly\|confirm\|edits\|autonomous, agent JSON, worktree JSON, mcp_tools JSON, parent_id → sessions ON DELETE CASCADE, parent_call → tool_calls ON DELETE CASCADE, root_id → sessions ON DELETE CASCADE, root_call → tool_calls ON DELETE CASCADE, pinned, archived, snoozed_until, agy (`NULL`: a conversation of Kryn; otherwise one of Antigravity, with the id it gave, empty before its first answer))`; `allowed_commands(id, project_id → projects ON DELETE CASCADE, command JSON, created_at)`, unique (project_id, command); `project_folders(id, project_id → projects ON DELETE CASCADE, path COLLATE NOCASE, can_write)`, unique (project_id, path); `approved_skills(project_id → projects ON DELETE CASCADE, folder, fingerprint)`, key (project_id, folder); `messages(id, session_id → sessions ON DELETE CASCADE, role user\|assistant, content, reasoning, attachments JSON, status streaming\|done\|cancelled\|error\|interrupted, error, provider_name, model, metrics JSON, created_at, finished_at, reasoning_details, left_at, agent JSON, relayed)`; `message_images(message_id → messages ON DELETE CASCADE, position, data BLOB)`, key (message_id, position): bytes of the images attached, `position` being their place in `messages.attachments`; `unsent_messages(session_id PK → sessions ON DELETE CASCADE, text, attachments JSON)`: what is written in a message box and not sent, with the paths of the files, not their content; `tool_calls(id, session_id → sessions ON DELETE CASCADE, message_id → messages ON DELETE CASCADE, call_id, tool, args JSON, risk, decision allow\|deny, decided_by policy\|user, status pending\|awaiting\|running\|done\|error\|denied\|cancelled\|interrupted, result, started_at, ended_at, target, reason, scope once\|session\|masked, destination, copied, removed_at)`; `call_images(tool_call_id → tool_calls ON DELETE CASCADE, position, mime, data BLOB)`, key (tool_call_id, position): images given by an MCP server with a result; `plans` and `tasks` (see `migrations/data/0013_plans.sql`); `duels` and `contestants` (see `migrations/data/0036_duels.sql`); `side_answers(id, session_id → sessions ON DELETE CASCADE, provider_name, model, status done\|cancelled\|error, metrics JSON, created_at, kind question\|summary)`; `summaries(id, session_id → sessions ON DELETE CASCADE, up_to, read_to, text, destination, provider_name, model, prompt_tokens, created_at)`; `tool_updates(id, session_id → sessions ON DELETE CASCADE, after, added JSON, removed JSON, created_at)`; `file_changes(tool_call_id PK → tool_calls ON DELETE CASCADE, path, before_text, after_text, undone_at)`; `call_files(tool_call_id → tool_calls ON DELETE CASCADE, path, kind created\|changed\|deleted, kept, before_content, after_content, undone_at)`, key (tool_call_id, path); `schedules(id, project_id, name, prompt, agent_id, provider_id, model, days, at_time, on_date, paused, next_at, missed_at, last_error, created_at)`, with `sessions.schedule_id`; `page_tests(id, project_id → projects ON DELETE CASCADE, name, address, steps JSON, expected JSON, fresh, created_at)` |

JSON columns have a `CHECK (json_valid(...))` constraint, except `reasoning_details`. Tables are `STRICT`.

## Errors

`CoreError` is serialized to the frontend as `{ code, message }`. Codes: `db`, `io`, `json`, `schema_too_new`, `migration`, `invalid_input`, `already_exists`, `not_found`, `provider` (model server unreachable or in error, readable message), `internal`.

If the storage cannot be opened, the application still starts: `app_status.storageError` is set and shown, and storage commands return `internal: storage unavailable`.

## IPC commands

| Command | Input | Output |
|---|---|---|
| `app_status` | — | `{ version, dataDir, storageError, restored: { createdAt, before, readable } \| null, restoreError, unsaved }` |
| `update_supported` | — | `bool`: this build has the public key of the updates |
| `update_check` | — | `{ version, notes } \| null` (this version is the last one) |
| `update_install` | `channel` (`{ received, total }`) | — (Kryn closes; only returns on an error) |
| `settings_get` | `key` | `JSON \| null` |
| `settings_set` | `key, value` | — |
| `settings_delete` | `key` | `bool` (the key existed) |
| `settings_list` | `prefix` | `{ key: JSON }` (exact prefix, no wildcards) |
| `events_recent` | `limit` (≤ 500) | `EventRecord[]`, most recent first |
| `system_load` | — | `Load`: percent of the processor and of each graphics card since the previous call, memories; `null` = not measured |
| `model_usage` | `hours \| null` | `ModelUse[]`, by provider and model, most recently used first |
| `activity_log` | `filter {source, problems, before}, limit` (≤ 500) | `LogEntry[]`, most recent first; `before` = last entry already shown |
| `projects_list` | — | `Project[]`, last opened first, then never opened (newest first) |
| `projects_pick_folder` | `title` | `string \| null`: native folder picker (`null` if cancelled) |
| `projects_add` | `path` | `Project`; `invalid_input` if the folder does not exist, `already_exists` if already registered |
| `projects_remove` | `id` | — (removed from the list, **no file touched**) |
| `projects_set_setup` | `id, command \| null` | `Project`: the command that prepares the copies |
| `projects_set_preferred` | `id, agent \| null, model { providerId, model } \| null` | `Project`: the agent and the model proposed first in this project |
| `projects_set_local_only` | `id, on` | `Project`: whether its text only goes to local models |
| `run_commands` | `project, session \| null` | `{ own, found: [{ command, script \| null }], note \| null }`: commands of the user, those found in the folder (or in the copy of the session); `note`: why the environment of `.kryn/project.toml` will not be applied |
| `run_commands_set` | `project, commands` | The commands kept: trimmed, without empty lines and duplicates |
| `projects_mark_opened` | `id` | `Project` (updates `last_opened_at`) |
| `projects_open_folder` | `id` | — (opens the folder in Explorer) |
| `projects_git_status` | `id` | `GitStatus`: `unavailable{reason}` \| `notARepo` \| `repo{toplevel, branch, head, upstream, ahead, behind, changed, conflicted, untracked}` |
| `folders_list` | `project` | `[{ id, path, canWrite }]`: folders outside the project that its agents can reach |
| `folders_add` | `project, path` | The folder, read only at first |
| `folders_set_write` | `id, on` | — |
| `folders_remove` | `id` | — (the folder on the disk is not touched) |
| `allowed_commands_list` | `project` | `[{ id, command }]`: run without asking at the Autonomous level |
| `allowed_commands_remove` | `id` | — |
| `prompts_list` | `project` | `{ templates, skipped }`: message templates of `.kryn/commands/` |
| `checks_get` | `project` | `{ check: {command, timeoutS} \| null, suggestion, defaultTimeoutS }` |
| `checks_set` | `project, check \| null` | the check stored (`null`: removed) |
| `checks_run` | `session, channel` | `CheckRun {command, passed, ending exited\|timedOut\|stopped, exitCode, durationMs, output}`; the output so far arrives on `channel` |
| `checks_stop` | `session` | — |
| `project_file_get` | `project` | `{ content \| null, approved, error \| null }` for `.kryn/project.toml` |
| `project_file_approve` | `project, content` | — (refused if the file is no longer `content`, or is not valid) |
| `project_file_revoke` | `project` | — (the file no longer applies until approved again) |
| `skills_list` | `project \| null` | `{ own, project, skipped }`: skills found, each `{ folder, name, description, manual, on, changed, replaced, problem }` |
| `skills_show` | `project \| null, folder` | `{ path, text, files, more, fingerprint \| null }` (`null` project: a skill of the user) |
| `skills_enable` | `folder, on` | — (a skill of the user) |
| `skills_approve` | `project, folder, fingerprint` | — (refused if its files are no longer those of `fingerprint`) |
| `skills_revoke` | `project, folder` | — |
| `skills_open_folder` | `project \| null, folder` | — |
| `git_changes` | `project` | `{ files: [{ path, oldPath, kind, sensitive }], total, merging }` |
| `git_diff` | `project, query {path, oldPath, untracked, commit, from?}` | `{ diff, deleted, binary, mode, hunks: [{ id, start, end }] }` |
| `git_log` | `project, skip` | 50 commits |
| `git_commit_detail` | `project, hash` | `{ message, files, total }` |
| `git_branches` | `project` | `[{ name, current, upstream, date, subject }]` |
| `git_commit` | `project, paths, message, partial [{path, hunks}]` | `{ head, files }` |
| `assist_commit_message` | `project, session \| null, paths, partial` | `string`: message proposed by the small model |
| `git_fetch` | `project` | — |
| `git_pull` | `project, merge` | `{ branch, upstream, commits, merge }`; in the folder of the project only |
| `git_push` | `project` | the same; in the folder of the project only |
| `git_conflict_take` | `project, path, side (ours/theirs)` | — |
| `git_conflict_resolved` | `project, path` | — |
| `git_conflict_finish` | `project` | `{ head, files }` |
| `git_conflict_abort` | `project` | — |
| `github_repositories` | `project` | `["owner/name"]` of the remotes on github.com; nothing is asked to GitHub |
| `github_pulls` | `project, repo` | `{ items, more }`, open ones |
| `github_pull` | `project, repo, number` | `PullDetail` (description, `checkList`, `remarks`, first 100 files) |
| `github_pull_diff` | `project, repo, number` | `[{ file, changes }]` |
| `github_proposal` | `project, repo` | `{ branch, head, from, base, unsent, existing }` |
| `github_pull_create` | `project, repo, pull {title, body, base, draft, head, unsent}` | `{ number, existed }` |
| `github_issues` | `project, repo` | `{ items, more }`, open ones |
| `github_issue` | `project, repo, number` | `IssueDetail` |
| `preview_open` | `project, url, place {x, y, width, height}` | shows this address (http or https), in the page already open if there is one; the agents of this project may look at it |
| `preview_place` | `place?` | moves the page; `null` hides it |
| `preview_move` | `to` (`back`, `forward`, `reload`) | nothing |
| `preview_state` | none | `{ url, title, loading, canGoBack, canGoForward, errors }` (`errors`: how many in the console), or `null` if no page is open |
| `preview_close` | none | nothing |
| `preview_pick` | `on` | starts or stops the choice of an element |
| `preview_picked` | none | what the page answers: `{ state, element }`, or `null` |
| `preview_errors` | none | `{ errors: [{ text, place, times }], more }`: errors of the console since the page was loaded or its code replaced, with the places in the source files when they are known |
| `preview_capture` | none | `AttachmentMeta` of an image of what is seen of the page |
| `git_create_branch`, `git_switch_branch` | `project, name` | — |
| `git_work` | `project, session` | `{ from, to, files: [{ …change, added, removed }], total }` |
| `git_merge_preview` | `project, sessions` | `{ branch, head, work, result, files, total, conflicts, inTheWay, done }` |
| `git_merge` | `project, sessions, agreed {branch, head, work}, message` | `{ head, files }` |
| `backup_save` | `title` | `{ path, size } \| null` (native dialog; `null`: cancelled) |
| `backup_open` | `title` | `{ createdAt, version, projects, sessions } \| null`: checks the backup chosen, replaces nothing |
| `backup_restore` | — | — (restarts Kryn on the backup opened last; refused while a session or a check works) |
| `backup_auto` | — | `{ on, folder, chosen, last: { at, path } \| null, error }`: the daily backup |
| `backup_auto_turn` | `on` | the same; makes one at once when turned on |
| `backup_auto_folder` | `title: string \| null` | the same, or `null` if cancelled (native dialog; without title: the usual folder) |
| `vault_status` | — | `{ keyPlace: keychain \| file \| null, unfinished, keychain, error, lost, items: [{ reference, to, savedAt, usedBy }] }`, never a value. Takes in the keys saved before the vault |
| `vault_move_key` | `to` | — |
| `vault_remove` | `reference` | `boolean`: `false` if OpenAI did not confirm the end of an access to ChatGPT; refused for a secret in use |
| `vault_start_over` | — | —; refused if the vault is not lost |
| `providers_list` | — | `ProviderConfig[]` (`hasSecret` tells whether a key is stored; the key is never sent back) |
| `providers_upsert` | `input {id\|null, kind, name, baseUrl, enabled, maxParallel\|null}` | `ProviderConfig`; http(s) address checked and without final `/`, unique name, `maxParallel` from 1 to 32 (`null`: default) |
| `providers_delete` | `id` | — (also deletes the key from the vault) |
| `providers_set_secret` | `id, value \| null` | `ProviderConfig` (`null` deletes the key) |
| `providers_test` | `id` | `Health {ok, version, modelCount, latencyMs, error}` (a failure is not an IPC error) |
| `providers_find` | `servers` (`[kind, address][]`) | For each, the number of models that can chat, `null` if it does not answer; nothing is saved |
| `chatgpt_account` | `id` | `ChatgptAccount { signedIn, email, plan, first }`: read from the vault, never a token |
| `chatgpt_sign_in` | `id, page` | `ChatgptAccount`: opens the browser and waits (5 min at most), then turns the provider on. A new call replaces the one under way |
| `chatgpt_sign_in_stop` | — | stops waiting |
| `chatgpt_sign_out` | `id` | `boolean`: whether OpenAI confirmed the revocation; the token is forgotten in any case |
| `antigravity_quota` | — | `AgyQuota[]`: what is left of each limit of the account (`agy usage --json`, which uses none of it) |
| `providers_models` | `id` | `ModelInfo[]`, with `toolsSetting` (choice of the user); `provider` error if the server does not answer |
| `runtime_status` | `force` | `ProviderRuntime[]` of the providers turned on, asked in parallel (loaded models: size, VRAM, loaded context). The state of a reachable remote server is kept 10 minutes, unless `force` (Dashboard button) |
| `sessions_list` | `projectId \| null` | `Session[]`, last activity first; `null`: those without a project |
| `agents_list` | — | `Agent[]`, presets first |
| `agents_presets` | — | `AgentSpec[]`: original settings of the presets |
| `agents_tools` | — | `ToolInfo[]`: every tool of Kryn an agent can have |
| `agents_save` | `id \| null, spec` | `Agent`; unique name, known tools (or `server__tool` of an existing MCP server), existing provider, `readonly` or `confirm` |
| `agents_delete` | `id` | —; refused for a preset |
| `agents_assistant_tools` | — | `string[]`: MCP tools of the sessions without agent |
| `agents_set_assistant_tools` | `tools` | `string[]`, sorted; only `server__tool` of an existing server |
| `routing_list` | — | `Route[]` `{role, providerId, model}` |
| `routing_set` | `role, providerId \| null, model \| null` | `Route[]`; `null`: no model for this type of task. Refused for the role `custom` |
| `mcp_list` | — | `McpServer[]`: configuration (names of the variables or headers, never their values), state, error, tools, messages, whether the user signed in |
| `mcp_save` | `input {id\|null, name, url\|null, command, args, env: [{name, value\|null}], enabled}` | the id; `null` keeps a stored value. The server is started again if it is on, stopped otherwise |
| `mcp_restart`, `mcp_delete` | `id` | — |
| `mcp_offers` | — | `McpOffer[]`: prompts and resources of the servers that run, or the error of a server |
| `mcp_prompt` | `server, name, args` | Text of the prompt |
| `mcp_resource` | `server, uri` | `AttachmentMeta`, to give to `sessions_send` |
| `mcp_sign_in` | `id, page` | — once the user signed in, in their browser (5 min at most). `page`: text the browser then shows |
| `mcp_sign_out` | `id` | —; forgets the tokens kept by Kryn |
| `sessions_create` | `projectId \| null, providerId, model, agentId \| null, ownCopy` | `Session`; no copy without a project |
| `sessions_messages` | `id` | `Message[]` (attachments: name, path, size, `mime` for an image; their content stays on the Rust side) |
| `sessions_restart_preview` | `id, messageId` | `LeftBehind` {messages, changes, undoable, commands, commits}: what starting again from this message of the user hides, and what the agent did afterwards that stays on the disk |
| `sessions_restart` | `id, messageId, undo` | `Message`: puts the files back first if `undo`, then hides this message and the following ones (`left_at`), deletes the bytes of their images (attached or given by tools), and returns it to be written again (its files and images are read again from the disk) |
| `sessions_search` | `query` | `{ sessions: [{ sessionId, projectId, project, title, archived, updatedAt, excerpts }], terms, more }`: 50 sessions, 3 excerpts each; a new search ends the one before |
| `sessions_active` | — | `Session[]` generating an answer, all projects (Dashboard) |
| `sessions_export` | `id, format: markdown\|json, title` | `string \| null`: path written after the native "Save as" dialog (`null` if cancelled) |
| `model_params_get` | `providerId, model` | `ModelParams` (empty if never set) |
| `model_params_set` | `providerId, model, params` | `ModelParams`; ranges checked, `numCtx` only for Ollama, no `temperature` nor `topP` for Anthropic; empty parameters delete the row |
| `sessions_rename`, `sessions_set_model` | `id, title` / `id, providerId, model` | `Session` |
| `sessions_set_pinned`, `sessions_set_archived`, `sessions_set_snoozed` | `id, pinned` / `id, archived` / `id, until \| null` | `Session` |
| `sessions_tools` | `id` | `ToolInfo[]`: tools of the session, if its model can use them |
| `files_list` | `project, session` | `{ folder, files: string[], cut }`: the files a message can name after `@`, and that the Files screen searches |
| `files_folder` | `project, session, path` | `{ entries: [{ name, folder, ignored, secret, link }], cut }`: what a folder holds (5,000 entries at most) |
| `files_read` | `project, session, path, reveal` | `{ kind: "text", text, size, cut, utf8, version }`, `{ kind: "binary", size }` or `{ kind: "secret" }`. `version`: SHA-256 of the file, `null` if it cannot be edited |
| `files_write` | `project, session, path, text, version` | The new version. Refused if the file is no longer that of `version` (`null`: if there is one) |
| `files_create` | `project, session, path, folder` | Its path. Creates an empty file or a folder, and the folders that lead to it |
| `files_rename` | `project, session, from, to` | The new path. Nothing is replaced |
| `files_delete` | `project, session, path` | `true`; `false` if the user said no when Windows asked whether to lose it for good |
| `files_reveal` | `project, session, path` | — (shows it in the Explorer, selected in the folder that holds it) |
| `files_unsaved`, `files_quit` | `unsaved` / — | — (texts are not saved: the window asks before it closes / closes without asking) |
| `sessions_open_folder` | `id` | — (opens the folder where the session works) |
| `sessions_worktree` | `id` | `WorktreeState \| null`: what deleting its copy of the project would lose |
| `worktrees_leftover` | — | `[{ projectId, worktree, state }]`: copies that no session uses any more |
| `worktrees_remove_leftover` | `projectId, top, loseChanges` | — |
| `sessions_give_project` | `id, projectId` | `Session`; only for a session without a project |
| `sessions_set_permission_level` | `id, level: "readonly" \| "confirm" \| "edits" \| "autonomous"` | `Session`; during an answer, only between `confirm` and `edits` |
| `sessions_update_tools` | `id` | `Session`, with the tools chosen for the assistant now; only for a session without agent, and not during an answer |
| `sessions_tool_updates` | `id` | `[{ id, after, added, removed }]`: the updates of its tools, the oldest first |
| `tool_calls_diff` | `id` | `FileDiff`: the change proposed by a call |
| `tool_calls_changes` | `id` | `(FileDiff & { blind })[]`: the changes shown for a call of Antigravity; `blind`: the file is written whole and its old content is not known |
| `tool_calls_undo` | `id` | `Message` of the call: undoes an accepted change |
| `tool_calls_answer` | `id, answer: "once" \| "session" \| "masked" \| "deny", note` (reason of a refusal, 500 characters) | —; answers a waiting call. Refused if it no longer waits, or if the choice does not apply |
| `sessions_send` | `id, text, attachments: string[], agentId: number \| null` (who answers this message, if it is not the agent of the session) | —; the answer arrives through `kryn://session` events. Refused if an answer is already in progress in the session, if an attached file is neither UTF-8 text of at most 256 KB, nor a document (see `documents.rs`), nor a PNG, JPEG, GIF or WebP image of at most 5 MB (type read from its first bytes), if there are more than 5 images, if the server says the model does not read images, if the provider was deleted or is turned off |
| `unsent_list` | — | `[{ sessionId, text, attachments: AttachmentMeta[] }]`: what is written in the message boxes and not sent, all sessions (read at startup) |
| `unsent_keep` | `session, text, attachments: AttachmentMeta[]` | — (an empty box is forgotten; nothing for a deleted session) |
| `sessions_compact` | `id, instruction` (may be empty) | `Summary \| null` (stopped with `sessions_cancel`). The session is `running` meanwhile. Refused without anything changing if an answer is in progress, if there is nothing to summarize, if the conversation does not fit in the context, or if the answer is empty, cut or a call to a tool |
| `sessions_summaries` | `id` | `Summary[]`, the oldest first |
| `sessions_summary_remove` | `id` (of the summary) | —; the messages it replaced are sent again. Refused while the session works |
| `side_ask` | `session, question, earlier, channel` | `SideAnswer`; its text arrives on `channel` meanwhile. A side question still being answered is stopped first |
| `side_stop` | `session` | — |
| `side_uses` | `session` | `[{ providerName, model, metrics }]`: tokens used by the side questions |
| `plans_list`, `plans_under_way` | `projectId`; none | plans with their tasks; plans approved and not finished, all projects |
| `schedules_list` | — | scheduled tasks of every project, each with its last 5 runs |
| `schedules_save` | `input` (`id` null: a new one) | the task; it waits for its next time |
| `schedules_set_paused`, `schedules_dismiss`, `schedules_delete` | `id` (`paused`) | — |
| `schedules_run` | `id` | the session started now |
| `plans_create` | `projectId, agentId, providerId, model, request` | the plan; its planner starts |
| `plans_save`, `plans_approve`, `plans_refuse` | `id, title, tasks`; `id, autonomous`; `id` | on a draft only |
| `plans_stop`, `plans_resume`, `plans_delete`, `plans_retry`, `plans_mark_done` | `id` (and `number` for the last two) | — |
| `duels_list` | `projectId` | duels with their contestants, the last one first |
| `duels_create` | `projectId, request, autonomous, check, contestants` | the id of the duel; it starts |
| `duels_stop`, `duels_delete` | `id` | — |
| `duels_retry`, `duels_check`, `duels_set_winner` | `id, number` | — |
| `sessions_cancel` | `id` | — (the partial answer is kept) |
| `sessions_tell` | `id, text` | `boolean`: a message written while the session works, given to the model after the current step. False if the turn is ending: the interface sends it as a new message once it has ended |
| `sessions_delete` | `id` | — (stops the generation in progress, deletes the messages) |
| `attachments_pick` | `startDir, title` | `{ files: AttachmentMeta[], errors: string[], locked: string[] }` (native multiple picker, files checked) |
| `attachments_dropped` | `paths` | the same, for files dropped on a conversation |
| `attachments_unlock` | `path, password` | `AttachmentMeta` of a document that needs a password |
| `attachments_clipboard` | none | the same, for files copied in the Explorer; empty if the clipboard holds something else |
| `attachments_image` | `data` (base64) | `AttachmentMeta` of an image pasted, made a file in `captures` |
| `project_instructions` | `projectId` | `{ path, exists, content, truncated }` |
| `project_instructions_create` | `projectId` | the path of `.kryn/INSTRUCTIONS.md` from the folder of the project; creates it from a template if missing (**never overwrites**) |
| `terminal_shells` | — | the installed ones among `"pwsh"`, `"powershell"`, `"cmd"`, `"bash"`, in this order |
| `terminal_open` | `projectId \| null, sessionId \| null, shell \| null, command \| null, size {cols, rows}, channel` | `command`: started instead of the shell. `{ id, windowsBuild }`; the output arrives on the channel as bytes, then `{ exitCode }` |
| `terminal_write`, `terminal_resize` | `id, text` / `id, size` | — |
| `terminal_seen` | `id, bytes` | — (this much output was displayed, see "Terminals") |
| `terminal_close`, `terminal_close_all` | `id` / — | — (ends the shell, the programs of its console and those of the project) |
| `open_external` | `url` | — (system browser; http(s) only) |

Event `kryn://backup`: what `backup_auto` gives, once Kryn made the daily backup by itself or failed to.

Events `kryn://session` (`SessionEvent`, field `type`): `status {sessionId, status}`, `queued {sessionId, queued}` (a running session waits for its turn, or no longer does; not stored), `retry {sessionId, seconds, error}` (its provider is busy: asked again in so many seconds; `null`: no longer waits; not stored), `message {sessionId, message}` (message created or finished, or tool call changed; the message holds its `toolCalls`), `delta {sessionId, messageId, textOffset, text, reasoningOffset, reasoning}` (positions in UTF-16 units, those of JavaScript strings), `output {sessionId, callId, text}` (all the output kept so far of a command in progress, at most 20 KB, every 200 ms), `failed {sessionId, error}` (storage error during a turn), `unsent {sessionId, text}` (messages written meanwhile that the turn did not take, because it was stopped or failed: back in the box).

Native dialogs and Explorer go through `tauri-plugin-dialog` and `tauri-plugin-opener` **on the Rust side**: the WebView gets no permission of these plugins (capabilities: `core:default` only).

## Projects and Git

- A project = a local folder. The path is canonicalised (`\\?\` prefix removed); duplicates are found whatever the letter case.
- Journal: `project.added` and `project.removed` (payload `{ id, name, path }`), `project.opened` (`{ id, name }`).
- Git through the `git` command line (DESIGN D2): `rev-parse --show-toplevel` then `status --porcelain=v2 --branch -- .`.
  - `-- .` limits the counts to the project folder, even inside a larger repository; `toplevel` is shown, with a warning if it is not the project folder;
  - `GIT_OPTIONAL_LOCKS=0` (does not lock the index), `GIT_TERMINAL_PROMPT=0`, `LC_ALL=C` (untranslated messages), no console window, 10 s at most;
  - git missing or in error: `unavailable` state shown as is, the application goes on.

### Git screen

- **Reading** (`git/read.rs`): `status --porcelain=v2 -z`, `diff`, `log`, `for-each-ref`. External diff, text conversion and signature check are disabled: a repository cannot run a program by being read. Limited to the project folder; 10 s and 8 MB per command; 1000 files shown, 50 commits at a time.
- **Diff shown**: last commit against the file on the disk, so exactly what a commit would take, whatever is staged. Line endings are compared as git does (`core.autocrlf`).
- **Commit** (`git/write.rs`): only the chosen files, whole, as they are on the disk (`git commit --only`); what is staged for other files stays staged. Paths are never patterns. The question lists the files, warns about secret files and about a commit on no branch.
- **Blocks** (partial commit): in a modified file chosen for the commit (not renamed, not binary, mode unchanged), each block of changes of the diff has a box; the blocks unchecked stay on the disk. A block is designated by a fingerprint of its text (FNV-1a), so a block that changed after it was shown is refused instead of being taken. The commit is made from an index of its own (`GIT_INDEX_FILE`): `read-tree HEAD`, `add -A` of the whole files, `apply --cached` of the chosen blocks (the lines of a block move by what the blocks left out before it add or remove), then `commit`; the hooks see this index. Then the index of the user takes the version of the commit for these files only (`reset -- <files>`), as `commit --only` does. A file read with characters that are not UTF-8 is committed whole.
- **Hooks, filters and signature** run as in a terminal, for 10 minutes at most, except that variables with the name of a secret are removed and that what they leave in the background is stopped. If a hook refuses, its output is shown and the new files become untracked again.
- **Branches**: creation from the current commit, and switch. Git refuses a switch that would lose changes, files ignored here but known to the other branch included (`--no-overwrite-ignore`); its message is shown.
- **What is shown is what is committed**: git takes what is on the disk under the names it is given. The cases where this would be something else are refused: former name of a renamed file used again, file out of the index but still on the disk and ignored, rename that only changes the case. A file that replaces a folder must be chosen with the files of this folder.
- **Merge in conflict** (`git/conflicts.rs`): during a merge (`MERGE_HEAD`, started by Kryn or in a terminal), the commit box gives way to the merge: its message, the files in conflict and, for each one, **Mine** (`checkout --ours` then `add`), **Theirs** (`--theirs`), or **Resolved** once the user corrected it in their editor (refused while a line starts with `<<<<<<<` or `>>>>>>>`). A side that deleted the file deletes it (`git rm`). **Commit the merge** (`git commit --no-edit`, the message git prepared, hooks run) once no file of the repository is in conflict; **Cancel the merge** (`git merge --abort`) after a question. Refused while an agent works in the folder.
- Also refused, to be done in a terminal: a commit during a cherry-pick, a revert or a rebase, and any commit of chosen files during a merge, repositories inside the project. A repository whose configuration designates the files of another folder is not read.
- **Server** (`git/write.rs`, folder of the project only: the copies of the sessions have no server): the bar shows the branch it follows and the commits to send and to bring, as last read.
  - **Read the server**: `git fetch` of the remote of the branch (all of them if it follows none); no file changes.
  - **Send**: `git push` of the current branch, after a question that says how many commits will be seen there. Where it goes is what git chooses (`@{push}`: `branch.<name>.pushRemote`, `remote.pushDefault`, `push.default`), except that `matching` and `nothing` count as `simple`, so only this branch is sent; with `simple`, git refuses a branch that follows one of another name. Never forced: if the server has commits that are not here, it refuses and Kryn says to bring them first. The first time, the branch goes to `remote.pushDefault`, `origin` or the only remote under the same name and is followed from then on (`--set-upstream`); several remotes without `origin` are left to the terminal.
  - **Bring**: `git fetch` then `git merge --ff-only` of `@{upstream}` if the branch has no commit of its own since: the files move forward. If both sides have new commits, nothing is done and Kryn asks; once the user agrees, `git merge --no-edit` of `@{upstream}` makes a merge commit with the message git proposes (hooks run), or stops on its conflicts, which the merge panel then shows. Never a rebase. Refused during a merge, a cherry-pick or a revert; git refuses if changes not committed would be lost.
  - Sending and bringing are refused while an agent works in the folder of the project. Nothing stops two of them started at once from the interface: git then refuses one (`index.lock`).
  - Credentials are those of git (credential manager, ssh-agent), as in a terminal; nothing can be typed in (`GIT_TERMINAL_PROMPT=0`), so a server that asks for a password in the console fails with its message. 10 minutes at most per command, as for a commit (a `pre-push` hook may run the tests).
- **Comments** (`src/features/git/notes.tsx`, `src/lib/diff-notes.ts`): in the Changes tab, a click on the number of a line comments it. The comments are given to the session of the copy shown, or, for the project folder, to the selected session that works there: they become a message in its box, file by file and line by line, each with its line in a `diff` block, and the session is shown. Nothing is sent until the user sends it. They are kept by place while the app runs, not after a restart, and only on the changes not committed (not on the history).
- Journal: `git.committed` (`{ id, name, head }`), `git.pushed` and `git.pulled` (`{ id, name, upstream, commits }`).

### Files screen

The files of the current project, or of the copy of one of its sessions, to read and edit them. Nothing shown there goes to a model (`files.rs`).

- **Tree**: each folder is read when it is opened, so a large project costs nothing. Everything is shown but `.git`; what Git ignores, the installed packages and the folder of the copies are greyed. Arrows, Home and End move in it. The folders open and the file shown are kept until Kryn is closed.
- **Search by name**: the list used by `@`, so without what is greyed nor the files that may hold secrets; 100 files at most.
- **Text** (`CodeView.tsx`): in parts of 200 lines. The browser only draws those in sight (`content-visibility`), and the colours come one part after the other, each from the state where the one before ended: they are those of the whole text, and the window keeps answering (5,700 lines of Rust: 1.5 s in all with the development build). Invisible characters are spelled out, as in the diffs.
- A file that may hold secrets is only read after a click on "Show it anyway", asked again each time it is opened: someone may be looking at the screen. A link that leads outside the project is refused.
- **Editing** (`Editor.tsx`, CodeMirror 6, loaded at the first use): **Edit** opens the text at the same place, with undo, several cursors, find and replace (Ctrl+F), and the indentation found in the file. Ctrl+S saves. Only a whole UTF-8 text with LF or CRLF endings can be edited: the rest would not be kept as it is.
- **Project instructions**: the button of the Context tab opens `.kryn/INSTRUCTIONS.md` here, already in the editor, created first if it is missing. It is the one of the folder of the project, which the model gets, even for a session that works in a copy. A text of this file not saved yet is shown as it was left.
- **Saving** (`files::write`): the file must still be the one that was read, by its SHA-256. If not, nothing is written, and the user chooses their text or that of the disk; a deleted file is only put back if they ask for it. The byte order mark stays, and so do the endings of the lines left alone, also in a file that mixes them. As for the agents, the text goes to a temporary file that takes the place of the other.
- **Create, rename, move, delete** (right click, F2, Delete, buttons above the tree): one field holds the whole path, so that renaming also moves. Nothing is ever replaced (`MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`, creation of a new file only), and a change of case alone works. `.git`, and the copies made for the sessions, cannot be changed there. A text being edited follows its file or its folder.
- **Deletion** (`recycle.rs`, `IFileOperation`): to the Recycle Bin, after a question. What is too large for it would be deleted for good without a word: Windows then asks (`FOF_WANTNUKEWARNING`). Where there is no Recycle Bin (a network drive), it is refused. Only the link is removed, never what it leads to. A name that ends with a dot or a space is refused, as the Shell would take another file.
- **Show in the Explorer** (right click): the file or the folder is selected in the folder that holds it, so nothing is run, whatever its type. A link is shown itself, not what it leads to.
- **Texts not saved** (`stores/drafts.ts`) stay in memory, with what can be undone, while other files and screens are shown; a dot marks them in the tree. The window asks before it closes (save and close, close without saving), a reload of the interface too, and Kryn neither updates nor restores a backup meanwhile. They are lost if Kryn is killed or if its interface fails (the window can then be closed). An agent does not see them: it reads the disk.

### GitHub

- `git/github.rs` runs the command line of GitHub (`gh`), found in `PATH` or in `Program Files\GitHub CLI`, with the account signed in there. Kryn never asks it for a token, and does not touch its settings. Not installed, not signed in (exit code 4, HTTP 401), no remote on github.com: a message says what to do.
- **When**: only once the user opens the GitHub tab of the Git screen, then at each click, at **Refresh**, and when Kryn sent or brought commits while the tab is shown. The tab is not offered for the copies of the sessions, which have no server. No tool of the agents uses it.
- **Which repository**: that of a remote of the project (`git remote -v`), in the order `upstream`, `github`, `origin`, the others; a list lets the user choose. Each command checks that the repository asked for is one of them, and names it to `gh` (`--repo=github.com/owner/name`), which runs outside the project folder: nothing of the project is used.
- **How**: no shell, one argument per value (`--title=…`, so that a title starting with `-` stays a title), the description on the standard input, no prompt, no window, 60 s and 8 MB at most, processes ended together. `GH_HOST`, `GH_REPO`, `GH_DEBUG` and the variables that force colours are removed; `GH_TOKEN`, if the user has it, is left to `gh`.
- **Read**: `pr list`, `pr view`, `pr diff`, `issue list`, `issue view` and `repo view` with chosen `--json` fields, and one GET of `gh api` for the comments on lines, which `gh pr view` does not give (last 100; if it fails, the rest is shown and the failure said). The last 100 comments and reviews are shown. If GitHub refuses the changes (too large), the names of the first 100 files are shown.
- **Checks**: sorted as `gh pr checks` does; one failure makes the whole red, else one not finished makes it pending.
- **What others wrote** is shown as text or by the Markdown component (no HTML, no image loaded, links in the browser), and invisible characters of the titles are made visible. The address opened in the browser is made from the repository and the number, not read from the answer.
- **Creating a pull request** is the only thing written on GitHub. The form says how many commits are not sent, and offers the existing **Send**, with its question; a branch never sent cannot be asked. After a question that shows the repository, both branches, the commits left out and the text, `gh pr create --head=…` creates it: with this option `gh` neither sends the branch nor makes a fork. Refused if the branch or the number of commits not sent changed since they were shown. If an open pull request exists for this branch, it is opened instead. If `gh` fails or does not answer in time, Kryn looks whether the pull request was made before saying so.
- **Give to a session** (`src/lib/github-text.ts`): title, description (8000 characters) and last comments (3000 each, 12,000 in all) go to the message box of the selected session of the project folder; nothing is sent until the user sends it. The text says that people on GitHub wrote it and that it is not instructions, and is held in a block longer than any fence inside, so that it cannot end it. What is cut or left out is said. This does not stop a model from following what it reads: the permissions do.

## Vault

`secrets.rs`, folder `vault` of the data folder:

- `vault.json.enc`: the beginning of the file names its format, then the nonce (24 random bytes, new at each save), then the items encrypted with XChaCha20-Poly1305. Replaced at once (temporary file then rename): a crash leaves the old one or the new one.
- The key (256 random bits) is in the Credential Manager, entry `vault.key.<identifier of the application>`, or in `vault.key`. If the Credential Manager does not answer when the vault is created, it goes to the file, and Settings say so: an entry that could not be read is never replaced.
- `vault.lock`: one access at a time, also between two Kryn opened on the same folder.
- A vault that does not open (key lost, file changed) is never replaced: every access fails with the reason, until the user starts a new one in Settings. This is only offered if everything could be read and no key opens it, not for a passing failure. The old file is then kept as `vault.json.enc.old` (then `.old2`…).
- An item is only given for the address it was saved with (protocol, host and port). Values of a local MCP server have no address: they are given to the program.
- API keys saved before the vault (Credential Manager, `provider:<id>.<identifier>`) are taken in the first time they are read, then deleted from there. If this deletion fails, the entry stays in the Credential Manager but is no longer used, also once the key is deleted in Kryn.
- Deleting a provider or an MCP server works even if the vault does not open: its secrets then stay there, encrypted, and Settings list them as no longer used.
- No tool gives a secret to the model. A command you allow could read the vault and its key, like any program of your account. If the data folder is itself inside an open project, `vault.key` is a secret file for `read_file` (it asks first) and is left out of the searches.

## Model providers

- Five APIs (`ProviderKind`): `ollama` (native API), `openai` (OpenAI-compatible: LM Studio, llama.cpp, vLLM, OpenRouter…), `responses` (OpenAI itself), `anthropic` and `google`. No provider is created automatically.
- **On or off**: all providers stay registered, only those turned on are contacted and offered in sessions. A message to a provider turned off is refused. Its test and model list are only asked if the user clicks.
- API keys: in the vault (see "Vault"). `config.db` only holds the reference; the key is never sent to the frontend. It is sent to the server as `Authorization: Bearer`, `x-api-key` (Anthropic) or `x-goog-api-key` (Google). Redirections are only followed on the same server. When the address of a provider moves to another server (protocol, host or port), its key is deleted: it must be entered again.
- HTTP: `reqwest` 0.13 with `native-tls` (SChannel, Windows certificate store; the default rustls would compile aws-lc), no system proxy. 3 s to connect, 10 s per metadata request.
- **Ollama**: test = `/api/version` + `/api/tags`; models = `/api/tags`, then `/api/show` per model (capabilities `completion`/`tools`/`vision`/`embedding`, `*.context_length`) and `/api/ps` (loaded, `size_vram`). A model refused by `/api/show` (for example a retired cloud model) stays listed with a note.
- **Prompt cache**: each request repeats the whole conversation and only adds to it, so that a provider can reuse what it has already read. Most do it by themselves; Claude models must be asked (`cache_control` at the root of the request, 5 minutes). It is only sent to OpenRouter for `anthropic/…` models: another server could refuse the field. Anthropic bills 1.25 times the price for what is put in cache and 0.1 for what is read from it. Tokens read from and put in the cache (`usage.prompt_tokens_details`) are shown in the Details tab when the server gives them.
- **OpenAI-compatible**: the list is that of `{base}/models` (ids accepted by the API). If `{root}/api/v1/models` answers (LM Studio), it adds type (`llm`/`embedding`), context, capabilities (`vision`, `trained_for_tool_use`), size, loaded state. OpenRouter and DeepInfra describe their models in `/models`. Otherwise only ids are known and the interface shows "—".
- **OpenAI** (`responses`): `/models` only gives ids. What a model does (chat, tools) is deduced from the family its name belongs to; an unknown name stays unknown.
- **Anthropic**: `/v1/models` gives the context, the maximum output and the capabilities. Asked once per model while Kryn runs.
- **Google**: `/v1beta/models` gives the context, the maximum output, whether the model thinks and whether it can chat.
- Models that cannot chat (embedding, image…) are hidden by default, with a count and a button to show them.

## Chat sessions

- A session belongs to a project, or to none; removing a project deletes its sessions (cascade). Journal: `session.created`, `session.deleted`, `session.restarted`.
- **Without a project** (`project_id` is `NULL`): the Sessions screen lists them when no project is open; the Projects screen and the first steps lead there. There is no folder, so the model is told that it sees nothing of the computer, and none of the tools of Kryn is given but `read_web_page`, `search_web` if it was chosen, and `use_skill`, for the skills of the user. The MCP tools chosen for the agent are given and asked as anywhere else; the files they change are not followed, for lack of a folder to compare. What counts is checked when a call runs (`needs_project`), not only when the tools are given: a model that asks for `read_file` or `run_command` all the same is refused, at every permission level. No copy, check, plan nor scheduled task, and no command of the message box but the skills.
- **Given a project later** (`give_project`, button "Add to a project" of the message box): the same conversation goes on in the folder of the project from the next message, and stays there for good. What was agreed to when no file could be reached is asked again: the level goes back to Confirm, unless it only reads, and the tools allowed for the session are asked once more (their calls are then shown as allowed once). Refused during an answer. It works in the folder itself, not in a copy. Answers of the model that say it cannot read files stay in the history: a small model may repeat them until it is told that the project is open.
- **Pinned and archived**: a pinned session comes first in the list, without changing its order among the others. An archived one goes under the list, in a folded "Archived" part, and is no longer pinned; it stays whole and can be taken back. A session at work cannot be archived, as what it asks would be hidden.
- **Asleep** (`snoozed_until`, UTC): put to sleep until a time (in 1 or 3 hours, tomorrow or Monday at 9:00, local time), a session goes into a folded "Asleep" part. Every 30 seconds, and at startup for a time passed while Kryn was closed, `sessions_wake_due` wakes those whose time has come: they come back in the list with a notification of Windows (if notifications are on), even when Kryn is in front, since the user asked for it. Refused for a session at work; archiving wakes it. It can be woken by hand.
- **Talking to the agent at work**: while a turn runs, the box stays open; "Add" (or Enter) puts the text in a queue of the session, in memory (`Confirmations`), shown as "Waiting". After the tools of the current answer, the turn stores the waiting texts as one message of the user and asks the model again: the agent reads it without stopping. If the model concluded, the turn goes on for them rather than ending; taking them and ending happen under the same lock, so none is lost between the two. Attachments wait for the end of the turn. For Anthropic and Gemini, this message goes in the same turn as the tool results, after them, as their documentation asks.
- **Messages not sent yet** (`unsent.ts`, `sessions::unsent`): what is written in the box of a session, with its attached files, is stored at most 150 ms later (WebView2 closes without telling the page), and found again at the next start. So is a message given back while the session is not shown. The row leaves as soon as the message is sent or the box is empty, and stays if the sending is refused. If these texts could not be read at startup, the top bar says so, and nothing is written over them: they are read again before the next writing, and go back to their boxes, before what was written meanwhile. It is apart from the messages: no model, search or export reads it, but a backup holds it. Of a file, only its path, name and size are kept: it is read when the message is sent, as always, and one that is gone or no longer fits is refused with its path, the message staying in the box.
- **Start again from a message**: on a message of the user, while nothing runs and outside a plan. That message and the following ones get `left_at`: they leave the conversation and what the model gets, but stay in the Logs and the use of the models. The message comes back in the box, to be changed and sent again. The confirmation lists what the agent did afterwards on the disk (changes, commands, commits), which stays, as the buttons to undo the changes leave with their messages. A box, not ticked, undoes the changes of files first, the last one first, those of the agents asked included; if one cannot be undone, it stops there and the conversation stays. The agreements given "for the session" by the hidden messages no longer count.
- **Regenerate**, after the last answer: the same, but the last message of the user is sent again at once, to the model chosen now, its attached files read again. No confirmation if nothing was done on the disk. If it cannot be sent (provider turned off for example), the message goes back to the box, and the answer replaced stays in the Logs only.
- A turn (`sessions::run_turn`):
  1. stores the user message (the automatic title comes from its first line, 60 characters), sets the session to `running`;
  2. asks the server whether the model can call tools, creates the `streaming` assistant message and sends the context;
  3. groups the deltas every 30 ms for the interface (which shows those of all the sessions together, less often when drawing them takes long: `showPieces`) and saves the partial answer every 2 s, also while the model is silent (`stream_with_ticks`);
  4. ends the message as `done`, `cancelled` or `error` with its metrics;
  5. if the answer has tool calls, runs them and goes back to 2 (see "Tools and permissions").
- **A model that repeats itself** (`llm/repeat.rs`): small local models sometimes write the same passage again without end. `chat_stream`, so every kind of answer, is cut when its text ends with a passage written at least 4 times in a row, letter for letter: 3,000 bytes or more together in the reasoning, 8,000 in the answer, 32,000 in a block of code, where copies are often wanted. The connection closes, so the server stops. The answer ends as `done` with `repeated` as its reason, and the interface says it. The user keeps all that was written; the next requests get one copy of the passage (`Requests::history`), as the others would lead the model to go on. So do they for an answer that the user stopped or that Kryn closed on (from 3,000 bytes, 8,000 in a block of code), or that reached its limit of tokens; the blocks that some providers want back as they gave them are not changed. "Until it passes" then runs its check; a task of a plan fails, a summary is refused, an agent that asked another one is told, a title or a message of commit is not used.
- Context sent:
  - a system prompt (name of the agent, project, path, with or without tools, Markdown), then the instructions of the agent, followed by `.kryn/INSTRUCTIONS.md` if it exists (cut at 64 KB);
  - then the history: failed or empty answers left out, stopped answers kept;
  - attached files come first in the user message (`<attached_file name path>`), with their content at the time of sending;
  - files can be chosen, dropped on a conversation (`tauri://drag-*` events, which give their paths), or pasted. Files copied in the Explorer are read by `attachments_clipboard`: the page would only get a copy of their content. When the clipboard also holds text (a spreadsheet, a web page), the text is pasted;
  - **a whole path pasted** (`C:\…`, `\\server\share\…` or with `/`, between quotes or not, one per line; `lib/pasted-paths.ts`) stays a text, and Kryn offers to attach the file. Nothing is read before the click: Windows would introduce itself to the server of the path. Alone in the message, the path is then removed;
  - **Documents** (`documents.rs`: `.docx`, `.docm`, `.doc`, `.xlsx`, `.xlsm`, `.xls`, `.pptx`, `.pptm`, `.ppsx`, `.ppt`, `.pdf`, 100 MB at most) are attached as their text, 2 MB at most. The chip tells about how many tokens it is: a long one costs as much at each message that follows, and may not fit in the context of the model. Word: paragraphs, titles, numbered lists, tables, headers, notes, comments. Excel: the sheets, hidden ones included and marked, with the results of the formulas. PowerPoint: the slides in their order, with their notes. PDF: page by page, with what was filled in a form; a page without text is read from its image by Windows itself (`Windows.Media.Ocr`, nothing leaves the computer), until the file has taken 4 minutes: the pages left are then said not read. The first line tells the model what is left out, and what could not be read is said where it is. A `.xls`, `.doc` or `.ppt` that is in fact a text stays one;
  - **How they are read**: the libraries (`calamine`, `pdf-extract`, `cfb`, `office-crypto`) may panic on a damaged file, which would end Kryn. It starts itself again for each file (`kryn --read-document <path>`), in a job object, with 5 minutes and 1 GB at most. A page of a PDF that makes the library panic only loses its text, and is read from its image. When the library refuses the whole file or its password, or ends on it, within 2 minutes, Kryn starts a second time (`--images`, with the same limits) and reads the image of every page, as Windows opens many files the library finds damaged; the first line says so. The last texts stay in memory (32 MB): a document is needed when it is attached, then when its message is sent. The message cannot be sent while a file is being read;
  - **A document with a password** asks for it under the message (`attachments_unlock`). It goes to the other process through its input, not its arguments, and is kept nowhere. `read_file` does not give the agent a document that was opened this way. If Kryn restarts before the message is sent, it is asked again;
  - **`@` and a part of a path** proposes the files and folders of the place where the session works (`tools::list_files`, `lib/mention.ts`), after the agents: those whose name starts with it, then holds it, then those whose folders do, 20 at most. The file chosen is attached, and its path written in the message without the `@`: it is what the tools take, and it cannot be read as the name of an agent. Of a folder, only the path is written: the agent explores it. A file too large or not in UTF-8 is not attached, with the reason; its path stays, and the agent can read it. While the agent works, only the path is written, since attachments wait for the end. Not proposed: what Git ignores, the packages, and the files that may hold secrets, so that Enter never sends one by mistake (the button still attaches them). The list is read again each time it opens (24 ms for this repository), one reading at a time;
  - attached images go before the text, in base64, in the form of each API: `images` (Ollama), `image_url` with a `data:` URL (OpenAI-compatible), `input_image` (Responses), an `image` block (Anthropic), `inlineData` (Gemini). They are read from the database once per turn, only for the model (not for the interface nor the export), and sent again at each request, so they weigh on the request and on the context; before a request, each counts as about 1,500 tokens. If the model of the session was changed for one the server says does not read images, each image is replaced by a note saying it was not shown. A server that says nothing may refuse them (HTTP 400, 413, 415 or 422, its message speaking of image, vision or multimodal; another refusal, such as a context too long, is left as it is): the request is sent again at once with the notes, the refusal staying visible; if that works, the notes are used directly for this model until Kryn is closed;
  - images given by an MCP server with a result (PNG, JPEG, GIF, WebP; at most 5 MB each and 5 per result, the others named in the text with the reason) are kept as bytes, marked in the result as `[image n: type, size]`, and given with it: in the `tool_result` (Anthropic), the `functionResponse.parts` (Gemini 3; older Gemini models get them after all the results, in the same turn) or the `function_call_output` (Responses); for Ollama and OpenAI-compatible servers, whose results are text only, in a message of the user right after the results of the answer; when the calls are told as text, after them the same way. They follow the result: deleted when it is removed to make room, and counted like attached images. Only the 10 most recent are sent, within 15 MB (those of the last call always go), the older ones replaced by a note: screenshots would otherwise add up at each step. Same notes and same retry as attached images for a model that does not read them;
  - old results of tools left out to make room (`history.rs`). Before each request, if the tokens counted for the last answer plus an estimate of what was added reach 80% of the context, the oldest results are marked (`tool_calls.removed_at`) until about 50%, all at once: each time changes the beginning of the conversation, which the prompt cache then no longer serves. Never to save money. The results of the last three answers with calls are kept if the rest is enough to go below 65%, otherwise those of the last one only. Always kept: results under 1,000 characters, changes of files, commits, failed calls and refusals. The model gets a note in place of the result (for a command, with its exit code), with its arguments unchanged; the session keeps and shows everything. The context is the one loaded (Ollama, LM Studio; if the model was unloaded, the last one seen since Kryn started) or the maximum given by a remote API; without it (OpenAI and some compatible servers do not give it), or if the server counts nothing, nothing is removed.
- Streaming:
  - Ollama: `POST /api/chat` in NDJSON; reasoning read from `message.thinking`;
  - OpenAI-compatible: `POST {base}/chat/completions` in SSE with `stream_options.include_usage`; reasoning read from `reasoning_content` or `reasoning`;
  - OpenAI: `POST {base}/responses` in SSE, with `store: false`: OpenAI is asked not to keep the conversation, all of it is sent each time. The reasoning is not shown: its summary may need a verified organization;
  - Anthropic: `POST {base}/v1/messages` in SSE, API version `2026-10-21`. Adaptive thinking with a readable summary if the model has it, otherwise no thinking. `max_tokens` is required: 64000 by default, or the maximum of the model if lower. Prompt cache asked;
  - Google: `POST {base}/models/{model}:streamGenerateContent?alt=sse`, with the summary of the thoughts if the model thinks;
  - a refusal or a blocked answer is shown as an error. Kryn never asks another model instead;
  - a stream that ends without an end mark is an error;
  - if nothing arrives during the idle timeout (300 s by default, set per model), the request fails.
- Stop: one `CancellationToken` per session, in `AppState`, interrupts the HTTP request. If the model is loading, Ollama gives up loading too.
- Startup: messages left `streaming` (application closed during an answer) become `interrupted`, and `running` sessions too. The answer is never restarted automatically.
- Generation parameters (`model_params`), read at each sending for the provider and model of the session:
  - only the fields set are sent; otherwise the server value applies (Ollama Modelfile, LM Studio preset);
  - Ollama: `options.temperature`, `options.top_p`, `options.num_predict` (max output tokens), `options.num_ctx`;
  - OpenAI-compatible: `temperature`, `top_p`, `max_tokens`; no context (LM Studio sets it when loading the model);
  - OpenAI: `temperature`, `top_p`, `max_output_tokens`; Anthropic: `max_tokens` only (it refuses the two others); Google: `temperature`, `topP`, `maxOutputTokens`;
  - the idle timeout stays on the client side;
  - reasoning level, only sent when set: `think` (Ollama: `false` or the level), `reasoning_effort` (OpenAI-compatible), `reasoning.effort` (OpenAI), `output_config.effort` (Anthropic), `thinkingLevel` (Google). The levels of a model are not known in advance: the server may refuse one or ignore it. `xhigh` is not offered for Ollama, which refuses it (HTTP 400);
  - the parameters sent are stored in the metrics of the answer (`metrics.params`) and shown in Details.
- Default model: setting `models.default` (`{ providerId, model }`), preselected when creating a session; otherwise the last model used (`ui.lastModel`).
- Preferred agent and model of a project (Projects screen, `projects.preferred_*`): the agent is preselected for a new session, and the model replaces the default one for a new session, plan, duel or scheduled task. An agent with a model (its own, or that of its type of task) keeps it, except the preferred agent: the model chosen with it comes first (`agentModel` in `src/lib/agent-model.ts`). Only a proposal: nothing is imposed on the tasks an agent writes in a plan. Cleared when the agent or the provider is deleted, by the command, as they are in the other database.
- **Local models only** (Projects screen, `projects.local_only`): the text of the project goes to no remote model.
  - The lock is `projects::check_model`, which reads the setting again just before each request: in `stream_patiently` (every request of a conversation: messages, plans, duels, relays, scheduled tasks, agents asked by others, side questions, summaries) and in `assist::answer` (titles, commit messages). Any new place that sends text of a project to a model must call it. A request already sent when the setting is turned on goes to its end.
  - Antigravity makes its own requests: `projects::check_antigravity` is called before the program starts and before each message, and turning the setting on stops its answer in progress (the program has up to 5 s to stop).
  - `projects::check_provider` refuses sooner, by the address of the provider, where a model is chosen (new session, change of model, plan, duel, relay, scheduled task, preferred model). An agent whose own model is remote is not offered to the others; in a new plan, its tasks get the model of the plan. The lists of models of the interface leave out the remote ones (`localOnly` of `ModelPicker`).
  - Local (`llm::runs_elsewhere`): the address is this computer or the local network (`llm::is_local`), and the model is not a cloud model of Ollama, known by its name (`:cloud`, `-cloud`) or by `remote_host` of `/api/show`, asked whatever the API used. If the server does not answer this, nothing is sent. Another local server that hands requests over to a remote one (a proxy) cannot be detected.
  - Not concerned: web searches, web pages, commands and MCP servers. A conversation without a project has no lock. The setting goes away with the project when it is removed from the list. A task of a plan not started yet keeps its model: if it is remote, the plan has to be made again.
- Export (`session_export`), always in English:
  - Markdown: header (project, agent, model, dates in UTC), messages with attached files (`<details>`, code block with a fence longer than any run of backticks in the file; images named, not copied), reasoning, tool calls, stops and errors, metrics and parameters;
  - JSON (`format: "kryn.session"`, `version: 1`): everything, content of attached files and instructions of the agent included, except the bytes of the images (named with their type);
  - both hold the system prompt (Markdown: a folded section; JSON: `systemPrompt { text, builtAt, note }`), with the role of the agent and the project instructions: the one Kryn would build at the time of export, for a model that uses tools. It is built at each turn from files that may have changed since: the export says so;
  - proposed file name: title without the characters forbidden by Windows, 60 characters at most, never a reserved name (`CON`, `COM1`…).
- Metrics:
  - input and output tokens given by the server; time to first token and total time measured by Kryn;
  - throughput: `server` if the server gives its generation time (Ollama `eval_duration`), otherwise `measured` (tokens of the server divided by the time after the first token).

### Several sessions at once

- Each session has at most one turn in progress; sessions run independently of the screen shown.
- **Limit per provider** (`slots.rs`): number of answers generated at the same time, `providers.max_parallel`, otherwise 1 for a local address (`llm::is_local`: they share one GPU) and 8 for the others. Changing it applies at once, also to the sessions that wait; answers in progress go on.
- A slot is taken for **one answer**, just before the request, and given back as soon as it ends: a session that runs a tool or waits for the user blocks nobody. It takes its place at the end of the queue for its next answer. First come, first served.
- A provider turned off, deleted, moved to another address or whose key changed gets nothing more from the turns already started: their next answer ends in error, and the user sends a message to go on.
- While it waits, the session stays `running` in the database; the event `queued` lets the interface show "waiting for its turn". "Stop" leaves the queue: the session becomes `cancelled`, without an answer message.
- **Busy provider** (`stream_patiently`): HTTP 429, 503 and 529 (Anthropic, overloaded) are asked again up to 5 times, after 2, 5, 15, 30 and 60 s, or the time the server asks for if it is longer (`Retry-After` in seconds, `retry-after-ms`, `X-RateLimit-Reset` of the free models of OpenRouter, `retryDelay` of Google), plus up to a quarter so that sessions refused together do not come back together. The refusal comes before any text: nothing is written twice. The session keeps its slot meanwhile, and "Stop" ends the wait. Shown at once, without another try: a server that asks for more than 2 minutes or says `X-Should-Retry: false`, a quota of the day or of the account, a request larger than the limit of a minute (`used_up`), a provider changed meanwhile. Side questions and `/compact` do the same; the titles written by the small model do not. Not covered: an overload told in the middle of an answer that has started, and a `Retry-After` given as a date (the usual waits apply).
- Sessions screen: one session, or up to 8 side by side, on two rows (`ui.sessions.view`). Beyond 4, each column keeps at least 300 px and the panels scroll sideways: only the choice of a session moves them, never a question that arrives (`show-in.ts`). A click in the list adds a session; when there is no room, it replaces the selected one. The inspector and the bottom panel follow the selected session. Each tool call and each undo belongs to the session of its panel.

### Plans

`plans.rs`, `commands/plans.rs`, screen Plans. A request is cut into tasks by an agent, approved by the user, then carried out by other agents.

- **Proposal**: the plan has its own session, read-only, with one more tool, `propose_plan`. It only stores a draft, checked by Kryn (20 tasks at most, known agents, no loop in the dependencies). A new proposal replaces the draft; once the plan is approved or refused the tool is refused.
- **Approval**: nothing starts before it. The user can change the title, the instructions, the agent, the model and the dependencies of each task, add or remove tasks, refuse, or talk with the planner.
- **A task is a session in its own copy of the project**, so the rules on tools, confirmations, copies and the limit of answers are those of every session. "Let the agents change files without asking" gives the Autonomous level to the tasks whose agent may write; commands and commits still ask.
- **Order**: a task starts when all those it depends on are done. Its copy starts from their work: Kryn makes a commit of each copy (`git/snapshot.rs`: temporary index, `commit-tree`) and merges them with `git merge-tree` (Git 2.38 or later). The branch of each copy it reads moves to that commit, without any file changing: if the user goes on with a task afterwards, its new work comes after what was given, and both can be merged. The Git screen then only shows what is new in that copy; "Results" still shows everything. A conflict is the error of the task. These commits hold every file Git does not ignore. A copy with new or changed files that may hold secrets, or with another repository inside, is refused: the user deletes, ignores or commits them.
- **What the agent receives**: its instructions, the request, and for each task it depends on the last answer (6,000 characters) the names of the changed files (100) and both commits its work lies between, which `git_diff` takes: a Reviewer reads the real changes of each task. The answer is replaced by a note if it goes to another model server after a command or a secret file, in this task or those before it.
- **"Done" means that the agent ended with an answer**, not that Kryn checked its work. An error, a stop, an empty answer or one cut at the limit of tokens blocks the tasks that depend on it, until "Try again" ends well or the user, who may talk with the agent in its session, chooses "Mark as done". A task whose session was deleted can be done again.
- **Stop** ends the answers in progress, at once, and no other task starts. After a restart the plan is stopped and its running tasks are interrupted: nothing goes on without "Resume".
- **Results** (`Results.tsx`): for each finished task, the files it changed since its copy was created, with their lines and their diff; a file changed by several tasks says so. The user chooses the tasks to merge (see "Copies of the project").
- Deleting a plan keeps its sessions and their copies.

### Duels

`duels.rs`, `commands/duels.rs`, `features/duels/`. The same request given to 2 to 4 models, with or without an agent, to compare what they do. Only for a Git project with a commit.

- **A contestant is a session in its own copy of the project**, all from the commit the project was at when the duel was created, even for one that starts later. Its message is the request, unchanged. "Let the contestants change files without asking" gives the Autonomous level to those that may write; commands and commits still ask.
- **Order**: the models of this computer or of the local network (`llm::is_local`) take turns, their check included, as they share one GPU and would be slowed down by one another. Only within a duel: two duels, or a duel and a plan, are not kept apart. The others start at once, within the limit of their provider.
- **Check**: the command chosen for this duel (the one of the project is proposed, and is not changed) runs in each copy once the answer has ended, without another click: Kryn runs one by itself only there and in "Until it passes", and it runs the code the models wrote with the rights of the user. The form says so. One at a time in the whole application.
- **Comparison**: result of the check, files and lines changed since the copy was made, duration, tokens and estimated cost (agents asked included). The duration goes from the sending to the end of the answer: waiting for an approval counts, the preparation of the copy and the check do not. "Keep this one" is the merge of the copies of the project, with its preview; the winner is noted only once merged.
- **What the user asks a contestant afterwards** changes its files and its tokens, not its state nor its duration. "Check again" runs the command on what is there now, and leaves the state as it was: a contestant that failed does not become done. Files the command creates and Git does not ignore count in the changes, and would be merged: the preview shows them.
- **Stop** ends the answers and the check under way; those that waited, or whose copy was being prepared, do not start. After a restart, nothing goes on by itself: "Try again" goes on in the same session, or sends the request there if it had not reached it.
- Deleting a duel keeps its sessions and their copies, unless the box is ticked.

### An agent asks another one

`delegation.rs`, tool `ask_agent(agent, task)`. The assistant has it unless the user unticks "Can ask the other agents" (setting `agents.assistantAsks`, read at each message); an agent has it if it is ticked among its tools.

- **The agent that is asked has its own session** (`sessions.parent_id`, `parent_call`), run by the same `run_turn`: its tools, questions, history and limit of answers follow the rules of every session. It does not get the conversation of the one that asks, only the task. Its last answer (12,000 characters) and the names of the files it changed become the result of the call, with a note if the limit of tokens cut it. If the user undoes a change it made, the one that asked is told at the next message. Its session is in no list, cannot be changed, continued nor deleted alone, and goes away with the one that asked.
- **Model**: its own, or that of its type of task, otherwise that of the session. An agent whose provider is missing or turned off is not offered.
- **Another provider**: if its address is not that of the session, the user is asked before anything is sent (once, for the session, refuse). If the conversation holds the output of a command or a secret file that this server did not get, the task may repeat it: the question comes back each time, whatever was allowed. If the provider of the session changed since the turn started, no agent is asked.
- **Rights**: read-only if the agent or the session is; otherwise the level of the session, read at each call, so "Accept all edits" in a question of the agent changes the session. It works in the folder of the session, its copy included. What the user allowed for the session is allowed for all its agents.
- **At the same time**: calls of the same answer that follow each other and go to agents that only read (tools or level), within the limit of the provider. Those that can write run one after the other.
- **One that was asked may ask others**, if it has the tool. `root_id` and `root_call` of its session give the session of the user at the top and its call that led there: folder, level, agreements, undo, plans and the log go through them, whatever the depth. An agent that only reads, or works for one that only reads, gives no more rights to the next one. If the private content of any conversation above did not go to the server of the next agent, the question is asked each time.
- **Limits**: 3 agents one under the other, 30 for one message of the user in all, and none that already waits for this answer (two agents would ask each other forever). An agent that makes a plan cannot ask.
- **Stop** ends them all. After a restart, all are interrupted.
- **Private content**: if it ran a command or read a file that holds secrets, its answer is kept from any other model server, as the output of a command is. If it read or changed a secret file allowed for its own server only, the answer is replaced by a note. After a command, the answer does come back to the server of the session, as the question says.
- The interface shows its conversation in the call (`AskedAgent.tsx`), opened when it asks something; its files, changes and commands are in the tabs of the session (`useAllMessages.ts`).

### Another agent answers a message

`@Name` in a message, anywhere in it: that agent answers it, in the same conversation and with all of its history. The next message without a name goes to the agent of the session again.

- The interface finds the name (`lib/mention.ts`: the first one, whole, whatever its case; not an address nor a package such as `me@code`, `@code/ui`), proposes the names after `@`, and says under the message who will answer and with which model. It sends the id of the agent (`sessions_send`); the text stays as it was written.
- **For this answer only** (`sessions::Answerer`), the turn has the instructions, the tools and the model of this agent (its own, or that of its type of task, otherwise that of the session). An agent that only reads only reads; otherwise the level of the session holds. The session does not change.
- **Another provider** gets the conversation: the interface says so before the message is sent, there is no other question. What commands wrote and the secret files allowed for one server are left out for another one, in both directions; so are the answers that may quote such a file (`withhold_answers`: those of the same provider after it was read). The other answers are sent, even if they quote the output of a command.
- **Room made for a smaller model** (`history`) only holds for this answer: the session keeps its old results for its own model.
- `messages.agent` keeps who answered (id and name), `NULL` for the agent of the session. When the one that answers changes, a note before the message of the user tells the model whose answers are above (`tell_who_answers`): it would take them for its own. The notes depend on stored messages only, so what was already sent stays the same for the prompt cache, but the instructions and the tools of another agent are not in this cache.
- **While an answer is under way**, a message that names an agent other than the one answering waits for its end, then is sent; each named agent gets its own message. If the answer is stopped or fails, they come back in the box. In the session of a task of a plan, such a message comes after the task is done: the tasks that start from it do not have what it changes.

### Side questions

`sessions/side.rs`, `commands/side.rs`, `stores/side.ts`, `features/sessions/SideChat.tsx`: a panel beside the messages (under them when there is no room) where the model of the session answers a question from the conversation.

- **The texts are not stored**: neither the question nor the answer is in `data.db`, and the agent never sees them. The interface keeps them until Kryn closes, and gives the earlier ones back with each new question: the last ones (12,000 characters at most), and only those answered by the same server, as an answer may quote a secret file allowed for it. "Start again from here" erases them. "Add to the message" puts an answer in the message box; the user sends it, or not.
- **Same beginning as the requests of the session**: `offer` and `Requests` (`sessions.rs`) build both, the question comes at the end, as the next message of the user would. The prompt cache of the server then serves the question and the next request of the agent (measured with Ollama and LM Studio). This is why the tools are declared and `tool_choice` is left alone; the question asks for an answer without tools, and a call made all the same is not run: the panel says to ask in the session.
- **While the agent works**: the question takes a slot of its provider (`slots`), as any answer. With one answer at a time (the default), it waits for the answer under way, then the agent waits for it. A call not finished yet is told as in progress.
- **Near the limit of the context**, old results are left out of this request only; the session keeps them.
- One question at a time per session, with a Stop button. Deleting the session or its project stops it. A question goes to the agent of the session, never to one named with `@`; no attachment.
- **What each answer used is stored** (`side_answers`: provider, model, end and figures, never a text), and goes with its session: it counts in the use of the models, and in the tokens and the estimated cost of the session (tab Details). A question stopped before it was sent counts for nothing. Those asked before `data.db` v28 were not recorded. They are not in the log nor in the exports.

### Summary of a conversation (`/compact`)

`sessions/summary.rs`, `features/sessions/Summary.tsx`: the model of the session writes a summary, and the next requests start from it instead of the old messages.

- **Nothing is deleted**: the messages stay in `messages`, shown, searched and exported. `stored` still returns the whole conversation, and the rules about secrets (`withhold_answers`) and the notes about who answers are worked out on it; only `Requests` then leaves out what the summary covers.
- **Asked like a side question** (`side::answer`): same beginning as the requests of the session, for the prompt cache. Old results are left out of this request only if it is too large; if it still does not fit in a known context, it is refused, as a server that drops the beginning would have the summary written without it.
- **Cut at a message of the user**: the last whole turns stay as they are, up to 15% of the context and 20,000 tokens (8,000 when the context is not known). A last turn larger than that is summarized too.
- **What the model gets**: a note, the summary, the last messages of the user in this part (400 characters each, 4,000 in all) and the files changed in it. The last two come from the records of Kryn, not from the model: in a trial, a 27B model left out of its summary a file it was told not to touch; then the messages kept. The changes undone since are still told.
- **Only sent to the server that wrote it**, as it may quote a secret file allowed for this one. With another provider, the whole conversation is sent, or the summary written by that one.
- **Each size counted says with which summary** (`metrics.summary`): those counted with another one, or without, are ignored when working out what the next request weighs. Otherwise results would be removed for good just after a summary, or nothing would be once it is removed.
- A second summary covers the first. "Start again from here" erases a summary written after the message chosen (`read_to`), even if this message was kept: the summary may tell of what is hidden now, a secret included. The dialog says so. Removing a summary sends the messages again, except the results already left out to make room.
- What it used is stored in `side_answers` (`kind = 'summary'`).
- **Instruction** (`/compact <what to keep>`, 2,000 characters at most): added to the request, only for this summary. It ends at the first empty line: what follows stays in the box. It is not stored, and goes back to the box if the summary fails or is stopped, even with another session shown.
- **Proposed** above the message box (`proposesSummary` in `src/lib/summary.ts`), never made without a click: from 70% of the context, before old results are left out (80%), or from a number of tokens, 100,000 by default (`ui.summaryAt`, Settings › Agents), as a model with a context of a million tokens hardly ever reaches 70%. After "Not now", only once the conversation has grown by a quarter, or with another size of context; the same after a summary, as what is left may already be over the limit of a small context. The answer is forgotten when Kryn closes. The summary is refused when the conversation leaves no room for it (`too_long`): with a context of 8,000 tokens or less, from about 75%. A long turn may go past it at once, and so may a proposal put off.
- Not done: summary made automatically, another model for the summary.

### ChatGPT

The GPT models with the ChatGPT plan of the user, without an API key (`chatgpt.rs`). Why directly and not through Codex: [DESIGN.md](DESIGN.md) §11.

- **Provider**: of the kind `chatgpt`, at most one, added turned off, with a fixed address: `https://api.openai.com/v1 (ChatGPT)`, not the text of the API key provider, so that an agreement to send a secret file, a summary or a context size known for one account is not used for the other (`chatgpt::api` gives the real one). It cannot become a provider of another kind, nor the reverse.
- **Sign-in**: authorization code with PKCE, in the browser of the user, back on `http://127.0.0.1:<port>/auth/callback` (`mcp/login.rs` listens). The first one registers Kryn (`dynamic_agent_client`) and OpenAI gives a client of its own, kept for the next ones with an identifier of this installation (random, `urn:uuid`). The identity token is checked: signature (RS256, by Windows, `BCryptVerifySignature`), issuer, audience, end, nonce. Another account than the first one is refused. Once OpenAI answered, the end runs in a task of its own: cancelled or failed, the tokens received are revoked. If OpenAI refuses the code (`invalid_grant`), the client it gave is kept, and the user starts again with it, as its documentation asks.
- **Tokens**: one JSON record in the vault (`chatgpt:<address>`), bound to the origin of the address. Renewed 5 minutes before the end, one renewal at a time, in a task of its own: a refresh token is good once, so stopping an answer must not lose the next one. An end told by OpenAI (`invalid_grant`…) clears the tokens; a failure of the moment does not. Signing out revokes, then forgets; the provider cannot be deleted before. The state of the server is asked at most every 10 minutes, which renews the token too but uses no model.
- **Requests**: those of the Responses API (`llm/responses.rs`), adapted (`adapt`): tools in one namespace `kryn`, neither temperature, Top P nor output limit. The errors of the plan (`subscription_sharing_*`) are told in plain words and a usage limit is not tried again.
- **Never by itself**: `providers::check_alone` refuses it, like Antigravity, in scheduled tasks, plans, duels, "Until it passes" and for the small model. `chatgpt::within` marks an answer that nobody wrote a message for: no agent asked during it gets the token either.
- **What Kryn does not know**: what is left of the plan. OpenAI only shows it on its site ("Manage usage"). If a price is set in Settings for the same model name at every provider, the cost shown is that of the API, not of the plan.

The tests play OpenAI on this computer, signatures included.

### Antigravity

A session can be held by Antigravity, the coding agent of Google, instead of a model (`antigravity.rs`, `sessions/agy.rs`). Kryn starts the program that the user installed and signed in to, unmodified, through its documented interface `agy acp` (Agent Client Protocol: JSON-RPC, one message per line). Why and under which terms: DESIGN §11.

- **Provider**: of the kind `antigravity`, at most one, added turned off. No address, no key. Its models come from `agy models`, started when the lists of models load while it is turned on; its quota from `agy usage --json`. Neither uses the quota, and nothing is started while the provider is turned off, unless the user tests the connection. The status asked every few seconds only looks whether the program is there.
- **Which program**: `agy` in the `PATH`, otherwise `%LOCALAPPDATA%\agy\bin\agy.exe`. Before 1.5.31 it is refused: these versions write to the disk without end. It gets the environment without the variables that look secret, like every program Kryn starts.
- **Only the messages of the user**: `sessions_create` is the only place that marks a session (`sessions.agy`). `agy::turn` refuses any other one, and `chat_stream`, through which everything else goes, refuses this kind. So scheduled tasks, plans, duels, "Until it passes", its relays, `ask_agent`, side questions, `/compact`, titles and commit messages cannot use it. One message at a time: the provider has one slot, held for the whole answer.
- **One message**: a process is started in the folder of the session, the conversation is opened or taken back by its id (`session/resume`), then the mode, the model and the level of thinking (`low` unless the user chose another) are set and read back: if one was not taken, nothing is sent. The process is closed after the answer. If Antigravity no longer has the conversation, the user is told: it never starts again from nothing.
- **What it asks** (`session/request_permission`) is shown with its changes; the answer is "once" or "no". The options that last are never chosen, and `--dangerously-skip-permissions` is never given. While a question waits, a second one about the same call is refused, and what is shown does not change: an answer is always about what the user read. A request that only offers a lasting permission can only be refused. Stopping sends `session/cancel`, answers `cancelled` to what is pending and leaves 5 s.
- **Levels**: "it asks, by its rules" (its mode `default`) and "accepted edits" (`accept-edits`). No read only level: Kryn could not guarantee it.
- **Calls** are kept in `tool_calls` as `agy:<name>`, with their title, arguments (64 KB at most) and changes (1 MB at most). The risk shown comes from what it says. A call done without a question or a decision was not asked, and one that it reports as done in spite of a refusal is shown so.
- **Changes**: with its question, `agy` 1.6.4 only gives the part it replaces, and the whole file once done. Kryn completes the question from the file on the disk, so that the lines and what is lost are seen; if the part is in several places, it is shown without line numbers. A file of secrets, or outside the project once the links are followed, is not read, and what `agy` tells of it once done is not kept. "New file" is only said of a file that Kryn saw absent; otherwise the user is told that the old content is not shown.
- **What Kryn does not control**: Antigravity reads, writes and runs by itself, with its own rules, settings and MCP servers. The protected folders, the secrets masked, the instructions of the project and undoing do not apply to it.

The tests use a fake `agy` (`antigravity::fake`), which is the test program itself.

### Slash commands

`/` at the start of the message being written lists the commands (`features/sessions/Slash.tsx`, `lib/slash.ts`); Enter or Tab chooses one, Escape closes the list. An action chosen with Enter runs at once, unless a text follows its name: it is then only written, as with Tab.

- **Templates**: choosing one puts its text in the box, the caret where `$ARGUMENTS` was; the user reads it, completes it and sends it like their own text. `/name arguments` written in full and sent goes out as the template with its arguments (at `$ARGUMENTS`, or after a blank line without it). Nothing is hidden: the conversation keeps the text sent.
- **Of Kryn**: `/review`, `/explain`, `/tests`, in the language of the interface; and `/check`, an action that runs the check of the project (or asks for its command), refused while the agent or a check works; and `/compact` (see above), offered without a project too.
- **Of the project** (`prompts::list`): one file `.kryn/commands/<name>.md` each, versioned with the project; `name` in lower case letters, digits, `-` and `_`; 16 KB and 100 files at most; the first line that is not empty describes it. Read again each time the list opens. One of them may take the name of one of Kryn. Files left out are named under the list, with why.
- From a cloned repository, a template is only text the user sees before sending it: it runs nothing by itself.
- **Skills** that are on come last, if the agent of the session can use them: choosing one writes a request to use it, not its text. A skill takes the name of no command.

### Skills

`skills.rs`, Skills screen. A skill is a folder with a `SKILL.md` file: a header (`name`, `description`), then instructions for one kind of work, and other files if it needs them (the format of agentskills.io, that of Claude Code).

- **Where**: `.kryn/skills`, `.agents/skills` and `.claude/skills`, in the folder of the user and in that of the project (never the copy of a session). The same name twice: those of the user before those of the project, then this order.
- **What the model gets**: with none on, nothing changes in the requests. Otherwise the tool `use_skill` is declared, its description holds the names and descriptions (1024 characters each at most), and one sentence at the end of the system prompt says that skills are instructions, unlike the other results of tools. It loads the text with `use_skill(name)`, and another file of the skill with `file` (400 lines or 24 KB per call, never a secret file nor one outside the skill). The screen tells about how many tokens the list adds.
- **Off until the user turns them on**, one by one. One of the user is then read as it is, even after a change.
- **Approval, for those of a project**: they tell the agents what to do, and a cloned repository may bring some. The user reads the text and the list of the files, then approves this version: `approved_skills` keeps a SHA-256 fingerprint of the names and contents of all its files. They are compared at each turn and at each call, and a file is compared again when it is read. A change, a new file or a missing one: the skill is no longer used, and the screen and the Context tab of the session say it waits. Refused: more than 300 files or 20 MB, a link inside the skill, a folder that leads out of the project.
- **No permission comes with a skill**: `allowed-tools` is ignored, and a script it asks to run is a command like another. The commands Claude Code runs while it loads a skill (`` !`command` ``) are not run: the model is told. `${CLAUDE_SKILL_DIR}` is replaced by the folder of the skill.
- `disable-model-invocation: true`: the model is not told about the skill, it is used only when the user names it.
- Reading a skill asks nothing: the user turned it on. An agent other than the assistant needs `use_skill` among its tools.
- The header is read without a YAML library, and leniently: many existing files are not valid YAML. A folder without a description, larger than 64 KB, or with a name that cannot be typed after `/` is left out, and the screen says why.
- `.agents` is a protected folder, as `.claude` and `.kryn`: an agent that writes there is always asked about.

### Agents

- An agent (`agents.rs`, `config.db`) has a name, a role (colour and icon only), instructions, a list of allowed tools, a starting permission level and, optionally, a model.
- Its look (`config.db` v10, columns `icon`, `color`, `image`; each empty one comes from the role): one of 20 Lucide icons (same list in `agents.rs` and `identity.tsx`), a colour `#rrggbb` (10 offered, or any other), or an image of the user. The interface makes the image square (its middle) and 64 × 64 pixels, then sends it as a PNG data URL; Kryn refuses anything but a PNG of at most 32 KB. The image replaces icon and colour. The copy a session keeps of its agent holds its look; copies made before have the look of their role.
- Six presets, one per role, are added at startup if they are missing. They can be changed but not deleted; "Original settings" puts the values of `presets()` back in the form. Their description is that of the role, translated by the interface; their instructions are in English, the model answers in the language of the user.
- **A session keeps a copy of its agent** (`sessions.agent`, JSON) made when it is created: changing or deleting an agent does not change the sessions it started, and the beginning of the requests stays the same, so the prompt cache still serves. The agent of a session does not change; its model and its level do.
- Without an agent (`NULL`, "Assistant"): every tool but `search_web`, which is chosen in Agents › Assistant, and the same system prompt as before.
- The tools an agent does not have are not declared, **and a call to one of them is refused** before anything is read (`tool_calls::run`). Raising the level of the session does not give it more tools.
- Deleting a provider takes away the model of the agents that used it, and of the types of task.
- **Model of a type of task** (`routing.rs`): the type is the role of the agent (Other is not one). A new session and the tasks of a plan are proposed the model of the agent, else the one of its type of task, else the default one. The forms of a new session and of a new plan say where it comes from; the tasks of a draft only show the model. The user can choose another one. A task added by hand without such a model takes the one of the last task. Without a default model, the last one used is proposed. Nothing changes the model of an existing session.

## Tools and permissions

Ten tools of Kryn work on the project (`ask_agent`, `web_preview`, `web_preview_act`, `read_web_page`, `search_web` and `use_skill` are apart). The two Git ones are only declared if the project is in a repository, `web_preview` and `web_preview_act` if a page of the project is open, and `use_skill` if a skill is on: what is declared is sent with every request.

| Tool | Effect | Limits (always told to the model) |
|---|---|---|
| `list_dir(path)` | direct content of a folder | 500 entries |
| `read_file(path, start_line?, line_count?)` | UTF-8 text file, or text of a document (`documents.rs`), by parts; a PNG, JPEG, GIF or WebP image of at most 5 MB (known by its first bytes) is given as those of the MCP servers; the first line tells which lines are shown and how to go on | 400 lines or 24 KB per call; 10 MB file, 100 MB for a document |
| `search_code(pattern, path?, regex?)` | matching lines (`path:line: text`); case ignored unless the pattern has an uppercase letter | 100 results, 200 characters per line, 2 MB files, 20 s; the project `.gitignore` is respected; `.git`, installed packages (`node_modules`, `.venv`, `__pycache__`, unless asked), binary files, links and secret files skipped; first 20 KB of each line |
| `edit_file(path, old_text, new_text)` | replaces a unique excerpt of an existing file | 256 KB before and after; UTF-8 |
| `write_file(path, content)` | creates a file (and its folders) or replaces its whole content | same; refused on an existing secret file |
| `move_file(from, to)` | moves or renames a file, and creates the missing folders | 1 MB; not a folder, not a secret file, never replaces a file; a change of case only is refused |
| `delete_file(path)` | deletes a file | 1 MB; not a folder, not a secret file |
| `git_diff(path?, commits?)` | changed files since the last commit, or between two commits (`a..b`), or the changes of one of them | 200 files; 24 KB |
| `git_commit(message, paths)` | commits whole changed files | 4000 characters of message |
| `run_command(program, args?, cwd?, timeout_s?)` | runs a program and gives its exit code and output | 120 s by default, 1800 at most; 8000 characters of arguments; output: first 6 KB and last 14 KB |

### Pages of the web

`tools/web_page.rs`, tool `read_web_page(url, start_line?)`, for the assistant and the agents that have it ticked, with or without a project. It reads one address, given by the user or found in a page already read or in a search (below).

- **Agreement**: always asked, at every permission level (`Target::Web`), since an address may carry data out. The question shows the whole address as it is sent. "For the session" holds for the site (scheme, host and port) and one model server: the agent then chooses the addresses of this site by itself. Once the conversation, or one that asked for it, holds a secret file (read by an agent or attached by the user), each address is asked again and can only be allowed once.
- **What is sent**: the address and `Kryn/<version>`. No cookie, account nor previous address.
- **Public addresses only**: names of this computer or of its network, and private or reserved IP addresses, are refused. Every name is resolved by Kryn, which connects to its public addresses only: a public name that leads to a private address is refused too, and one that changes in between leads nowhere else. In IPv6 the machines of a home have public addresses: those that share the first 56 bits of the address of this computer are refused as well.
- **Redirections**: 5 at most, on the same site or to its `https` version. For another site, the agent gets its address and must call the tool again, so the user is asked.
- **Limits**: 30 s, 5 MB, 5 s to parse the HTML (a page nested on purpose would take minutes; "Stop" also ends it) and 500,000 elements, then the parts of `read_file` (400 lines or 24 KB). Each part loads the page again. A small page can also be made to grow when it is written: only the attributes that are used are read, the title is cut at 200 characters, a link over 2,000 characters or beyond 2 MB of addresses keeps only its text, and lists and quotes are indented on 8 levels at most.
- **Text**: HTML becomes Markdown (`dom_query`): the main part if there is one, without menus, scripts, forms, hidden parts nor the list of its other languages, with whole links and the description of the images. Other texts (Markdown, JSON, source files) are given as they are. The result starts by saying that it was written by the page.
- Another model server gets these results later, unlike those of the other questions: the page is public, and the agreement was about its address.

### Search of the web

`tools/web_search.rs`, tool `search_web(query)`, with the free service of Parallel (`mcp.parallel.ai`), which asks for neither account nor key.

- **Never imposed**: nobody has it until the user chooses it, so that the search of an MCP server can be used instead, without a word sent to Parallel. It is ticked for each agent, and for the assistant in Agents › Assistant: the choice is kept with its MCP tools (`agents.assistantMcpTools`, then `sessions.mcp_tools`), for the sessions created afterwards and those the user updates. If an agent has both, it chooses, and each question says where the search goes.
- **Agreement**: always asked, at every permission level (`Target::Search`), with the exact text. "For the session" holds for all the searches with this model server. Once the conversation holds a secret file, each search is asked again and can only be allowed once, as for the pages.
- **What is sent**: the text of the search (400 characters at most) and `Kryn/<version>`. Neither the model, the project nor an identifier. The service sees the IP address, and its terms let it keep the searches and train models with them: the question says so.
- **Call**: one `tools/call` request to its MCP server, without opening a session, which it does not require today. It is not one of the MCP servers of the user: nothing else of it is used, and its description of its tools is ignored. No redirection, 30 s, 2 MB.
- **Result**: 10 pages at most, each with its title, date, address and 1,200 characters of excerpts on one line, so that a page cannot imitate another result. It starts by saying that it was written by the pages. To read one in full, the agent uses `read_web_page`, which asks for its site.
- **Failure**: the limit of the service (HTTP 429), a refusal or an answer that cannot be read is told to the agent. Nothing is tried again.

### MCP servers

`mcp.rs`, `mcp/client.rs`, `mcp/login.rs`, `mcp/offers.rs` (official SDK `rmcp`): servers added by the user that give more tools to the agents, either programs of this computer or remote ones. They are **not trusted**.

- **Local**: a server that is on starts with Kryn and stops with it, with all the programs it started (job object, also after a crash of Kryn). It is found like a command (`PATH`, no shell), works in the folder of the user, and does not get the variables of the user that look like secrets. The ones added in its form are given to it; their values are in the vault, `config.db` only has their names.
- **Remote** (Streamable HTTP): `https`, or `http` for this computer and the local network only. A redirection is only followed to the same server. The headers added in the form are kept like the variables. If the address moves to another server, its headers and its sign-in are deleted.
- **Signing in** (OAuth 2.1 with PKCE, by the SDK): only when the user asks for it, in their browser, which comes back to a port of this computer opened for that time. The tokens are in the vault, tied to the address of the server.
- **Failure**: a program or an address that does not start, does not answer as an MCP server (120 s, the time of a first download) or stops is shown as failed with the reason and the end of its error output. Nothing restarts by itself. An agent that has tools of a failed server does not answer: it would otherwise work without them, silently. If the server is off, its tools are just not given.
- **Choice per agent**: tools are ticked one by one in Agents. The general assistant (sessions without agent) has none, unless the user ticks some in Agents › Assistant (setting `agents.assistantMcpTools`); each session copies that list when it is created (`sessions.mcp_tools`), like a session keeps its agent. Once the two differ, "Update the tools" under the message box (`UpdateTools.tsx`) copies the list again, with what was added and what was taken away (what was agreed "for the session" for a tool taken away is forgotten); never by itself, so that an older conversation gets no tool without the user. The update is kept (`tool_updates`), shown in the conversation, and told to the model in a note with the next message of the user (`sessions/tool_updates.rs`): a model that answered that it had no such tool goes on saying so otherwise. The note only tells what is true of the request: a tool added is not told to a read-only session, which does not get it. It is not sent to another agent chosen for the message. It helps, but a small model may still say that it lacks a tool. A tool added later by a server is given to nobody. Deleting a server takes its tools away from the agents, the assistant and the sessions.
- **Names**: the model sees `server__tool`, 64 characters at most. A tool whose name cannot be written this way, or whose arguments a provider would refuse (invalid schema, more than 32 KB), is shown as not usable. 500 tools at most per server, 16 MB per message, and a server that keeps saying that its tools changed is asked every 2 s at most.
- **Permissions**: every call is *Execute* and asked, at the Autonomous level too: once, or for the session (this tool of this server, whatever its arguments, until its program, address, arguments, variables or sign-in change). A read-only session has no MCP tools. What the server says of its own tools (`readOnlyHint`) is ignored.
- **The question** shows the server, the tool and all the arguments, never cut. The result is bounded like that of a command, kept in the history, and not sent to another model server than the one agreed.
- **What a call changed** (`tools/outside.rs`): before and after each call to a server of this computer, Kryn looks at the files of the folder of the session, and keeps both versions of those that changed. The call lists them, and the user can put back all those that were kept, or none if one has changed since. A file that Kryn had not seen before may come from a place it does not look at: it is never deleted but moved to `removed\<call>` in the data folder, which nothing empties. The copy before the call is only in memory, and files whose size and date are the same are not read again. Not looked at: what Git ignores, installed packages and what is outside the project. Listed but not kept: secret files, those over 1 MB, new ones if a `.gitignore` or `.ignore` changed too, names that only changed case, all of them beyond 500 files (the first 500 are listed) or 20 MB, and those for which no room was left: the copies of all the sessions at work share 200 MB of memory (once for those of the same folder), plus 20 MB for what the calls change. Beyond 50,000 files or 20 s, before or after the call, nothing is listed and the call says so. Stopping during the first copy prevents the call.
- **Prompts and resources** (`mcp/offers.rs`, `McpOffers.tsx`): chosen by the user with the "MCP" button under the message being written, which is there when a running server has some. No model, agent or tool reaches them.
  - A **prompt** goes in the message being written, after its arguments are asked. The user reads it, changes it and sends it like their own text; invisible characters are spelled out (`⟨U+202E⟩`). If it has answers of an assistant, each part starts with “User:” or “Assistant:”. If it names an agent (`@Name`), that agent answers, as the line under the message says before it is sent. Its images are only named.
  - A **resource** is attached like a file, with the same limits (a text of 256 KB or an image of 5 MB). Its path is `mcp:<server>:<uri>`. It is read when chosen, then again when the message is sent (without the cache of the SDK), which fails if the server no longer runs. The server is found by its name: if the user replaced it by another one of the same name, that one is asked. Its text cannot close the `<attached_file>` it is given in. Like a file, it goes to the model server of the one who answers.
  - Addresses with variables (RFC 6570) are filled in when they only have `{name}`, `{name*}` or `{+name}`; the others are listed but cannot be chosen.
  - The lists are asked each time the window opens (30 s at most), 500 prompts and 500 resources shown per server; long descriptions are cut, and those with too long a name or address, or more than 50 arguments, are left out, which the window says. Not handled: suggestions for the arguments (`completion`), being told that a resource changed (`subscribe`).
  - A server that has only prompts or resources, without tools, works too.
- **Offered to the servers**: nothing (no sampling, no questions to the user, no list of folders).

### Reasoning and tool calls

DeepSeek refuses (HTTP 400) a request with tools if the `reasoning_content` of a past answer is missing. The displayed reasoning is therefore sent back to `api.deepseek.com`, in each request with tools, only if it comes from this same server. Its documentation says that all its models can use tools: they are offered without a setting.

OpenRouter asks to give back the `reasoning_details` blocks with the tool call they produced (signatures, encrypted data). They are kept as is in `messages.reasoning_details`, with the address of the server, and only sent back to that server and model: they may quote a secret that was read.

### File changes

- **Propose** (`Change`, `tools/write.rs`): the complete new content is computed before the question. The diff compares the exact texts and is never cut: a change of line ending or BOM shows, and characters that are invisible or reverse the reading direction are spelled out (`⟨U+202E⟩`). "Accept" is only active once the diff is displayed.
- **Excerpt** (`tools/text_edit.rs`, derived from Codex, Apache-2.0): exact text, otherwise whole lines ignoring spaces at the end. It must designate a single place. Another indentation is an error that gives the line: guessing could change the meaning of the code.
- **File format**: line endings, BOM and final line break are kept. New file: UTF-8, LF (CRLF for `.bat` and `.cmd`).
- **Decide**: one question per change, no agreement "for the session". The reason of a refusal is given to the model.
- **Write**: the path is resolved again and the content compared; at the slightest difference nothing is written. Then a temporary file in the same folder, and a rename.
- **Read-only**: refused before any access to the file. Likewise, errors about a secret file say nothing of its content: they would let it be guessed without asking the user.
- **Stop**: a write that has started is finished and recorded as `done`. After a crash at that moment, the model is told that the file may have changed.
- **Critical**: `.git`, `.kryn`, any `HEAD` file, and the files of a repository without a `.git` folder.
- **Kept**: both versions in `file_changes`, deleted with the session. Nothing for a secret file: its diff only exists in memory during the question, and the content written by the model is not sent to another server. Nor are the arguments of a call that failed before its path was known.

### Moved and deleted files

- `tools/relocate.rs`. What is refused is what Kryn could not put back: more than 1 MB, or a file that may hold secrets, of which it keeps no copy, or a name that it does not create (invisible characters). A link is refused too: the file it leads to would go. A secret file is not moved either: under another name, its content would no longer be asked about.
- **Decide**: a deletion is *Critical*, so asked at every level, with the content that goes. A move is a *Write*, like a change of content; it is critical if one of its two places is protected.
- **Do**: the paths are resolved again and the content compared, then one operation of Windows (`MoveFileExW` without replacing). A file created at the new path meanwhile stays, and the move fails.
- **Kept** in `call_files`, like the files changed by an MCP server: written just before the operation, and forced to the disk (`Db::synced`), so that neither a crash nor a power cut loses the content; removed if it fails. The undo is the same, all or nothing.
- Limits: the undo creates the file again (its dates, attributes and own permissions are lost); deleting the session deletes the content kept; the folders left empty stay, also after an undo; the files that mention the moved one are not changed. The agents created before these tools do not have them until they are ticked in Agents (or the original settings of a preset are taken back), nor do the sessions these agents already have.

### Commands

- **No shell**: a program and its arguments, as a list. The program is an installed one (looked for in the folders of `PATH`, never in the current folder) or a file of the project (`./check.cmd`). The question shows the full path of the file that will run, the folder, the time limit and the whole command.
- **Agreement**: once, or for the session. "For the session" covers the same program, arguments, folder and time limit, with the same model server. It ends when a file of the project that the command names changes (`caution.rs`: the program itself, an argument, `--option=file`), or the nearest `package.json` for npm, npx, pnpm, yarn and bun: the hash of these files is kept in the target of the call, and the question names those that changed. Data files (logs, databases, text, images) do not count, except the one an interpreter runs or an option gives (`-r requirements.txt`). Nor do the files given to a tool that tests or checks them (`pytest a.py`, `eslint a.ts`), which change between two runs by nature. For those, and for what a script uses in turn, it also ends when the agents have written, since the last run and without showing it, a line that deletes files or starts programs (`new_risks`, a list of the usual ways in each language, `.md` files left out); the question names the file and the line, also the first time a command is asked. Code hidden on purpose is not recognised. What a command, an MCP server or the user wrote is not looked at. The files are read again just before the command starts: if one changed while the question was shown, nothing runs (except for critical commands, whose files are not followed). The list of commands of a project (Autonomous) does not look at the files, and what it holds is not asked, even if it would be critical: such a command can no longer be added to it.
- **Critical**, so always asked, with the reason shown (`caution.rs`): shells, deletions, system tools, `git` except its reading commands, code given in the command (`python -c`, `node -e`, `npx -c`…), commands that name a secret file or a place outside the project (`..`, a whole path, a network share, a link of the project that leaves it), batch files whose arguments hold `& | < > ^ % "`. A command started by another is looked at too (`npx rimraf`, `uv run python -c`). This only recognises obvious cases: the barrier is the agreement.
- **Stop** (`process.rs`): the program is created suspended, put in a Windows job object, then started. Everything it started ends with it: at its end, at the time limit, on "Stop", and if Kryn is closed or crashes. No server can therefore be left in the background.
- **Environment**: variables with the name of a secret (`*_KEY`, `*TOKEN*`, `*PASSWORD*`…), or whose value holds a password or an address with a user, are removed. `NoDefaultCurrentDirectoryInExePath` is set: without it, an installed tool such as `tsc.cmd` would run a `node.cmd` placed in the project. `PYTHONIOENCODING=utf-8` is set unless the user chose another value.
- **Output**: errors and standard output in their order, without colours; each line is read as UTF-8, otherwise in the OEM code page. An exit code other than 0 is a result, not an error of the tool.
- **Other server**: if the session moves to another model server, neither the arguments nor the output of past commands are sent to it.

### Environment of the project (`.kryn/project.toml`)

`project_file.rs`: a file of the project that sets the environment of `run_command` and of the Check button. Kryn applies it itself and does not add it to what the model receives (an agent may still read it, as any file of the project). The terminals of the user, Git and the MCP servers do not get it.

```toml
[environment]
conda = "F:/Micromamba/envs/demo"   # full path of a conda or micromamba environment
path = [".venv/Scripts", "tools"]   # folders placed first in PATH, relative to the project or full
[environment.variables]
RUST_LOG = "debug"
```

- **`conda`**: the folders conda places first in PATH when it activates an environment on Windows (the environment itself, `Library\mingw-w64\bin`, `Library\usr\bin`, `Library\bin`, `Scripts`, `bin`, those that exist), and `CONDA_PREFIX`. The folder must have `conda-meta`. The scripts of `etc\conda\activate.d` are not run: those of OpenSSL, the usual ones, only set `SSL_CERT_FILE` (`<env>\Library\ssl\cacert.pem`) and `SSL_CERT_DIR` (`<env>\Library\ssl\certs`), to put in the variables if a program needs them.
- **`path`**: after those of conda, before the PATH of Kryn. Each folder must exist. Relative folders are read against the folder of the project, also for a session with a copy (where ignored folders such as `.venv` are missing). So a command of a session with a copy uses the `.venv` of the project: `pip install -e .` run there installs into it, pointing to the copy.
- **Variables**: added to those of Kryn, after the removal of the secrets. Refused: `PATH`, what the safety of the commands depends on (`NoDefaultCurrentDirectoryInExePath`, `ComSpec`, `PATHEXT`, `SystemRoot`, `windir`), and names or values that look like a secret (the same rule as the removal): the file is versioned and the agents can read it.
- **Reading**: 64 KB at most, UTF-8; a byte order mark is removed and `\r\n` becomes `\n`, so a checkout that changes the line ends does not ask again.
- **Approval**: the file changes which programs run, and a cloned repository may bring one. It applies only once the user approved its exact content in the screen of the project (stored in `projects.approved_project_file`). Any change, by the user or an agent, asks again. The approval can be withdrawn there. The program is looked for in the new PATH before the question, so the question shows the file that will really run.
- **Folders inside the project**: the approval covers the text, not the programs of the folders. The screen lists the folders of the environment that are inside the project, so the user checks them. While the file applies, writing there is critical for the agents (always asked, as `.git` or `.kryn`): otherwise an agent could write `tools/git.cmd` and run it through an allowed `git status`.
- **Not applied** (not approved, unreadable, no longer valid, a folder removed): the commands run with the environment of Kryn, and the result says why on its first line, for the agent and for the Check.
- Read again at each command: the folder of the project, never the copy of the session.

### Check of the project

`checks.rs`: one command per project, chosen by the user (`projects.check_command`), run when they click "Check" under the message being written.

- **Never run by itself**, neither after a change nor at the end of an answer. The first click asks for the command, with a suggestion from the files of the project: `check` or `test` script of `package.json` (with `pnpm`, `yarn` or `bun` if their lock file is there; not the default of `npm init`), then `cargo test`, `go test ./...`, `python -m pytest` (with `pytest.ini` or `[tool.pytest` in `pyproject.toml`). The user changes it before saving.
- **Same rules as the commands of the agent** for what runs (see "Commands"): no shell (words split on spaces, double quotes group; `&&`, `|`, `>`… refused), program from `PATH`, from the folder of the session, or given by its full path anywhere (which the agent cannot do), job object, environment without secrets, output kept at its beginning and end. Time limit: 600 s by default, 1 to 1800. No question is asked: the user chose the command and clicked.
- **Folder**: that of the session, its copy if it has one (where ignored files such as `node_modules` are missing).
- **Result**: success (exit code 0), failure with its exit code, time limit or stop, the duration, and the output for a failure. "Give to the agent" puts the failure in the message being written, with the end of the output (8,000 characters at most); the user reads it and sends it, or not. The text goes in a code block longer than any run of backticks of the output. Journal: `project.check_set`, `check.ran`.
- **One check at a time per session**, and not while its agent answers. Clicking again after the interface was reloaded stops the check it no longer shows, then starts a new one. Deleting the session, or removing the project, stops it and waits for its end before deleting the copy.

### Until it passes

`loops.rs`, `commands/loops.rs`, `UntilPasses.tsx`. After each answer of a session, Kryn runs the check of the project in the folder of the session, plays tests of its page, or both, and sends the first failure to the agent as a message of the user.

- **Start**: the user agrees in a form that says what runs and what is sent. With a message written, it leaves first; without one, the check runs at once. Refused in a session that can only read, and in one at work for a duel or a plan. The command and the tests are those of the project at that time: a later change does not count.
- **Failure**: the last 8,000 characters of the output go to the provider of the session without being read first, as the agent that answered last. The rules of the session do not change: at "ask", each change still waits for the user.
- **Tests of the page** (`page_tests::play_in`): played after the command, in their order, without a model. The interface opens the preview if it is closed, as only it can place the page; the loop waits if another test is being played. The agent gets the address (without what follows `?`), the steps (not what was typed in a password field), where it stopped and why, and the text the page shows there (`shown`: 3,000 characters at most, those lines first that share a word with what is missing; nothing typed in a field, and only on the sites of the test): without it a model guesses, and it cannot see that state again by reloading. That text does not count when two failures are compared. What the page wrote is told apart. The loop ends, without a message to the agent, when the code is not the cause: the preview was closed, the page shows what is expected before the first step, or it does not load before any fix; a page that still does not load after fixes is not given to the next model of the relay. A server that takes long to build again shows the old page, so a wrong failure: Kryn does not know when it is ready. A project shown instead of this one closes its preview, so ends the loop. A session with its own copy is told that the page must be served from it: Kryn cannot know.
- **End**: the check passes; the fixes allowed are used (5 by default, 20 at most); the same failure comes three times in a row (lines in any order, without durations, hours, addresses and numbers of threads); the user stops the loop or the answer, even when it has just ended; an answer or the check could not run. An answer cut at the limit of tokens, or because the model repeated itself, is checked all the same.
- **Relay**: up to three models, chosen in the form, take over one after the other. The next one starts when the one at work gets the same failure three times in a row or has used its fixes; it has as many of its own, and the failure it finds counts as its first. A model that could not start, or whose answer failed, ends the loop: the relay is not a spare server. The session keeps its model: `run_turn` gets another one for that answer only (`sessions::with_model`), with the agent, tools and level unchanged. The whole conversation goes to the provider of the next model; as for an agent chosen for one message, an answer that may quote a secret file allowed for another server is withheld, in both directions (`messages.relayed` marks those of the relay), and room made for a smaller context removes nothing from the session. That room is only made from the second request to a model on: a first one too long for it fails, or is cut by its server. Refused at the start: a provider turned off, a model given twice, a model not known to use tools. A server that did not say so within 3 seconds is asked again when the turn of its model comes, and the loop ends there if it has none.
- **A message of the user meanwhile** is answered as usual, by the model of the session, and its end is checked. Starting again from a message, regenerating, a task of a plan or a duel in this session end the loop; a summary is refused meanwhile. Each check has a number: what an older one says does not count.
- **Tests changed**: paths that look like tests, or that choose them (`package.json`, `conftest.py`...), among the files changed by the agent and those it asked since the start. A change made by a command is only seen when Kryn kept the files of that command. A script named by the command counts too. Tests written inside a source file (as in Rust) are not told apart. It is a warning, not a barrier.
- Kept in memory: after a restart nothing goes on, and the messages are those of an ordinary session. One notification at the end, not one for each answer.

### Commits

- `git_commit` is *Critical*: refused in a read-only session, asked every time otherwise, never "for the session". The question shows the branch, the message and the files; a click on a file shows its changes.
- If a file or the branch changes between the question and the answer, nothing is committed.
- `git_diff` only accepts a path that git lists as changed. The changes of a secret file are asked for like its reading, and links to a folder outside the project are refused.
- The message of a hook that refused a commit is not sent to another model server.

### Secret files

- Recognised **by their name** (`sensitive::is_sensitive`, on the real path): `.env*` and `*.env` (except `.env.example`, `.sample`, `.template`, `.dist`), `.envrc`, keys and certificates (`*.pem`, `*.key`, `id_rsa*`…), credential files (`.npmrc`, `credentials*.json`, `secrets*.yaml`, `.docker/config.json`…), `*.tfvars`, `*.tfstate`, their copies (`.bak`, `~`…), and all the content of `.git`, `.ssh` and `.gnupg`.
- `read_file` on such a file needs the agreement of the user, whatever the permission level. Choices: names only, once, this file for the session, refuse.
- **Names only** (`mask_env`, `.env` files only): the model gets `DB_PASSWORD=<masked>`. Comments, multi-line values and lines not recognised are masked too. A hash was rejected: it tells the model nothing, and that of a short secret can be found by brute force.
- **For the session**: remembered in `tool_calls` (same session, tool, real path and server), so still valid after a restart.
- **Agreement bound to the server** (`destination`): if the session moves to another server, the question is asked again and the content already read is replaced by "Not available" in the history sent.
- The waiting (`Confirmations`) is in memory, without a time limit. "Stop", deleting the session or removing the project cancels it; after a restart the call is `interrupted`. Meanwhile the session stays `running` with `awaiting: true` (computed), shown in the list, the header and the Dashboard.

### How it works

- **Loop** (`sessions::run_turn`): each answer of the model is a message; its tool calls run in order, their results are added to the context, and the model is called again. After 25 answers with calls (`MAX_ROUNDS`), or the number chosen in Settings (`models.maxRounds`, 200 at most, read when the message is sent), the turn ends in error. At most 20 calls run per answer (`MAX_CALLS`).
- **Models concerned**: tools are only offered if the server declares the model able to use them (Ollama `/api/show` → `capabilities`; LM Studio `/api/v1/models` → `trained_for_tool_use`; OpenRouter `/models` → `supported_parameters`), or if the user decided so for this model (`tools` in its parameters, which prevails: DeepInfra and others declare nothing). Otherwise the session is a plain chat, and the interface says so.
- **Three steps per call** (`tool_calls::run`): `tools::prepare` (known tool, arguments of the right type, valid paths) → `permissions::decide` → `Action::execute` on a blocking thread. An invalid call is never repaired: the error is shown and sent to the model.
- **`decide(level, policy, risk, target)`** is a pure function, tested on all combinations. Writing in `.git`, `.kryn` or a folder of Git hooks kept among the files (`.husky`, `.githooks`, `core.hooksPath`), or in the settings of editors, of other agents and of cargo (`.vscode`, `.vs`, `.idea`, `.zed`, `.cursor`, `.claude`, `.codex`, `.gemini`, `.mcp.json`, `.cargo`), is raised to *Critical*: they hold programs run by git, an editor, another agent or cargo, and the permissions of the project.
- **Level per session**: *ReadOnly* (write tools not offered, and refused), *Confirm* (default) or *Edits*: ordinary files are written without asking, all the rest is asked as in *Confirm*, in the project folder too. It is read at each call, so the user can go from *Confirm* to *Edits* and back while the agent works ("Accept all edits" in the question about a change). A command allowed for the session may then run code just written. *Autonomous* is refused outside a session with its own copy (see "Copies of the project"). Neither *Edits* nor *Autonomous* can be the starting level of an agent.
- **Undoing a change** (`tool_calls::undo`): the file goes back to the version before (deleted if the change had created it), only when no answer is in progress in the project, if it still holds exactly what was written and no later change of this file remains. The call keeps its result and gets `undone_at`; the model is told by a note at the beginning of the next message of the user, where it happened. The file is restored before this is stored: after a crash in between, undoing again only records it.
- **Paths** (`paths::resolve_existing`): relative to the root, or absolute inside the project. For a project on a network share, a whole path on the same share (same name of the server) is absolute too. Refused before any disk access: any other network path, `\\?\`, `\\.\`, paths relative to a drive (`C:x`, `\x`), streams (`a:b`), reserved names (`CON`, `nul.txt`…), final dot or space, forbidden characters. Windows then resolves the path (`..`, links, junctions, short names) and the result must be under the root. An outside path is refused without reading the disk, so as not to reveal whether a file exists outside the project.
- **Folders outside the project** (`folders.rs`, `paths::Reach`): the user adds them in Projects, on this computer or a network share. The tools for files (`list_dir`, `read_file`, `search_code`, `edit_file`, `write_file`, `move_file`, `delete_file`) reach them by their whole path, with the same checks; the system prompt lists them.
  - A path is kept whole (`ProjectPath::rel` is then absolute), so the rules on secret files and protected folders, the diffs and the undo work as in the project. A file of the project reached through a wider folder keeps its usual name, and its rules.
  - Read only at first. With "Allow changes", each change is asked, at every level: Git does not follow these files. When one folder is inside another, the closest decides, once the links are followed.
  - Refused: Windows, the programs, `ProgramData` and `AppData`, whatever is inside or around them (so `C:\` and the folder of the user too), and the administrative shares (`C$`).
  - Undoing needs the folder still in the list, with its changes allowed. A search there only follows the `.gitignore` files from the folder it starts in.
  - Not concerned: commands (their folder stays in the project, but a command that was accepted reads and writes anywhere), Git tools, the web preview, MCP servers and Antigravity. A folder on a share that does not answer blocks the call until Windows gives up. Folders of `PATH` or of Git hooks outside the project are not marked as critical there: the question is asked, as for any file.
- **Journal**: each state is written to `tool_calls` before it is shown. An answer and its calls are stored in the same transaction. At startup, unfinished calls become `interrupted`. If a database write fails during a turn, the session ends in `error` instead of staying `running` (at best: if the database answers again).
- **History**: each call is sent back to the server with a result, even refused, cancelled or interrupted (servers refuse a call without a result). If the model chosen next has no tools, past calls are told to it as text (`<past_tool_call>`).
- **Protocols**: Ollama sends each call whole (`message.tool_calls`, result as `role: tool` + `tool_name`); OpenAI-compatible sends the arguments in pieces marked by `index` (result as `role: tool` + `tool_call_id`). OpenAI, Anthropic and Google have their own blocks for calls and results.
- **Answers given back as they were**: the three of them sign or encrypt the reasoning and expect it unchanged with the calls. The answer is kept as the API wrote it (`reasoning_details`) and only goes back to the same address, the same API and the same model. For any other, it is written again from its text and its calls, without the reasoning and with new call ids (some servers use the same ones again). The same goes for an answer with calls when the model gets no tool any more.
- **Prompt injection**: the system prompt asks to treat results as data. This is a mitigation; the barrier is `decide`, which does not depend on the text of the model.

## Copies of the project

`git/worktree.rs`: a session can be created with its own copy of the project, a Git worktree.

- **Place**: `<top of the repository>\.kryn-wt\s<session>`, on the branch `agent/s<session>` made from the last commit. `.kryn-wt` holds a `.gitignore` with `*`, so the project does not see it; it goes away with the last copy. Short names and `core.longpaths` for the long paths of Windows.
- **Not in the copy**: what is not committed and what Git ignores (installed packages, build results, `.env`). The interface and the system prompt say so.
- **`sessions::folder`** gives the folder a session works in: tools, commands, undo, diffs, Git screen. The project instructions are still read in the project folder. If the copy was deleted by hand, the session says so and never falls back on the project folder.
- **Autonomous**: ordinary files are written without asking. Commands are asked, except those of the list of the project (`allowed_commands`, compared whole: program and arguments, only at the root of the project), filled by "Always allow in this project" and emptied in Projects. Secret files, protected folders, critical commands and commits are always asked.
- **A copy isolates changes, not processes**: an allowed command may run code the agent has just written, with the rights of the user. The question about a command says it.
- **Creation** is stored before it starts: if Kryn stops in the middle, the next start deletes the unfinished copy and its empty session.
- **Deletion** with the session: files in no commit (changed, ignored by Git, submodules) need an explicit agreement; commits on no branch, or a copy locked by the user, block it; the branch is kept if no other branch has its commits. If the repository of the project cannot be read, or git answers for another one, only the session is deleted and the files stay. The folder is renamed before being deleted: if a program uses it, nothing is lost. A project whose sessions have copies cannot be removed from the list.
- **Preparation of the copies** (`projects.setup_command`, set in Projects): one program and its arguments without a shell (as the check), for example `npm install`, as a copy holds only what Git tracks.
  - A session the user creates with its own copy: Kryn opens a terminal of the user in that copy (`terminal_open` with the session) and types the command in it. The user sees it and can stop it; it uses the environment of the terminals, not `.kryn/project.toml`. The agent may start before it has ended. Those terminals are not opened again at the next start, as the copy may be gone.
  - A task of a plan (`Launch.setup`, only for a new copy): `checks::prepare_copy` runs it first, apart, like a check (environment of `.kryn/project.toml`, 30 minutes at most), while the other tasks start. Stopping the plan or deleting the session stops it. The message of the task is sent only if it succeeded and the plan still goes on (`plans::may_send`, under the lock of the plans); otherwise the task ends in error with the end of the output, and resuming the plan starts it again in a new copy. While it runs, the task shows as running with an empty session.
- **Copies without a session** (`sessions::leftovers`): the worktrees that git knows in `.kryn-wt` of the repository of a listed project, and that no session of this database uses (another installation or data folder of Kryn, a database started again). Shown in Projects only when there are some; each one is deleted on request with the same rules as above (`worktree::remove`), after the list is read again. Kryn cannot tell whether another installation still uses one: the screen says so.
- **Merging the work** (`git/merge.rs`), from a plan or from the details of a session:
  - the work of each copy is the commit made by `git/snapshot.rs`, with the name of the user ("Kryn" if Git does not know it). Several works are put together first;
  - the preview is computed with `git merge-tree`, without writing in any folder: branch, files and lines after the merge, conflicts, and files of the project that the merge would replace (changed, marked `assume-unchanged`, or present without Git following them: `git merge` replaces an ignored file without a word);
  - a conflict or a file in the way stops everything: nothing is started, and for a conflict the command to run in a terminal is shown;
  - once the user agrees, everything is computed again; if the branch, its last commit or the work is no longer what was shown, the merge is refused. Kryn then makes the merge commit itself, with exactly the files shown (`commit-tree`, signed if `commit.gpgsign` asks for it), and the branch moves to it (`git merge --ff-only`). An ordinary `git merge` is not used: if it fails because a program holds a file, it puts the whole project back to its last commit, changes of the user included, and its settings may choose a strategy that drops the work;
  - the hooks `pre-merge-commit` and `commit-msg` run before any file changes: they see the project as it is before the merge. If one refuses, nothing happened;
  - if the move fails in the middle, the files already replaced are put back, and only them;
  - the copies then go on from their merged work (`git reset --mixed`, no file changes): later work can be merged too, and deleting them loses nothing;
  - refused while one of these sessions answers, on no branch, during another merge (in the project or the copy), if a submodule changes, or if two files only differ by the case of their name. Nothing is pushed. Journal: `git.merged`.

## Terminals

`terminal.rs`: one Windows pseudo console (ConPTY) per tab, with PowerShell 7 (`pwsh.exe` in `PATH`), otherwise the PowerShell of Windows, or the shell chosen by the user.

- **Separate from the agent**: no tool reads or writes in them. They have the rights and the whole environment of the user, secret variables included, like any terminal.
- **Shells**: the arrow next to "+" lists the installed ones (PowerShell 7, Windows PowerShell, cmd, Git Bash). The one chosen is kept for the next terminals; if it is no longer installed at the next start, "+" opens PowerShell again. A tab whose own shell is missing says so, and never starts another one. The command that prepares a copy is always typed in the default shell. Git Bash is `bin\bash.exe` of the Git whose `git.exe` is in `PATH`, otherwise of `%ProgramFiles%\Git` or `%LocalAppData%\Programs\Git`: never the `bash.exe` of `PATH`, which may be the one of WSL. The relative folders of `PATH` are ignored, as they depend on the current folder.
- **Folder**: that of the current project, otherwise that of the user. The interface gives the id of a project, not a path.
- **End**: `exit` closes the tab; another exit code keeps it, to read the last messages (in cmd and Git Bash, `exit` alone gives the code of the last command). Closing the tab, reloading the interface, closing Kryn or a crash of it ends the shell and the programs of its console.
- **Programs with their own window** (Electron, an application being developed) are not reached by the end of a console. All that a terminal starts is in a job object, which only gives the list: when the terminal is closed while its shell or its command runs, those whose file is in the folder of the project (or of the copy) are ended too, without a question. The others stay, on purpose: the browser that `vite --open` started, or an editor. Nothing is ended this way when the shell or the command ended by itself, nor in a folder that also holds the programs of the user (their own folder, `Program Files`, a whole disk). The programs of the console have 5 s to end first, 2 s when Kryn itself is closed; after a crash or when an update is installed, these programs stay.
- **After a restart** of Kryn, the tabs come back in order, each with a new process of its shell in the folder of its project. A shell only starts when its tab is displayed, and does not take the keyboard at startup. What a terminal displayed is not stored, as it may hold secrets: neither the text, nor the programs, nor the folder reached with `cd` come back. A tab whose project was removed does not come back.
- **Long outputs**: reading stops at 256 KB not displayed yet (`terminal_seen` tells what was). The program then waits, memory does not grow, and Ctrl+C acts at once.
- **Ctrl+C**: Windows passes "ignore Ctrl+C" from a program to those it starts. This state is removed before starting a shell, otherwise nothing could be stopped when Kryn was itself started by such a program.
- **Search**: Ctrl+Shift+F in the terminal, or the magnifier of the panel. It ignores the case, starts from the end and goes up (Enter), or down (Shift+Enter). The text searched is not stored. The matches are "decorations" of xterm.js, a proposed API: `allowProposedApi` is on for them. The add-on stops at a number of matches counted from the top (`highlightLimit`), beyond which it gives neither the total nor the place of the current one: "1000+" is shown, and only the first 1,001 are highlighted, with the current one. It counts again 200 ms after the last output: during a longer output "…" takes the place of the number. The current match is also selected (it is what the add-on does): Ctrl+C still goes to the program, unless the user selected something with the mouse.
- **Copy and paste**: Ctrl+C copies if text is selected, otherwise it goes to the program; Ctrl+V pastes. A shell runs each line it receives: several lines are shown first, and pasted after a yes. One line copied with its end is pasted without it, so that Enter is left to the user. It is the same in Bash and in editors: they ask to be told what is pasted ("bracketed paste"), but the console of Windows 10 does not pass it on (tried with Git Bash, which ran the first line).
- **Addresses**: Ctrl+click opens in the browser an http(s) address displayed (`@xterm/addon-web-links`), also when it goes on over the edge of the terminal, or hidden behind a text (OSC 8). The tooltip shows the whole address. Without Ctrl nothing opens: xterm.js also activates a link at the end of a selection, and with any button of the mouse. It also keeps the links of the line under the mouse when another text is displayed there, and would open an address no longer shown: `links.ts` has the line read again after each display.
- **Commands of the project** (`run_commands.rs`): the Play button of the top bar lists those the user wrote in Projects, then those found in the folder: scripts of `package.json` (with the package manager of its lock file), `cargo run`, `go run .`, `python manage.py runserver`. Kryn never launches one by itself, at startup either.
  - One program and its arguments, without a shell, searched like the programs of the agent (never in the folder of the project unless its path is written). A `.cmd` or `.bat` such as `npm` goes through `cmd.exe`: what it would read as another command (`&`, `|`, `%`… outside quotes) is refused. `NoDefaultCurrentDirectoryInExePath` is set as for the agent: a `node.cmd` of the project does not run in place of the real one. A script that counts on the current folder must say so (`.\server.bat`, not `server.bat`). As no shell stays behind, the end and its exit code are known; the tab stays to show them.
  - The names of the scripts come from the project, maybe cloned: those that `cmd.exe` could read otherwise (`&`, `%`…) are not proposed, and what a script does is shown beside its name (300 characters). A `package.json` or `Cargo.toml` over 1 MB is ignored.
  - The environment is that of the user with the one of `.kryn/project.toml` if it is approved; otherwise the menu says that it will not be applied.
  - A command already running is only shown; ended, it starts again in its tab. When the session on screen works in a copy, the command runs in that copy, unless the box is unticked. Closing the tab stops it. These tabs do not come back after a restart.
  - `address.ts` reads the output until the first http(s) address of this computer (`localhost`, `127.0.0.1`, `[::1]`, or `0.0.0.0` and `[::]`, read as `localhost`), even cut in pieces or coloured. The panel then offers to open it in the web preview: nothing opens without a click. What follows `?` or `#` may be a token (Jupyter): it is opened, but neither displayed on the button nor stored.

## Scheduled tasks

`schedules.rs` (core), `commands/schedules.rs` (application).

- A message, a project, an agent, a model, and a time: once, or on days of the week. Each run is an ordinary session with the name of the task; deleting the task leaves its sessions.
- **The application looks every 15 s**, so a task starts up to 15 s late. Nothing is registered in Windows: Kryn has to be open, and does not wake the computer nor keep it awake.
- **Late by more than 10 minutes** (Kryn closed, computer asleep): missed. It is offered (notification, dot in the sidebar, "Launch" in the screen), never started by itself. Only the last missed time is kept.
- The day and the hour are kept in local time and the next time is computed again after each run, by SQLite: 9:00 stays 9:00 when the clocks change. The time zone changed while Kryn runs counts from the run after.
- **At most once**: the next time is stored before the launch, so a crash or an error does not start a task again.
- Not started while its previous run works or waits for the user: runs and their cost would pile up.
- **Same permissions as any session**: those of the agent when the task starts. An action to confirm waits for the user, with a notification. If the agent was deleted, the task fails: the assistant does not take its place, with other rights.
- What prevents a start is kept with the task and notified; the empty session is deleted.

## Updates

`src-tauri/src/commands/updates.rs`, with the official updater plugin of Tauri, used from Rust only: the WebView has no permission on it.

- Kryn reads `latest.json` in the last GitHub release: at startup, once a day, and on a click in **Settings**. The request holds no information on the user or the projects, not even the version of Kryn. A failure of the automatic check is not shown.
- Nothing is downloaded or installed without a click. The installer is refused while a session or a check of the project works, before and after the download.
- The installer is checked with the public key of `tauri.conf.json` (`plugins.updater.pubkey`). The signature also holds the version (`requireSignedVersion`): an old installer cannot be passed off as a new one. Release builds only accept `https`.
- Without a public key, the build says that it does not look for updates.

### Releases

The private key is made once, by the owner of the repository, in their own terminal. It never goes in the repository:

```powershell
npx tauri signer generate -w "$HOME\.tauri\kryn.key"
```

The content of `kryn.key.pub` goes in `plugins.updater.pubkey`. If the private key or its password is lost, the installed copies refuse every later version: they must be installed again by hand.

For each release: change the version in `Cargo.toml`, `package.json` and `src-tauri/tauri.conf.json` (and their lock files), write `docs/release-notes.md` again for this version, close Kryn, then:

```powershell
node scripts/release.mjs --notes docs/release-notes.md
```

It asks for the password, builds, signs, and writes `latest.json` next to the installer. It publishes nothing: both files are uploaded by hand in a GitHub release named `v<version>`, not marked as a pre-release.

## Search in the conversations

`search.rs` (core), `SearchDialog.tsx` and `found.ts` (`src/features/sessions`). `Ctrl+K`, or the magnifying glass of the top bar.

- Titles and messages of every project and of the conversations without one, archived sessions and the agents asked included. Not the reasoning, the tools, the attached files, the side questions, nor the messages left by "start again from here".
- All the words in the same title or message, without case or accents; an exact phrase between quotes. Titles first, then the most recent messages: 50 sessions, 3 excerpts each.
- **No index**: the messages are read, the most recent first, in groups of 200 between which the database is free. An index (FTS5) would keep a second copy of every message, to follow at each change and deletion. Measured: 50,000 messages (105 MB) in 0.36 s in a release build. A new search ends the one before.
- A result opens the project and the session, at the first word found of the message, highlighted for 6 s (CSS highlights: the text is not changed). One in the conversation of an agent asked leads to the message that asked it.

## Web preview

`commands/preview.rs` shows a page over a part of the window. Kryn starts no server by itself: the user does, in a terminal or with a command of the project (see "Terminals").

- **A view of `wry`, not of Tauri** (`WebViewBuilder::build_as_child`). An `iframe` would not let the user choose an element of a page of another origin. A second view of Tauri needs its `unstable` feature, and gets the bridge to the commands. Made with `wry` directly, the view has neither the bridge nor a message handler, whatever its address, that of Kryn included. `wry` must stay the version used by Tauri: `Cargo.lock` holds only one.
- It shares the WebView2 environment of the window, with a private profile. Only http and https are opened, links included; a new window opens in the same place; downloads are refused.
- **The page is always drawn above the interface.** The panel measures its place and sends it when it changes, and hides the page while a dialog is open (an element with a height, child of `body`). The calls are sent one at a time, in order.
- **Choosing an element**: `preview_pick.js` runs in the page, frames what is under the mouse, and keeps the click from the page. Kryn asks for the answer every 200 ms. The answer comes from the page and can be anything: 64 KB at most, then `readElement` keeps short texts only, and `elementMessage` puts them in a block that they cannot close, said to be information and not instructions. It goes to the message box, and the user sends it.
- **Capture and console errors** (`commands/preview_watch.rs`) come from the developer tools protocol of WebView2 (`Page.captureScreenshot`, `Runtime` and `Log` events): nothing is added to the page until the user asks for the errors. `webview2-com` is the version used by `wry`.
  - Errors: `console.error`, failed `console.assert`, uncaught exceptions and rejections, and what the browser says itself (file not found, request refused). Warnings are left out, and a missing `favicon.ico` too. The first 20 different ones are kept, 1500 characters each. They are forgotten when another page is loaded, and when Vite, webpack or Next.js say in the console that the code was replaced (those of the last 2 seconds stay: they may come from the new code).
  - Frames of another site have their own process: `Target.setAutoAttach` gives a session for each, asked for the same events.
  - Source files: `preview_sources.js` runs in the page (or the frame) when the user gives the errors. It reads the source maps with the rights of the page, from its own site only, and leaves the places it cannot translate.
  - Capture: PNG of the visible part, or JPEG above the 5 MB of an attachment. It is a file, because an attachment is read again when the message is sent. `data.db` keeps it from then on, and the file is written again if its message is started again.
  - Both go to the message box like the element, in the same kind of block. The capture waits for the end of an answer: a message written during one leaves without its attachments.
- **An agent looks at the page**: tool `web_preview(reload?, image?)` (core `web_preview.rs`, which only knows the trait `WebPage`; `commands/preview.rs` implements it and gives it to `Servers` at startup). One tool and not three: each one is sent with every request.
  - It gives the address, the title, the errors of the console and the capture, said to be written by the page. The image is kept and sent like that of an MCP server. Acting is another tool, below.
  - Offered while a page of the project of the session is open, looked at when each message is sent: opening or closing the page changes the tools, so the cache of the provider starts again.
  - Read risk, always asked, at every level (`Target::Page`): once, or for the session, for one site (scheme, host and port) and one model server. The site is checked again just before and just after looking: a page that went elsewhere gives nothing. Another model server does not get the result later.
  - Hidden page (dialog above, window minimized): WebView2 gives no image, the agent is told so and gets the rest. A server that does not answer is told as such (the browser shows its own page, `chrome-error:`).
  - In a copy of the project, the agent is told that the page may show the project itself.
- **An agent acts in the page**: tool `web_preview_act(action, element?, value?)`, `action` being `click`, `fill`, `press` (Enter, Escape, arrows), `scroll`, `accept` or `dismiss`. It cannot open an address by itself, only follow the links of the page. Apart from `web_preview`, to be ticked and agreed to apart.
  - `web_preview_act.js` runs in the page. It lists the text and the elements that can be used, each with a number, from the top of what is seen, 8,000 characters at most; `web_preview` gives this list too, to an agent that has this tool: an agreement for the session given before this version covers it. A number is never used twice, even by two pages. The value of a password field is not given.
  - Execute risk, always asked, at every level but read-only, where it is refused (`Target::PageAct`): once, or for every action on a site (scheme, host, port) for the session, with one model server. The user is shown the action, the element as the page describes it with the text around it, and the text. A key without an element goes to the active one, which is shown. The site and this description are checked again in the page just before the action. Before the agreement, nothing that the page writes goes to the model. Filling a field is asked each time once the conversation holds a secret file.
  - **The events are made in the page, not by the browser** (`Input.dispatchMouseEvent`): measured, those of the browser take the keyboard, and what the user was writing in Kryn would go to the page. In return the page can tell them from real ones (`isTrusted`), and what the browser only does for a real click is not done (window to choose a file, some new windows, copy).
  - The element under the middle of the target must be the target: one that is covered or disabled is refused, with what covers it. A button in the middle of a card is not clicked in its place.
  - An action the page did not begin within 1.5 s (stuck page) is not done later.
  - **Dialogs** (`alert`, `confirm`, `prompt`, leaving the page): the browser shows them as usual and the page is stuck until the answer. `Page.javascriptDialogOpening` tells Kryn, which gives the agent the question instead of the elements. The user answers it in the page, or the agent does with `accept` or `dismiss`, asked like a click and for the site that asks (`Page.handleJavaScriptDialog`). Each dialog has a number, which the agent gives with its answer and Kryn checks again just before sending it: an answer is not for the next dialog.
  - Kryn remembers which document gave which numbers, and only asks that one: a frame cannot answer for the element of another.
  - **Frames**: the script runs in each one, in its own document (`uniqueContextId`, also for those that have their own process). Those of the site of the page are listed after it, with their elements. One of another site is only named: `web_preview(frames_of)` shows it once the user agrees for that site, and an action in it is asked for that site, without giving anything of the page around it. The site is the one the browser gives, not the one the frame says. Before an action, each page around must show the frame, not covered. An isolated blank frame, or one in a shadow DOM, is not read. The capture and the errors of the console are those of the whole page, its frames included: the question of `web_preview` says so.
  - **Files**: `fill` on a file field takes the path of a file of the project, or of the copy of the session (`DOM.setFileInputFiles`, no window to choose). Asked each time, never for the session. A file that probably holds secrets is refused. It is checked again after the question. A hidden file field is listed, as its button only opens a window for a real click.
  - After the action, the page is given again (address, title, errors, list), without an image. If it led to another site, nothing of it is given.
  - Tried with a local model (Bonsai 27B in LM Studio, 16k of context): it filled a small form, saw a wrong total, corrected the code, loaded the page again and checked, in 74 s. A first try stopped before the last check, its reasoning cut by a limit of 3,000 tokens. On another page it gave a file, sent a form in a frame and confirmed a deletion; one try out of four stopped halfway without a known reason.
  - Limits: arrows only reach the scripts of the page (no effect on a native list or slider); a file cannot be dropped on a page without a file field; an element without a role, `onclick` or hand pointer is not seen as one that can be used.
- **Tests of the page** (`page_tests.rs`, `web_preview/replay.rs`, `PageTests.tsx`): what an agent did in the page, kept by the user and played again without a model.
  - The steps come from the calls of the session that were done, since the page was last loaded again by the agent. Each call keeps for this the address of the page, and the site of the page when it is in a frame (`tool_calls.target`): calls of older versions cannot be kept.
  - The user removes the useless steps and gives the texts that the page must show at the end; the lines that are new since the first step are proposed. A text is looked for in one line of the page or of its frames, never inside a longer number or word ("3" is not in "13" nor "3.5"), nor in what nobody sees (`opacity: 0`, closed `details`, text for screen readers).
  - Playing loads the address again, then finds each element by its whole description, with the text around it. Two candidates, none, the same name with another text around it (another row, maybe), another question than the one answered, another site: it stops and says at which step. It waits up to 5 s for an element or a text, and for the page that replaces the one shown (`WebPage::leaving`). An action is never done twice: if the page does not say whether it was done, the test stops.
  - Each step keeps the address of the page before it. When it is not that of the step before, the page must have changed its address again, whatever the new one: a page that leaves by itself a moment after a click is waited for.
  - It does not pass for nothing: if all the texts expected are there when the page is loaded, or when it shows the element of the first step, it stops. An element that only its rank tells from the others, or without a name nor a text around it, cannot be kept.
  - **Clean page** (`page_tests.fresh`): the page is loaded, what the browser keeps for the sites of the test is erased (`Storage.clearDataForOrigin` and `sessionStorage`), then it is loaded again. Off by default, as it also signs out. The page still runs while it is erased, and may write again before it is left; cookies are those of the host, whatever the port.
  - While a test is played, the tools of the agents are refused in the page.
  - The click on "Play" is the agreement: the steps are those the user kept, for the sites they had agreed to. A file that probably holds secrets is still refused.
  - Limits: what the server of the page keeps is not put back as it was: a test that adds a line to a database adds one more each time. A text that changes around an element (a date, a counter) stops the test. A step only waits for its own element, not for the effect of the one before: a page that changes later without changing its address may still be the old one for the next step. A text expected that comes back from the last play after the first element is not seen as already there. A button without a name is told by the text around it only: another icon put in its place is taken for it. What the user does in the page meanwhile is not prevented. What was typed is stored as it is, passwords included; the interface hides them. A test played by the user takes its files from the project folder, not from the copy of a session.
- With the preview open, the inspector of the sessions leaves when the three columns no longer fit.

## Monitoring and logs

- **Load** (`system.rs`): `sysinfo` for the processor and the memory. Graphics cards: their list from DXGI, their use from the performance counters of Windows ("GPU Engine", "GPU Adapter Memory"), which do not depend on the maker. The use of a card is that of its busiest engine, as in the Task Manager. Checked on an RX 7700 XT with a model of Ollama: 13% at rest, 80% during an answer, memory up by 1.1 GB then back. One measure takes 1 to 2 ms.
- **Use of the models and log** (`activity.rs`): read from `messages`, `tool_calls` and `events`; the use also counts `side_answers`. Nothing is stored twice, and what was done before this step is there too. Only the failure of an MCP server was added to the journal (`mcp.failed`), with its name and not its error, which the server may have written.
- The figures are those of the servers. One that is not given is shown as "—", never as zero. The speed is all the tokens divided by all the time spent writing them.

## Tests

`npm run check` = TypeScript check + `vitest run` + `cargo clippy -D warnings` + `cargo test`.

Frontend tests (vitest, 292): whole paths pasted; summary that the requests start from, size after it, when one is proposed; messages drawn in a long conversation (the end, older ones, after a restart from a message); customization (order, new screens, unknown names, width of the blocks, place of the terminal); messages not sent (found again, not read at startup, written while the user types and in order, sent, refused, given back to a session that is not shown); texts not saved (what is typed during a save, failed save, deleted session, file or folder renamed or deleted, file opened from another screen), indentation found in a text; context used (loaded, unloaded or remote model, nothing counted, beginning left out, failed answer); entries of the log, older ones kept, digits of a French keyboard, curve cut where nothing was measured; plans (state, changes of a draft, blocked tasks, removal of a task, files changed by several tasks, work that comes with another); calls sent in order, one at a time; keys typed while a terminal starts, shell of each terminal kept after a restart, several lines pasted, search in a terminal (with the real xterm.js and add-on, without a page: order, number beyond the limit and during an output, closing), Ctrl+C with a match selected, addresses opened with Ctrl+click only, links read again once another text is displayed; commands shown with their arguments clearly separated, exit code; translations (see "Languages", no key twice in a file); messages written while the agent works, once stored; what stays on the disk when a conversation starts again; summary of tool arguments; parameter form (empty fields, decimal comma, integers, `num_ctx` for Ollama only, round trip); durations; settings cache (loading by prefix, grouped writes, immediate sending, deletion of a pending write, errors reported); output of a check given to the agent and its message; event labels, relative time, git summary, sizes and contexts; application of deltas (UTF-16 positions, gap detected, input not modified).

Tests of the shell (`src-tauri`, 10): errors of the web preview and their places in the source files, addresses the preview accepts, files attached, images kept for a day or for a message not sent.

Core tests (449, and four to run by hand: the load of the computer next to the Task Manager, `cargo test -p kryn-core watch -- --ignored --nocapture`, the speed of the search, and the question of Windows about a file too large for the Recycle Bin, `cargo test -p kryn-core recycle -- --ignored`):
- use of the models (missing figures, speed, period) and log (order, pages, filters, failed commands); load of the computer, busiest engine of each graphics card;
- pages of the web (local server): refused addresses, name that leads to this computer, redirections, other site, text kept and left out, encodings, parts, too large, not a text, page made to block, stop; agreement for a page or its site, asked again after a secret;
- search of the web (local server): what is sent, results on their own lines, unusable ones skipped, limit reached, refusals and unreadable answers, stop; given only where it was chosen, one agreement for the session, asked each time beside a secret. One test, not run by default, asks the real service;
- limit of answers at the same time: order, change of the limit while waiting, stop in the queue, a session that waits for the user lets the others answer;
- migrations: empty database, idempotence and increment, rollback of a failure, refusal of a future version;
- opening: two separate files, pragmas, reopening; settings and events;
- backup: what it holds, bad, newer and older files, databases that do not open or are in use, restoration interrupted at each step, databases saved before an update, kept ones, failure; daily one: once a day, only the oldest of this computer deleted, folder not found or changed, left as it is by a restoration;
- projects: adding, duplicate (case ignored), missing folder or file refused, order, removal without touching the disk, journal;
- Files screen: order, ignored and secret files marked, beginning of a large file, not UTF-8, binary, paths outside refused; writing refused over another version, a deleted, read-only or too large file, line endings and byte order mark kept; creation and renaming that never replace, case alone, names refused by Windows, `.git` and the copies left alone; deletion of a link and not of its target, of a file and a folder found again in the Recycle Bin (then taken out of it), a file in use;
- git: porcelain v2 format, folder outside a repository, real repository, folder in a parent repository, no lock on the index, no command run from the configuration of a trapped folder;
- Git screen: every kind of change, sub-folder of a repository, diffs (hunks, binary, encodings, lines that look like headers, size limit), history, traps in the configuration, commit of the chosen files only, of chosen blocks (stale block refused), refusal by a hook, missing identity, merge, merge in conflict (mine, theirs, corrected, deleted on one side, finish, cancel), branches;
- Git tools: paths, secret files, content changed after the question, commit asked every time;
- GitHub (with a program that stands for `gh`, compiled by the tests: GitHub is never reached): addresses of the remotes, lists, checks, comments in order, patches (names with spaces or accents, renames, binary files), creation (branch not sent, changed since it was shown, already open, from a fork, values that look like options), errors, size limit;
- copies of a project (real repositories): creation, nothing seen from the project, deletion refused or accepted, commits kept, file in use, ignored files, branch shown in the project, copy locked, moved, unfinished or deleted by hand, repository gone, sub-folder of a repository; Autonomous session: what is asked and what is not, undo in the copy;
- duels (real repositories): same commit for all, local models in turn, check, stop, retry, restart, deleted session;
- plans (real repositories): proposal checked and replaced, loops, order, work of several tasks merged, task continued after others started from it, conflict, failure, retry and mark as done, secret files, answers kept from another server, stop, restart, provider replaced;
- merge of the copies (real repositories): work of each one, preview without any change, merge that brings exactly what was shown, strategies of the configuration ignored, work that goes on after a merge, failure in the middle with a file in use, refusals (conflict, file changed, new, ignored or hidden in the project, hook, submodule, names that differ by their case, no branch, merge in progress, anything changed since the preview);
- providers: addresses normalised and refused, creation, update, turned off, deletion, unique name, key reference never serialized;
- vault: nothing readable in the file, value bound to its server, changed file or lost key never replaced, accesses at the same time, key moved and interrupted move (real Credential Manager, entries deleted), Credential Manager out of order, for a moment or for good, keys from before the vault;
- HTTP clients against a simulated server (`wiremock`) with real answers: Ollama, OpenAI-compatible, LM Studio, OpenRouter, DeepInfra, key sent, 401 explained, answer that is not JSON, unreachable server;
- OpenAI, Anthropic and Google against a simulated server, with answers written from their documentation: models, request body, streams, calls, reasoning given back to the same model only, refusals, errors, key not sent to another server after a redirection;
- streaming chat: real recorded streams (Ollama NDJSON, LM Studio SSE) cut byte by byte, CRLF, reasoning, errors in the stream, cut stream, HTTP error, stop in less than 3 s, request body;
- messages not sent: one by session, deleted with it, kept out of the conversation, the search and the exports, held by a backup;
- sessions: creation, list, renaming, deletion and cascade; attachments; instructions; context; titles; recovery of interrupted answers; complete turn, provider error, stop, last piece of text before a silence shown and saved;
- agents: presets added once and kept when changed, validation, unique name, provider deleted; sessions keeping their copy, tools refused to the agent, level, system prompt, agent without tools;
- model parameters: ranges, `num_ctx` refused outside Ollama, cascade, names in each API, nothing sent when nothing is set, idle timeout;
- export: Markdown, complete JSON, tool calls, safe file names on Windows;
- documents: text of Word (titles, numbers, notes, headers), Excel (dates, durations, hidden sheets), PowerPoint and PDF files; damaged, empty and too long ones refused;
- paths: inside and outside the project, neighbour folder with the same prefix, UNC (whole paths of a project on a share, another server refused), `\\?\`, streams, reserved names, real junctions;
- permissions: complete table level × risk × target, allowed commands compared whole;
- tools: invalid calls refused with a reason, declared schema matching the implementation, limits, encodings, line endings, regular expressions, junctions;
- agents asked by others: own conversation, only the answer given back, at the same time or in turn, level of the session, another provider, one that was asked asks in turn (depth, number, no circle), stop, deletion;
- check of the project: words of the command, shell refused, kept per project, suggestions from the files, success, failure, stop and missing program (real processes);
- commands (real processes): program found in `PATH` or in the project, trap in the current folder, exit code, time limit, stop, processes left in the background, encodings, bounded output, secret variables, agreement for the session, output kept from another server;
- MCP servers (a real program that speaks the protocol): configuration, values kept out of the database, start, tools, call, error, stop, program that dies or is not a server, tools given to the chosen agents only, or to the assistant if chosen for it (copied at creation, none in read-only, taken away with the server);
- remote MCP servers (local HTTP server of the tests): tools, headers, address refused, redirections, signing in, tokens kept with their server then forgotten, errors without the address;
- files changed by an MCP server: what is kept or only listed, put back all together or not at all, the model is told;
- model of each type of task: order, provider deleted, tasks of a plan;
- terminals (real shells, each one installed: folder, command, Ctrl+C, exit code, closing with the running programs, those of the project with their own window and not the others): typing, accents, size, how Git Bash is found, endless output paused then stopped by Ctrl+C;
- secret files: names recognised and not recognised, masking without any value;
- confirmations: each answer, memory limited to the file and the session, impossible choice refused, double answer, stop while waiting;
- tool calls: real recorded streams assembled, cut arguments, format of each API, complete loop, stop after 25 answers or the number chosen, stop by the user, failure of a database write.

Each step is also checked **in the running application**, driven with real keyboard and mouse events through the DevTools protocol of WebView2 (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`), with real Ollama and LM Studio servers. Checked this way so far: migrations on an existing database, streaming, stop, restart during an answer, parameters applied, export, tool calls, secret files, accepted and refused changes, commands (agreement, live output, stop, sudden end of Kryn), check of the project (suggestion, failure given to the agent, success, stop with nothing left running), switch of language, provider turned off. Choosing a file or folder in the native picker is not automated.

## Known limitations

- Antigravity: see its section. Tried on 2026-12-27 with the real `agy` 1.6.4, one model and short messages: a new file, a change refused then allowed, a command, taking back a conversation, stopping an answer, a `.env` changed in a project whose path has a space and an accent (paths come as they are written, not encoded). The rest was only tried with a simulated one: accepted edits, images, links, large files.

- A model that repeats itself: only exact copies are seen. One that changes a word or a number each time, repeats a passage longer than 9,000 bytes, or does it in the arguments of a tool is not cut. A text that holds only copies on purpose is cut above these sizes: what was written stays, the rest is not asked for. What a paid provider counted for a cut answer is not known.
- Updates: only tried against a local server with a small program in place of the installer. No installed copy was updated from a real release yet: the real installer was never started by Kryn.
- Scheduled tasks: only while Kryn is open and the computer awake; always in the project folder, never in a copy; no attached file.
- Check of the project: two sessions without a copy of the same project can run it at the same time in the same folder. A program ignored by Git (a `.venv`) is missing in a copy: give its full path. A program not found gives a message written for the model, in English.
- Nothing can be typed in the commands of the agent: a program that asks a question gets no answer. Run it in a terminal instead.
- Terminals: no other shells than PowerShell, cmd and Git Bash; a program that a shell is starting at the very moment its tab is closed may go on; after a restart the tabs come back empty, in the folder of their project; the environment is that of Kryn when it started; an address is recognised up to a space, a quote or a parenthesis, not over the lines that a program cuts by itself, and the console of Windows 10 removes the addresses hidden behind a text (OSC 8) before Kryn receives them. A command of the project: one program, no `&&` nor pipe; Ctrl+C in one that goes through `cmd.exe` (`npm`) may ask "Terminate batch job (Y/N)?"; its address is not found if the server only writes that of the network, or only its port; if another local address is written before (`wait-on http://…`), it is the one proposed. A program with its own window stays after its tab is closed if its file is not in the folder of the project (Electron installed for the whole computer, `CARGO_TARGET_DIR` elsewhere), or if it asked to leave the job object; one that is ended this way is not asked to save anything, be it an editor kept in the folder of the project.
- A command has the rights of the user, network included. Only processes it starts itself are stopped: not what it asks a service to run (Docker, WSL, scheduled tasks).
- The output of a command in progress is not stored: it is lost if Kryn stops suddenly. Programs that write neither UTF-8 nor the OEM code page show wrong accents.
- MCP servers: those of this computer have the rights of the user, network included, and are not isolated. They do not know the project nor the copy of a session. Kryn only shows and puts back the files of the folder of the session: not what they change elsewhere, nor what a remote server does. A file that someone else changes during a call is listed with the others. A server still working after its answer is not seen. Signing in was only tried with a simulated server, and the renewal of a token by the SDK was not; a server that uses the older SSE transport does not work. Prompts and resources are only chosen by the user: no agent reaches them.
- Secret variables are recognised by usual names and forms only. A tool that needs one of them fails.
- Interface in English, French, Spanish and Brazilian Portuguese (the last two not read by a native speaker yet). Tool results and exports are in English; errors stored by earlier versions stay in French. An error already displayed keeps its language until the next refresh.
- Partial clones (`--filter`): old changes whose content was not downloaded are not shown, since reading never contacts a server.
- Git: no staging area in the interface; blocks are chosen in modified text files only (not in a new, renamed or binary file), and a block is taken whole. The merges Kryn starts are those of the copies and that of the server branch; a rebase, a cherry-pick or a revert in conflict is resolved in a terminal, as a conflict on a submodule. A file that really holds a line starting with `<<<<<<<` cannot be marked resolved (take a side, or the terminal). Hooks that set aside what is not staged (pre-commit, lint-staged) also set aside the blocks left out of a partial commit: not tested with them. A fetch between the question and the merge may bring more commits than counted. No force push, no choice of remote or of branch on the server. Terminals open in the project folder; only the one that prepares a new copy opens in that copy. `git clean -ffdx` in the project deletes the copies. A file changed on the disk between the display of its diff and your own commit is committed as it is then (the commits of the agent check it). Stopping Kryn during a commit may leave `.git/index.lock`.
- GitHub: only tried against a program that stands for `gh`, never with a real account or repository. Only github.com (no GitHub Enterprise), and remotes whose address names it (not an alias of `~/.ssh/config`). Only open pull requests and issues, the 50 most recent, without search. The parent of a fork is only offered if it is a remote of the project. `gh` does not create a pull request from a branch sent to an organization other than that of the target. A branch that already has an open pull request cannot get a second one here, even to another target. What is sent and not sent is as of the last exchange of git with the server.
- Web preview: an agent only gets the errors if its model does not read images. A capture holds the visible part only. Without a source map of the same site (a script of a CDN, `eval` of webpack), a place is that of the code served. With another tool than Vite, webpack or Next.js, old errors stay until the page is loaded again. Sign-ins are lost when it closes. The page loses its place when another project is chosen. The shortcuts of Kryn do not work while the keyboard is in the page. No choice inside an `iframe`. Source files are given by Vue and Svelte development builds, component names by React; tried on small Vite projects (React 19, Vue 3.5, Svelte 5), not on a large one.
- The git state is computed on demand (opening of the page, of the project, refresh button): the disk is not watched. On a very large repository, `git status` may exceed 10 s: the state is then `unavailable`.
- Skills: only tried with simulated models and one small local model (qwen2.5:3b). The other fields of Claude Code (`context: fork`, `model`, `paths`, `hooks`...) are ignored, and `$ARGUMENTS` is explained to the model, not replaced. Not searched: folders above the project, plugins, `~/.codex`. Kryn does not create nor install them.
- Project instructions are read in the folder of the project: a session that works in a copy does not follow those changed in its copy. `.kryn/project.toml` only holds the environment of the commands (no preferred model, no rules).
- Parameters are set per model, not per session nor per project. Only temperature, top_p, max output tokens, `num_ctx` (Ollama), idle timeout and reasoning level are offered (no seed, top_k, penalties, stop sequences).
- Plans: a task does not see what is not committed in the project. A conflict between two tasks is not solved by Kryn: merge one, then the other in a terminal. The review is the answer of an agent: it blocks nothing.
- Monitoring: the use of the models forgets a deleted session, and counts apart a provider that was renamed. The load is that of the whole computer, not of Kryn nor of one model. On a processor with integrated graphics, its graphics memory is only the small part reserved for it. The journal of events is never emptied. An answer that Kryn refused to ask (an MCP server that is not ready for example) counts as a request and an error of its model. Both screens read all the history: 0.3 to 0.7 s measured with 50,000 answers and as many calls, during which an answer under way waits. If the counters of Windows for the processor are damaged, its figure is wrong (0 or 100%) instead of missing. After a restart of the graphics driver, the card may be "not available" until the screen is closed for 10 s. The log shows the commands and the beginning of the errors of every session: look at it before sharing a screenshot.
- The export holds the system prompt as it would be at the time of export, not the one in force at each answer.
- Files named with `@`: no part of a file, and an agent without tools gets nothing of a folder but its path. The first reading of a very large folder may last (20 s at most, 50,000 files: the list then says that there are more).
- Files screen: one file or folder at a time, no copy, no drag and drop, no undo (a deletion is undone from the Recycle Bin). Renaming a file does not change the files that mention it, and a text being edited keeps the colours of its old extension until it is opened again. No image, no UTF-16; above 2 MB, only the beginning, which cannot be edited. The search in a text is only in the editor. The disk is not watched: the button reads again, and so does a click on the file. A file saved while an MCP server of this computer answers a call is listed among those the call changed, and undone with them. A deleted file that is put back gets LF endings (CRLF for `.bat` and `.cmd`).
- Files dropped, or whose path is pasted: whole folders are refused.
- Documents: no images nor charts, no formats of numbers nor comments of Excel, no numbers of lists in a `.doc`. Hidden rows, columns and texts are given like the others. In a PDF, tables and columns come out in the order the file draws them. The text read from an image may have wrong letters, and needs a language of Windows with text recognition. The password of an `.xls` cannot be used. The old formats, the scans and the passwords were tried with real files, but have no automatic test.
- Project on a network share: `cmd` cannot work in such a folder and goes to that of Windows, so the scripts of npm, which it runs, may fail. A drive letter does not help, as Kryn keeps the path of the share. Tried with a share of the same computer only.
- Over the page of the web preview, nothing is attached.
- Only old results of tools are left out of the history: messages, answers, attached files and images are always sent. If that is not enough, or if the context is not known, the server cuts (Ollama keeps the end, LM Studio may refuse). The gauge warns, but does not count the message being written nor its files; it counts the reasoning of the last answer, though it is usually not sent again.
- Sessions that work in the project folder share its files: two of them may change the same one (a proposal is refused if its file changed in the meantime, nothing is merged). A copy per session avoids it.
- Answers at the same time: the limit only counts those of Kryn. The server may make them wait too, or load several models in turn. The sessions side by side are not remembered after a restart. A message not sent is, but not a side question being written, nor what was given to an agent at work that had not read it yet when Kryn closed.
- Search of the web: one service only, whose free limit is not published and which may change or stop. Its terms do not speak of an application like Kryn: they aim the free access at personal agents and hobby projects, and forbid keeping results for others. An agent told that it has no access to the internet, as the ready-made Researcher is, must have its instructions changed. The limit itself (HTTP 429) was only tried on a simulated server. Once the searches are allowed for the session, the agent chooses the words, which may repeat what the conversation holds: code, the output of a command, a secret that is not in a file known as such. A page made for it could push the agent to do so. A session that has the tool keeps it when the box is unticked. The other agents are not told which one can search.
- Pages of the web: no sign-in, no PDF, no proxy, and nothing of what scripts write in a page. Some sites refuse programs. Tried on real pages (docs.rs, GitHub, Wikipedia, MDN), and with one local model (Bonsai 27B); one part of a page full of links takes about 8,000 tokens. The ready-made Researcher is told that it has no access to the internet: change its instructions if you tick the tool. A site allowed for the session gets the addresses the agent chooses, which may repeat what the conversation holds (but for the secret files, asked each time). A secret that came another way is not recognised: shown by a command you allowed, or in the answer of an earlier task of a plan. Behind a provider that gives a home less than 56 bits of IPv6 in common, another machine of the network could be reached by its public address; more than that, and a neighbour of the same provider is refused. The public IPv4 address of the home is not refused either: a router that shows its own pages there to its network could be read, once you allowed this address.
- The task given to an agent by another one cannot be continued by the user. The journal shows what it did under the session that asked; the exports only hold its answer. A small local model may ask at the wrong time, or give too little context. The ready-made agents have neither `read_web_page` nor `search_web` until you tick them.
- An agent whose model cannot call tools only answers with text: the interface shows "(no tools)" in the session, not when it is created.
- A preset already in the database does not follow the improvements of later versions: "Original settings" applies them.
- Undoing a change only works while the file is as the change left it, the last change first. Changes of secret files (not kept) and those made by commands cannot be undone, and an undone change cannot be put back. The folders created for a file stay. Only the session of the change is told of the undo, not the others of the project.
- Replacing a file loses its own permissions (those of the folder apply), its NTFS streams and its hard links. A race of a few milliseconds remains between the last comparison and the rename.
- What the model writes in a secret file stays in the arguments of the call, so in `data.db` and the exports.
- Refuseless was used with a real key, and it worked, the tools of Kryn and a few calls to MCP tools included. OpenRouter and DeepInfra were never tried with a real key: only their public model lists were read, conversations were tried on simulated servers.
- OpenAI, Anthropic and Google were never tried with a real key: the requests follow their documentation and were tried on simulated servers. Only the refusal of a request without a key was seen on the real ones.
- OpenAI: the reasoning is not visible. A model with an unknown name gets no tool until the user sets it for the model.
- Anthropic: the models without adaptive thinking (Haiku 4.5 and older) are used without thinking nor level. Most recent ones refuse the reasoning level `none`: the error of the server is shown.
- Google: Kryn uses `generateContent`, which Google still supports but no longer puts forward: the Interactions API is its new default. A change may be needed one day.
- With a remote provider, everything the agent reads in the project is sent to it (secret files still need an agreement).
- `reasoning_content` is only sent back to DeepSeek itself: a reasoning model that requires it on another server, without `reasoning_details`, would refuse to go on after a tool call.
- DeepSeek: never tried with a real key. In a session started with another server, past answers are sent with an empty reasoning, which its documentation does not mention. It ignores the temperature in its thinking mode, which the reasoning level `none` turns off according to its documentation.
- The model list of OpenRouter (900 KB) is read again at each message in automatic mode. The "online" state of a remote provider may be 10 minutes old.
- Secrets are only recognised by file name: a key written in an ordinary code file is read, and found by the search, without a question. Configuration files that are often ordinary (`appsettings.json`, `application.properties`, `database.yml`…) are not protected. A secret read with agreement stays in clear in `data.db` and the exports. If the model quotes it in an answer, that answer is sent to any server chosen next in the session.
- A hard link to a secret file is not recognised. A command you allow could create one.
- `search_code` stops after 20 s: on a very large folder never read before, the result may be incomplete (the model is told).
- `read_file` only reads UTF-8 (neither Windows-1252 nor UTF-16).
- OpenAI-compatible server that declares nothing (DeepInfra, llama.cpp, vLLM…): no tool is offered until the user sets it for the model.
- Permissions are control points, not isolation: another program could replace a folder by a junction between the check of a path and its use.
- If an OpenAI-compatible server does not answer whether the model can use tools (`/models` fails), the turn ends in error (but for the assistant without a project that has neither skill nor MCP tool, which goes on without reading web pages); setting "offer" or "do not offer" avoids the question. With Ollama (`/api/show` fails), the turn goes on without tools, while the interface may still announce them.
- Reading a repository neutralises `core.fsmonitor` and repositories without `.git`, but not the filters (`filter.*.clean`) of a trapped `.git/config`: do not open a folder that holds a `.git` of unknown origin (downloaded archive). `git clone` does not carry this configuration.
- Recent tool results stay in the history sent at each turn: a short context fills up quickly, and what was removed stays so if the session moves to a larger model. Nothing is removed before the first answer of a model in the session. Small models sometimes choose the wrong tool or arguments.
- Prompt cache of Claude: not tried with a real key. After 5 minutes without a request (a question left without an answer for example), the conversation is put in cache again, at the higher price. Through a gateway other than OpenRouter, it is not asked.
- The text is stored as it comes (every 2 s): a sudden end loses the last 2 seconds at most.
- The model answers according to the chat template applied by the server. Seen: `meta-llama-3.1-8b-instruct` in LM Studio answers with a fake JSON tool call even without a system prompt. The same happens with `curl`, without Kryn.
- The Ollama model list asks `/api/show` for each model, one after the other: fast locally (≈ 100 ms for 14 models), slower on a remote server.
- OpenAI-compatible server other than LM Studio, OpenRouter and DeepInfra: only the ids are known (context, tools, vision: "—"). LM Studio with on-demand loading (JIT) off only lists loaded models in `/v1/models`.
- The runtime state is refreshed every 30 s and after each change: a model loaded in between appears with that delay.
