# Kryn: technical design

- **Status**: approved on 2026-12-15 (see §10). MVP 1 to 4 done, except the use of external agents (paused, only Antigravity is there). Current state: [ARCHITECTURE.md](ARCHITECTURE.md).
- "The specification" below is the original list of requirements, which is not published. This document can be read without it.
- **Date**: 2026-12-15.

---

## 0. Summary

Kryn is a Tauri 2 desktop application. Its Rust backend holds **all** the logic: storage, model providers, agent engine, tools, permissions and Git. The React frontend shows the state and sends commands. It never accesses the disk, the network or processes directly.

Structuring decisions (detailed in §4):

| # | Decision | Main consequence |
|---|---|---|
| D1 | Business logic in a Rust crate, `kryn-core`, that does not depend on Tauri | Testable with `cargo test` without a WebView; the Tauri layer stays thin glue |
| D2 | Git driven through the **`git` command line**, not libgit2 | Git ≥ 2.40 is a requirement. Same behaviour as the user's terminal (hooks, config, worktrees). `--porcelain` outputs must be parsed |
| D3 | Two SQLite files: `config.db` and `data.db` | Configuration and sessions are separate, as required. No foreign key between the two: a session keeps a **snapshot** of the agent configuration |
| D4 | Providers = Rust `enum` (Ollama, OpenAI-compatible, then Anthropic and Google) | No native plugin. "Adding a provider without touching the core" goes through a declarative OpenAI-compatible configuration |
| D5 | "Plugins" (MVP 4) = MCP servers + declarative providers. Neither DLL nor WASM | Rust has no stable ABI. A native plugin system would be costly and fragile |
| D6 | TypeScript types generated from Rust with **ts-rs** (stable); `invoke` wrappers written by hand | Avoids `tauri-specta`, still a release candidate. *Not applied so far: the types of `src/lib/ipc.ts` are written by hand* |
| D7 | Backend → frontend events through a global `emit`, typed and ordered per session, stored before being emitted (except token deltas) | The frontend can reload and catch up from the database without losing the state of a running session |
| D8 | No real sandbox: Windows 10 Home has neither Windows Sandbox nor Hyper-V. Permissions are a **control**, not an **isolation** | The interface says so explicitly |

---

## 1. Checked environment (development machine, 2026-12-15)

| Item | Found | Note |
|---|---|---|
| OS | Windows 10 Home 22H2 (build 19045) | See R1 |
| Rust | 1.93.0 at first; pinned to 1.98.1 (`rust-toolchain.toml`) in step 1.3, because `tauri-plugin-dialog` 2.9 needs ≥ 1.94 | OK for Tauri 2 |
| MSVC | VS Build Tools 2022 and 2026 | OK |
| WebView2 Runtime | 158.0.4370.61 | Installed |
| Node / npm | 24.14.1 / 11.11.0 | OK |
| Git | 2.53.0.windows.3 | OK for D2 |
| Ollama, LM Studio | installed | Local model servers used for the checks |

Published versions, checked on crates.io and npm on 2026-12-15:

| Component | Version chosen | State |
|---|---|---|
| `tauri` | 2.13.x | Stable. A 3.0 is in alpha: not targeted |
| `@tauri-apps/api` / `cli` | 2.13.x | Stable |
| `tauri-plugin-dialog`, `-opener`, `-window-state` | 2.9 / 2.7 / 2.5 | Stable |
| `rusqlite` (feature `bundled`) | 0.44 | Stable, active |
| `reqwest` | 0.13 | Stable |
| `tokio`, `tokio-util` (CancellationToken) | 1.x / 0.7 | Stable |
| `portable-pty` | 0.9.0 | Last published in 02/2025. Not used in the end, see §4.3 |
| `keyring-core` + `windows-native-keyring-store` | 1.1 | Windows Credential Manager; what the `keyring` README recommends for an application. Holds the key of the vault |
| `chacha20poly1305` | 0.11 | RustCrypto. Encryption of the vault, the same on every system |
| `ignore` (walker that respects `.gitignore`) | 0.4.35 | Active |
| `similar` (diff) | 3.3 | Active |
| `ts-rs` | 12.0 | Stable |
| `rmcp` (official MCP SDK) | 3.15 | Used since 4.1 |
| `agent-client-protocol` | 5.9 | Active (see I1) |
| `sysinfo` | 0.38 | RAM and CPU (monitoring). 0.40 needs a more recent Rust than the project |
| React / Vite / Tailwind | 19.3 / 8.4 / 4.3 | Stable |
| `react-resizable-panels` | 4.27 | Resizable panels, with persistence |
| `@xterm/xterm` | 6.0 | Terminal |
| `shiki` | 4.6 | Syntax highlighting |
| `zustand` | 5.1 | Frontend state |

---

## 2. Review of the specification: inconsistencies and points to settle

**I1. "ACP" is ambiguous (MVP 4).** Two protocols share this name:
- *Agent Client Protocol* (Zed): JSON-RPC over stdio between an editor and an external agent (Claude Code, Gemini CLI, etc.). A maintained Rust crate exists.
- *Agent Communication Protocol* (IBM/BeeAI): merged into A2A (Linux Foundation) in 2025.

→ Agent Client Protocol. Kryn is an ACP *client* that can drive external agents installed locally.

**I2. "Plugins" and "without changing the core" (MVP 4).** In Rust, loading native code dynamically is neither safe nor stable (no stable ABI). → D5: extension goes through MCP for tools and through a declarative OpenAI-compatible configuration for providers. A "Plugins" sidebar entry will only appear if a real mechanism exists; otherwise it is merged with "MCP servers".

**I3. Isolation and sandbox.** Windows 10 Home has neither Windows Sandbox nor Hyper-V. What is really available:
- Git worktrees, which isolate *changes* but not *processes*;
- path validation;
- Windows Job Objects, which kill the process tree but do not isolate.

A command run by an agent has **the same rights as the user**. → Permissions are presented as control points, with an explicit "no system isolation" notice. WSL2 and Docker are possible on Home but stay out of the MVPs.

**I4. "Disabling unnecessary network connections".** The application can guarantee that **it** only contacts the configured endpoints: HTTP requests on the Rust side only, strict CSP in the WebView. It **cannot** prevent a child process (MCP server, `npm install` run by an agent) from reaching the network without firewall rules, which need administrator rights. → A stated limitation, not a promised feature.

**I5. Configuration "in SQLite" and "separate from sessions".** Compatible with two files (D3). The configuration *per project*, however, is a **file in the project** (`.kryn/project.toml` + `.kryn/INSTRUCTIONS.md`): readable, versionable and open to inspection, as the "explicit memory" requirement asks. It is not stored in the database.

**I6. Multi-agent parallelism and hardware (MVP 3).** With 12 GB of VRAM, two 14B models do not fit together. Two parallel local sessions therefore mean either the **same** model (Ollama `OLLAMA_NUM_PARALLEL`, LM Studio `parallel`), or loading in turns, which costs several seconds per switch. → The scheduler will have a concurrency limit **per provider** (1 by default for local ones), shown in the interface. "Parallel" will be real for orchestration and tools, often serialised for inference.

**I7. Tool calls with local models (MVP 2).** "An agent changes code" depends on the ability of the model to make reliable tool calls. Small models often fail: invalid JSON, invented tools. → Tools are only offered to models declared compatible (Ollama `/api/show` → `capabilities: ["tools"]`; LM Studio `/api/v1/models` → `capabilities.trained_for_tool_use`), unless the user decides otherwise. Invalid arguments are refused with a visible error, without silent repair. The acceptance test of MVP 2 uses a code-oriented model of about 14B in Q4 that fits in 12 GB.

**I8. AMD GPU metrics.** NVML does not exist for AMD, and the ADLX of AMD is a heavy C++ SDK. Realistic sources:
- (a) `size_vram` of the Ollama endpoint `/api/ps`, which gives the memory of the model;
- (b) the Windows performance counters (PDH) "GPU Engine" and "GPU Adapter Memory". They do not depend on the vendor (WDDM 2.x), but their reliability must be measured on an RX 7700 XT.

→ Optional feature (MVP 4) that shows "not available" when the source is missing. **Measured on 2026-12-17 (step 4.5)**: (b) is reliable on the RX 7700 XT, it is the source used.

**I9. Sidebar and "no fake components".** The 11 entries required do not all exist in MVP 1. → Each entry appears with the feature that implements it (see §8).

**I10. Commits.** "Commits" and "no automatic commit" are compatible: the `git_commit` tool has the *Critical* risk and **always** asks for a confirmation, whatever the autonomy level.

**I11. Accepting or refusing changes.** A concrete mechanism is needed. → In *Confirm* mode, a write by an agent is a **proposal**: the confirmation shows the diff, and the write only happens once accepted. In *Edits* mode, ordinary files are written at once in the project and each change can be undone. In *Autonomous* mode, the write happens in a dedicated worktree, and the final acceptance is the merge of the worktree.

---

## 3. Compatibility with Windows 10 Home

| Subject | Verdict | Detail |
|---|---|---|
| Tauri 2 / WebView2 | ✅ | WebView2 is present. Microsoft commits to updating WebView2 on Windows 10 22H2 **until at least October 2028**, without ESU. The Tauri installer will use `embedBootstrapper` (~1.8 MB) for machines without WebView2 |
| End of support of Windows 10 | ⚠️ R1 | No more consumer fixes (consumer ESU ended in 10/2026). It does not block the application but is a security risk of the platform, mentioned in the README |
| ConPTY (terminal) | ✅ | Available since Windows 10 1809 |
| Job Objects (stopping process trees) | ✅ | Standard Win32 API, through `windows-sys` |
| Credential Manager (key of the vault) | ✅ | Limit of about 2.5 KB per secret |
| Git worktrees | ✅ | Beware of **long paths** (> 260 characters): `core.longpaths` must be enabled on worktrees, placed under a short path |
| AMD GPU for Ollama | ⚠️ | The RX 7700 XT is in the ROCm list of the Ollama documentation, with Vulkan as a fallback. **Checked on 2026-12-15 (step 1.4)**: `qwen2.5:0.5b` loaded with `size_vram` = `size` (936 MB), entirely on the GPU |
| Windows Sandbox / Hyper-V | ❌ | Absent from the Home edition (see I3) |
| Antivirus (Defender) | ⚠️ | Rust builds and starting many processes may be slowed down. Excluding `target/` is advised during development |

---

## 4. Technical architecture

### 4.1 Overview

```
┌───────────────────────────── WebView2 (React/TS) ──────────────────────────────┐
│  features/* (screens)  ──►  stores (zustand)  ◄── events (listen)              │
│          │                                                                     │
│          └──────────► ipc.ts (typed invoke wrappers)                           │
└──────────────────────────────┬──────────────────────────▲──────────────────────┘
                               │ invoke(cmd, args)        │ emit("kryn://…", event)
┌──────────────────────────────▼──────────────────────────┴──────────────────────┐
│ src-tauri (app crate): commands/*.rs — checks input, calls the core,           │
│                        forwards events to AppHandle::emit                      │
├────────────────────────────────────────────────────────────────────────────────┤
│ crates/kryn-core (no Tauri dependency)                                   │
│  storage ─ projects ─ providers ─ sessions, orchestrator ─ tools               │
│  permissions ─ git ─ terminal ─ secrets ─ events                               │
└──────┬──────────────┬───────────────┬────────────────┬─────────────────────────┘
       │ SQLite       │ HTTP (reqwest)│ processes      │ Credential Manager
   config.db       Ollama/LMStudio/  git.exe, ConPTY,   (keyring)
   data.db         llama.cpp/cloud   agent commands,
                                     MCP servers
```

**Why only two crates**: `kryn-core` must be testable without a WebView and compile fast in `cargo test`. Separating it from the Tauri application is the only structural abstraction. Inside, **modules** are used, not more crates.

### 4.2 Structure of the repository

```
kryn/
├── README.md                    # installation, requirements, limitations
├── LICENSE-MIT, LICENSE-APACHE, THIRD_PARTY_NOTICES.md
├── docs/
│   ├── DESIGN.md                # this document
│   └── ARCHITECTURE.md          # kept up to date during development
├── Cargo.toml                   # workspace: crates/*, src-tauri
├── src/                         # frontend
│   ├── main.tsx, App.tsx
│   ├── lib/ipc.ts               # invoke wrappers (one per command)
│   ├── i18n/                    # translations
│   ├── stores/                  # zustand: UI, sessions, projects, providers
│   ├── components/ui/           # shadcn/ui (copied, not a dependency)
│   ├── components/layout/       # Sidebar, TopBar, panels
│   └── features/                # dashboard, projects, sessions, providers, settings,
│                                # then agents, tasks, terminal, mcp, logs with their MVP
├── src-tauri/
│   ├── capabilities/default.json   # minimal Tauri permissions
│   └── src/ main.rs, lib.rs, state.rs, commands/*.rs
└── crates/kryn-core/
    ├── migrations/{config,data}/NNNN_*.sql
    └── src/                     # see ARCHITECTURE.md for the modules
```

### 4.3 Technology choices

| Need | Choice | Why / alternative rejected |
|---|---|---|
| Desktop | Tauri 2.13 | Required; stable; light binary. Tauri 3 is in alpha |
| SQLite | `rusqlite` with `bundled`, WAL mode, one connection per database behind a `Mutex`, called through `spawn_blocking` | Simple and synchronous, no system SQLite. `sqlx` rejected: compile-time macros and async pool are useless for a single-user application |
| Migrations | Small runner based on `PRAGMA user_version` and embedded `.sql` files | About thirty lines, testable. Avoids a dependency |
| HTTP | `reqwest` (stream) | NDJSON (Ollama) and SSE (OpenAI-compatible) streaming. The SSE parser is written by hand (simple format) |
| Cancellation | `tokio_util::sync::CancellationToken` | Stops generation, tools and tasks |
| Git | `git` command line (D2) | `git2` (libgit2): C build, partial worktrees, behaviour different from git (hooks, filters, longpaths). `gix`: writing is incomplete (commit, worktree add) |
| User terminal | ConPTY through `windows-sys` + `@xterm/xterm` | `portable-pty` was planned: it looks for a `conpty.dll` by its name alone, so possibly in the current folder or in `PATH`, and is rarely maintained. The few calls needed are written directly |
| Agent commands | `std::process` without a shell by default (program + arguments), Job Object, timeout, capped output | Required control. The user terminal and agent execution are **separate** |
| Secrets | Vault: a file encrypted with `chacha20poly1305`, its key in the Credential Manager (`keyring-core` + `windows-native-keyring-store`) or in a file | The database only holds a reference (`secret_ref`). See §4.4 |
| Code search | `ignore` + `regex` | Respects `.gitignore`. No dependency on `rg.exe` |
| Diff | `similar` on the Rust side for proposals; `git diff` for the state of the repository | Displayed by our own component. **Monaco rejected**: several MB for a simple diff viewer |
| UI | React 19, Vite 8, Tailwind 4, shadcn/ui (Radix), Lucide | Required. shadcn copies the code of components, no black box |
| Layout | `react-resizable-panels` + `tauri-plugin-window-state` | Resizable panels, remembered |
| Markdown | `react-markdown` + `remark-gfm`, **raw HTML disabled** | The output of the model is untrusted: no XSS |
| Translations | `i18next` alone, texts bundled in JSON files | Standard for plurals and variables. `react-i18next` rejected: mounting the shell again on a change of language is enough |
| Frontend state | `zustand` | Light. No router: the current screen is a state of the store |
| Fonts | Inter and JetBrains Mono embedded (`@fontsource`, OFL) | Works offline |
| Frontend tests | `vitest` | Tests stream reducers and pure logic without the backend |

No other dependency is added without a reason.

### 4.4 Storage

Location: `%APPDATA%\dev.kryn.app\`, the Tauri data folder derived from the application identifier.

Each step adds its tables with a new migration. The schema below is the target; the current state is in `ARCHITECTURE.md`.

**`config.db`** (global configuration):
- `settings(key PK, value JSON)`: language, density, shortcuts, layout
- `providers(id, kind, name, base_url, secret_ref NULL, enabled, extra JSON, created_at)`
- `model_params(provider_id, model, params JSON)`
- `agents(id, name, role, description, system_prompt, provider_id NULL, model NULL, tools JSON, permission_level, preset, updated_at)`
- `routing(role PK, provider_id, model)`: the type of a task is the role of the agent that does it
- `mcp_servers(id, name, url NULL, command, args JSON, env JSON (names only, headers of a remote server), secret_ref, revision, enabled, tools JSON)`

**`data.db`** (data):
- `projects`, `sessions`, `messages`, `tool_calls`, `file_changes`, `call_files`
- `events(id, session_id NULL, ts, kind, payload JSON)`: activity journal (Dashboard, Logs)
- `tasks(id, plan_id, title, agent_id, session_id NULL, status, depends_on JSON, result JSON)` (MVP 3)

**Project**: `<project>/.kryn/project.toml` and `.kryn/INSTRUCTIONS.md` (instructions sent to the model and visible in the Context tab). Since 2026-12-18 `project.toml` holds the environment of the commands (conda environment, folders of PATH, variables), applied by Kryn without being sent to the model, and only once the user approved its exact content. Allowed commands stay in `data.db` (§2.4). Since 2026-12-22 the skills of the project (`SKILL.md` folders in `.kryn/skills`, `.agents/skills` or `.claude/skills`) follow the same rule: used only while all their files are those the user approved. Those of the user, in the same folders of their own, are turned on one by one: an existing collection made for another program must not change the requests, nor their cost, without being asked for.

Export of a session (Markdown and JSON): done. Deletion: session and project done, all data by deleting `data.db`. Backup (2026-12-22): done, `VACUUM INTO` a chosen file, with `config.db` inside, restored at the next start (see ARCHITECTURE). Without the secrets: their key stays in the Credential Manager, and a file that travels must not open them; consequence: on another computer they are entered again. A new version of Kryn also makes one before it opens the data (the last 3 are kept): migrations only go forward.

**Vault** (`vault/vault.json.enc`, decided on 2026-12-16): API keys, values of the MCP servers, sign-ins. Built into Kryn, without an external password manager.
- One file, encrypted and authenticated (XChaCha20-Poly1305, random key of 256 bits). Only symmetric encryption: no public key, which is what quantum computers threaten.
- Its key is in the Credential Manager by default, or in a file next to it, as the user chooses in Settings. The file makes a copy to another computer possible; consequence: whoever gets the folder opens the vault. Without a keychain (Linux, for now), it is the file.
- Moving the key: written in the new place, read again and tried on the vault, then deleted from the old one. Interrupted, the vault still opens and doing it again ends the move.
- Each value is bound to the server it was entered for, inside the encrypted file: changing the address in the database is not enough to send a key elsewhere.
- What it does not protect from: a program run under the same user account can read the key, as it could read the Credential Manager before.

### 4.5 Model providers

One enum, five APIs (`ollama`, `openai`, `responses`, `anthropic`, `google`), dispatching the same operations: connection test, list of the models really available, whether a model can call tools, streaming chat with cancellation. A model describes itself with optional fields (context length, tools, vision, loaded): `None` means "not reported". Where the server only gives names (OpenAI, tools of Google), they are deduced from the family of the model; an unknown name stays `None`.

- **Ollama**: native API (`/api/tags`, `/api/show` for capabilities and context, `/api/chat` in NDJSON, `/api/ps` for VRAM). `eval_count` and `eval_duration` give a real throughput.
- **OpenAI-compatible**: `/v1/models`, then `/v1/chat/completions` in SSE with `stream_options.include_usage` (LM Studio since 0.3.18). Covers LM Studio, llama.cpp server, vLLM and OpenRouter. For LM Studio, `/api/v1/models` completes the information (loaded state, `max_context_length`, `trained_for_tool_use`).
- **OpenAI, Anthropic, Google** (4.4): their own API, with the official key only. Why not their OpenAI-compatible addresses: the signed reasoning, the prompt cache and the description of the models would be lost, and the agent needs the first one between two tool calls.
  - OpenAI: Responses API with `store: false`: OpenAI is asked not to store the conversation (its abuse logs may still keep it for up to 30 days). Consequence: all of it is sent each time.
  - Anthropic: adaptive thinking, no other model asked after a refusal, because Kryn never changes the model by itself.
  - Google: `generateContent` rather than the newer Interactions API, which keeps the conversation at Google by default. Consequence: to be changed if Google stops it one day.
- **Why an `enum`**: `async fn` in traits are not *dyn-compatible* without `async-trait`. The number of providers is finite and known, so the `enum` is simpler and more readable.
- **On or off**: the user registers all their providers, local and online, and turns on those they want. One that is off is neither contacted nor offered.
- **Parameters**: `temperature`, `top_p`, `max_tokens` everywhere; `num_ctx` for Ollama only; timeout on the client side. Unsupported fields are **not shown**.

### 4.6 Agent engine and sessions

- Each active session is a **tokio task**, stopped by a `CancellationToken`. Decisions of the user reach it through a channel.
- Since 2026-12-22 a session may have no project: no folder, so none of the tools that work on one. The column was made optional rather than giving these sessions a hidden folder, so that nothing can be read or run by mistake.
- Loop: the context is built (system prompt of the agent + project instructions + history + attached files), then the answer is streamed, then:
  - text → deltas emitted;
  - tool call → permission decision → execution, or waiting for the user → result added to the context → new round.

  A limit of rounds (25, or the number chosen in Settings) stops an endless loop with a visible error.
- **Stored before emitted**: user message, tool calls, decisions and final message are written to the database before being emitted. Token deltas are only emitted, grouped every ~30 ms.
- **Several agents in a session** (2026-12-18): an agent gives a task to another one with the tool `ask_agent`. The other works in its own conversation and only its answer comes back, so the context of the first stays small. It never has more rights than the one that asks, and may ask in turn within limits (depth, number, no circle); another model server is asked about first.
- **Another agent answers a message** (2026-12-18): `@Name` in a message. The agent of the session does not change; this one gets the whole history, and works alone.
- **Summary on request** (2026-12-24): `/compact` has the model of the session summarize the conversation; the next requests start from the summary. The messages are not deleted nor marked: the summary only says which ones it stands for, so removing it brings everything back. By hand only: a bad summary makes the agent forget, and the user must see it happen.
- **Recovery**: after a restart, a `running` session becomes `interrupted`. It is **never** silently started again.

### 4.7 Tools and permissions

```rust
pub enum Risk { Read, Write, Execute, Critical }       // Critical: commit, push, deletion, protected files
pub enum PermissionLevel { ReadOnly, Confirm, Edits, Auto, Autonomous }
pub enum Decision { Allow, Ask { reason: String }, Deny { reason: String } }

pub enum Target<'a> { Path(&'a Path), Secret(&'a Path), Move(&'a Path, &'a Path), Command(&'a [String]), … }  // already validated

pub fn decide(level: PermissionLevel, policy: &ProjectPolicy, risk: Risk,
              target: Target<'_>) -> Decision;          // pure function → exhaustive tests
```

| Level | Read | Write | Execute | Critical |
|---|---|---|---|---|
| ReadOnly | Allow (Ask for a secret file, at every level) | Deny | Deny | Deny |
| Confirm | Allow | Ask (with diff) | Ask | Ask |
| Edits | Allow | Allow (each change is kept and can be undone) | Ask | **Always Ask** |
| Auto | Allow | As Edits | Fixed rules, then a model: Allow on a clear yes, otherwise Ask | **Always Ask** |
| Autonomous | Allow | Allow in a dedicated worktree (I11, step 3.2), otherwise Ask | Allow if the command is in the allowlist of the project, otherwise Ask | **Always Ask** |

- **Revised in step 2.1**: `decide` gets the target already validated rather than the raw arguments. Resolving a path reads the disk, which would have prevented it from being pure. Consequence: a path outside the project is refused before the decision, whatever the level. Writing in `.git` or `.kryn` is always *Critical*.
- **Path validation (`paths.rs`)**: canonical resolution under the allowed root. Refused: `..` leading outside, links and junctions that leave the root, `\\?\` and UNC prefixes, reserved names (`CON`, `NUL`, `COM1`…) and ADS streams (`file:stream`).
- **Built-in tools (MVP 2)**: `read_file`, `list_dir`, `search_code`, `write_file`, `edit_file` (replacement of an exact and unique excerpt), `run_command`, `git_diff`, `git_commit` (Critical). **Revised in step 2.6**: no `git_status`, `git_diff` without a path gives the list. Added later: `move_file`, `delete_file`, `ask_agent`, `web_preview`, `web_preview_act`, `use_skill`, `read_web_page`, `search_web` (chosen by the user, as it depends on an outside service). Each declared tool is sent with every request.
- **Prompt injection**: tool results and files are inserted as delimited *data*, with a system instruction. It is a **mitigation, not a protection**. The real barrier is the permission decision, which does not depend on the text of the model.
- **Secrets**: the environment variables of agent processes are filtered (no `*_API_KEY`). Payloads of the journal never hold secrets.

### 4.8 Frontend ↔ backend interfaces

Commands (`invoke`) are grouped by module (`projects_*`, `providers_*`, `sessions_*`, `settings_*`…). They all return `Result<T, CoreError>`, serialized as `{ code, message }`. The complete and current list, with events, is in `ARCHITECTURE.md`.

A delta gives its position in the message: the frontend detects a gap and then reloads the state from `sessions_messages`.

**Tauri capabilities**: the `fs`, `shell` and `http` plugins are **not** exposed to the WebView; dialogs and openings go through Rust commands. CSP: `default-src 'self'; connect-src ipc: http://ipc.localhost`.

---

## 5. Art direction and wireframes

### 5.0 Art direction (approved on 2026-12-15)

A mix of two reference mock-ups (called concept and concept2 below, not published), whose colours were measured.

**Palette**

| Token | Value | Source |
|---|---|---|
| Background | `#08111D` | concept2 `#071223` / concept `#081017` |
| Sidebar | `#0A1424` | concept2 `#081425` |
| Panels / cards | `#0D1828` | concept2 `#071424` / concept `#0D141E` |
| Borders | `#1B2638` | concept2 `#121F32` / concept `#212830` |
| Text / secondary text | `#E6EBF2` / `#8B98AF` | both |
| Accent (buttons, selection, focus) | `#2F74F0` | concept2 `#166AF2` to `#3F84EF` |
| Hover / selection | `#14223A` (sidebar `#12203A`) | concept2, active entry `#091F40` |

**Statuses**: pill made of a dot and a label on a background tinted at ~12%.

| Status | Colour | Source |
|---|---|---|
| running, ready | green `#22C08E` | concept2 `#04C091`, concept `#4CC856` |
| waiting, awaiting_user, planning | yellow `#F2C744` | concept `#FFDB49` |
| paused | orange `#F59E0B` | concept2 |
| error, blocked | red `#EF5A6F` | concept2 |
| completed | blue `#4A9DF0` | concept `#459BF0` |
| idle | grey `#8B98AF` | — |

**Structure**
- **Base (concept)**: panels with a 1 px border, 8 px corners for panels and 6 px for controls, no gradient.
- **Density and structure (concept2)**:
  - sidebar with icon + label, the active entry tinted with the accent;
  - section headers with icon and title;
  - right inspector with underlined tabs;
  - bar of open sessions at the bottom;
  - "Status" section of the sidebar with counts;
  - "Current project" card at the bottom of the sidebar.
- **Readable navigation**: the sidebar entries stay larger (15 px, 20 px icons) than the rest of the interface (13 px).
- **Identity of agents (concept2)**: solid square tile in the colour of the role with a white glyph, name, then model as a subtitle. **Agent cards have a border in the colour of the role**.

  Role colours:

  | Role | Colour |
  |---|---|
  | Planner | indigo `#5458C3` |
  | Coder | green `#23B27A` |
  | Reviewer | violet `#7C5CE0` |
  | Debugger | pink `#E0506A` |
  | Researcher | cyan `#22B8CF` |
  | Tester | orange `#E58A2E` |

  A status is always read on the pill, never on the colour of the role.
- **Session grid (concept)**: in MVP 3, the central area can show several sessions in a grid. Each panel has a header (tile, name, model, status, actions), its thread and its own input.
- **Layout controls (concept)**: buttons at the top right to toggle the sidebar, the right panel and the bottom panel. Each button only appears if its panel exists.
- **Always refused** (honesty): progress percentages that are not computed. A percentage is only shown if it comes from real data (finished tasks over total). The grid background and glows are also rejected (decorative).

"Compact" density by default. `[ ]` areas are buttons. The number in parentheses is the MVP where the item appears.

### 5.1 General structure

```
┌───────────────┬─────────────────────────────────────────────────────────────────┐
│ ◆ Kryn      « │ myapp ⎇ main / Sessions  ● Ready              [⊟][⊞][▭]  [⚙]    │ ← top bar
├───────────────┼──────────────────────────────────────┬──────────────────────────┤
│ ▣ Dashboard   │                                      │ Context Files Changes …  │
│ ▤ Projects    │                                      │                          │
│ ◉ Sessions    │          CENTRAL WORK AREA           │   CONTEXT PANEL          │
│ ⚡ Agents  (3) │                                      │   (resizable,            │
│ ☰ Tasks   (3) │                                      │    can be hidden)        │
│ ⌁ Providers   │                                      │                          │
│ ───────────── │──────────────────────────────────────┴──────────────────────────│
│ ⧉ MCP     (4) │ TERMINAL (2): [pwsh 1][cargo test ●][+]                  [—][×] │
│ ≣ Logs    (2) │ PS F:\proj> _                                                   │
│ ⚙ Settings    │                                                                 │
│ ───────────── │                                                                 │
│ ● Ollama      │                                                                 │
│ ○ LM Studio   │                                                                 │
│ v0.1.0        │                                                                 │
└───────────────┴─────────────────────────────────────────────────────────────────┘
```

### 5.2 Agent workspace (main screen)

```
┌──────────┬─────────────────────────────────────────────────┬──────────────────────────┐
│ Sessions │ Fix parser bug · Coder · ● running 01:42 [Stop] │ Context│Files│Changes│…  │
│ ──────── │─────────────────────────────────────────────────│──────────────────────────│
│ ● Fix pa…│ USER  10:31                                     │ CHANGES (2)              │
│ ○ Add te…│ Fix the date parsing in utils.rs                │ ▸ src/utils.rs  +12 −3   │
│ ○ Explai…│                                                 │   [See diff]             │
│          │ ASSISTANT  10:31   qwen2.5-coder:14b            │ ▸ tests/date.rs +20      │
│ [+ New]  │ I read the file first.                          │                          │
│          │ ┌▸ read_file  src/utils.rs        ✓ 4 ms  Read ┐│ DETAILS                  │
│          │ └──────────────────────────────────────────────┘│ Agent      Coder         │
│          │ ┌▾ edit_file  src/utils.rs   ⏸ waiting  Write ┐│ Model      qwen2.5-c…14b │
│          │ │ @@ -41,3 +41,12 @@                           ││ Provider   Ollama        │
│          │ │ - let d = s.parse()?;                        ││ Duration   01:42         │
│          │ │ + let d = NaiveDate::parse_from_str(..)?;    ││ Tokens in  3,412         │
│          │ │        [✓ Accept]  [✗ Refuse + note…]        ││ Tokens out 812           │
│          │ └──────────────────────────────────────────────┘│ Throughput 38.2 tok/s    │
│          │ ▌streaming…                                     │ VRAM       9.1 GB        │
│          │─────────────────────────────────────────────────│ GPU %      — (n/a)       │
│          │ [ Message… (Shift+Enter = new line)           ] │                          │
│          │ [📎] Agent ▾   Model ▾   Permissions ▾   [Send] │                          │
└──────────┴─────────────────────────────────────────────────┴──────────────────────────┘
```

Rules:
- The "agent" terminal is **read-only** and shows the processes started by `run_command`. User terminals are independent PTYs.
- A metric that is not provided is shown as not available, with a tooltip that gives the reason.

### 5.2 bis Grid of parallel sessions (MVP 3, from concept)

Built in step 3.3 without the tabs at the bottom: the session list already shows every session and its state. The settings of a session (⚙) are in the inspector, which follows the selected panel.

```
├──────────┬──────────────────────────────┬──────────────────────────────┤
│ Sessions │ [▣] Coder          ● running │ [▣] Tester       ● completed │
│ ● Coder  │     qwen2.5-coder  [⤢][⚙][×] │     qwen2.5-coder  [⤢][⚙][×] │
│ ● Tester │ ┌ Implements the parsing… ─┐ │ ┌ 12 tests pass ───────────┐ │
│ ──────── │ │ ▸ edit_file utils.rs ✓   │ │ │ ▸ run_command cargo test │ │
│ STATUS   │ └──────────────────────────┘ │ └──────────────────────────┘ │
│ ● Run  1 │ [Message Coder…          ➤]  │ [Message Tester…         ➤]  │
│ ● Wait 0 ├──────────────────────────────┼──────────────────────────────┤
│ ● Err  0 │ [▣] Reviewer      ○ idle  …  │ (empty: [+ Open a session])  │
├──────────┴──────────────────────────────┴──────────────────────────────┤
│ [● Coder ×] [● Tester ×] [○ Reviewer ×] [+]           2 active sessions│ ← tabs (concept2)
└────────────────────────────────────────────────────────────────────────┘
[⤢] enlarges a panel in Focus mode (thread + right inspector with tabs).
```

### 5.3 Dashboard

```
┌ ACTIVE SESSIONS ──────────────────────────────────────────────────────────────┐
│ Task             Agent    Model               Project  State     Time  Active │
│ Fix parser bug   Coder    qwen2.5-coder:14b   myapp    ● running 01:42 2 s ago│
├ RUNNING TASKS (3) ─────────────────────┬ MODEL SERVERS ───────────────────────┤
│ #12 Plan auth refactor  ⏸ approval     │ Ollama     ● 127.0.0.1:11434         │
│ #13 └ Implement login   ● Coder        │   loaded: qwen2.5-coder 9.1 GB VRAM  │
│ #14 └ Review            ○ waits for #13│ LM Studio  ○ unreachable             │
│                                        │                                      │
├ RECENT PROJECTS ───────────────────────┼ RECENT ACTIVITY ─────────────────────┤
│ myapp      F:\dev\myapp     main  2 min│ 10:33 edit_file accepted src/utils.rs│
│ other      F:\dev\other     —     1 d  │ 10:31 Session created    Fix parser… │
└────────────────────────────────────────┴──────────────────────────────────────┘
```

### 5.4 Projects

```
┌ Projects ────────────────────────────────────────────────── [+ Add a folder] ┐
│ Name        Path                      Branch    Last activity      Sessions  │
│ ▸ myapp     F:\dev\myapp              main ●2   2 min ago          5         │
│ ▸ other     F:\dev\other              — (no git) 1 d ago           1         │
├──────────────────────────────────────────────────────────────────────────────┤
│ myapp                                      [Open] [Folder] [Git] [Remove…]   │
│ Git: main · 2 changed · 1 untracked · last commit "fix: …" (abc123)          │
│ Project rules: .kryn/INSTRUCTIONS.md  [Edit]  (missing → [Create])     │
│ Allowed commands (Autonomous): cargo test, cargo check   [Change]            │
└──────────────────────────────────────────────────────────────────────────────┘
"Remove": confirmation "no file is deleted".
```

### 5.5 Providers and models

```
┌ Providers ───────────────────── [+ Add] ┬ Ollama ───────────────────────────────────┐
│ ● Ollama        Ollama            [on ] │ Type       Ollama                         │
│ ● LM Studio     OpenAI-compatible [on ] │ Address    [http://127.0.0.1:11434     ]  │
│   OpenRouter    OpenAI-compatible [off] │ API key    (not required)                 │
│                                         │ [Test the connection] → ✓ v0.x · 4 models │
│                                         ├ MODELS ───────────────────────────────────┤
│                                         │ ★ qwen2.5-coder:14b  32k  tools ✓  loaded │
│                                         │   llama3.2:3b        128k tools ✓         │
│                                         │   nomic-embed        —  (embedding, hidden)│
│                                         ├ PARAMETERS (qwen2.5-coder:14b) ───────────┤
│                                         │ Temperature [0.2]  Top P [0.9]            │
│                                         │ Max output  [4096] Context [16384]        │
│                                         │ Timeout     [120 s]          [Save]       │
└─────────────────────────────────────────┴───────────────────────────────────────────┘
```

### 5.6 Confirmation of a sensitive action (command)

```
┌ The Coder agent asks to run a command ────────────────────────────────┐
│ Risk: EXECUTE           Session: Fix parser bug                       │
│ Program: cargo          Arguments: test --lib                         │
│ Folder:  F:\dev\myapp\.kryn-wt\s12   (worktree)                         │
│ ⚠ No system isolation: the command runs with your own rights.         │
│ [ ] Always allow this exact command in this project                   │
│                              [Refuse + note]   [Allow once]           │
└───────────────────────────────────────────────────────────────────────┘
```

### 5.7 Tasks / orchestrator (MVP 3)

```
┌ Plan #12 "Refactor auth" ─ Planner · deepseek-r1:14b ─ ⏸ waiting for approval ┐
│ #13 Implement login     → Coder     (worktree wt-13)   depends on: —          │
│ #14 Add tests           → Tester    (worktree wt-14)   depends on: #13        │
│ #15 Review              → Reviewer                     depends on: #13, #14   │
│ Concurrency: Ollama = 1 (VRAM)   ← can be changed                             │
│ [Change the plan]  [Refuse]  [Approve and start]                              │
├───────────────────────────────────────────────────────────────────────────────┤
│ RESULTS: #13 ✓ 3 files changed [diff] [session] · #14 ● running · #15 ○       │
│ [Merge wt-13 into main…]  (confirmation, never automatic)                     │
└───────────────────────────────────────────────────────────────────────────────┘
```

---

## 6. Features of the MVPs and dependencies

```
F0 Tauri+React+Tailwind scaffold ─┬─► F1 Storage+migrations ──┬─► F2 Projects ─────────┐
                                  │                           ├─► F3 Providers ────────┤
                                  └─► F6 Layout/shortcuts     │                        │
                                                              │   F4 Model parameters ◄┤
                                                              └─► F5 Streaming chat  ◄─┘ ══ MVP 1
F5 ─► F7 Tool framework + permissions ─┬─► F8 File tools + diff/accept ─┐
                                       ├─► F9 run_command (Job Object)  ├─► F11 Git (status/diff/
F6 ─► F10 User PTY terminal            └────────────────────────────────┘     log/branch/commit) ══ MVP 2
F11 ─► F12 Worktrees ─┐
F7  ─► F13 Agents CRUD + 6 presets ─► F14 Parallel sessions ─► F15 Orchestrator/tasks
                                                               └─► F16 Reviewer ══ MVP 3
F7 ─► F17 MCP client · F18 ACP client · F19 Routing · F20 Cloud (API key) · F21 Monitoring ══ MVP 4
```

Acceptance criteria:
- **MVP 1**: open a project, choose a real Ollama model **and** a real LM Studio model, chat with streaming, stop a generation, find the history after a restart.
- **MVP 2**: an agent reads a file, proposes a change, the diff is shown, the user accepts and the file changes; if they refuse, nothing changes; a command asks for a confirmation; a commit asks for a confirmation.
- **MVP 3**: a plan produced by the Planner and approved by the user is carried out by two agents in two worktrees, then the Reviewer analyses the diffs and all results are presented.
- **MVP 4**: add an MCP server (tool) and an OpenAI-compatible provider without compiling again.

---

## 7. Test strategy

| Critical part | Type of test |
|---|---|
| SQLite persistence and migrations | Integration on a temporary database: migration 0 → N, idempotence, transaction rollback |
| Streaming | Unit tests of the NDJSON and SSE parsers with real recorded fixtures; integration with a simulated local HTTP server (`wiremock`); manual test on real Ollama and LM Studio |
| Sessions | Simulated model server (scripted scenario: text, tool call, end): cancellation, interruption, round limit |
| Tool calls | Each tool on a temporary folder; invalid arguments; path validation (Windows cases: `..`, junction, `CON`, ADS, UNC) |
| Permissions | Exhaustive table of `decide()` (level × risk × path × allowlist) |
| Errors | Unreachable provider, timeout, invalid JSON in a tool call, process that does not end |
| Git | Temporary repositories created by `git init`: status, diff, worktree add/remove, commit |
| Orchestration | DAG: order, blocking on a failed dependency, no "finished" task without a real session |
| External agents | Recorded exchanges of real agents (see §11) |
| Frontend | `vitest`: reducer of events (deltas, gaps), pure logic of the views, completeness of translations |

Single verification command: `npm run check` = `tsc --noEmit` + `vitest run` + `cargo clippy -- -D warnings` + `cargo test`. Each feature is also checked **in the running application**.

---

## 8. Development plan

Each step ends with: green tests, manual check, update of `ARCHITECTURE.md` and the README, then a report (files changed, decisions, limitations, what really works).

**MVP 1: working application** (done)

| Step | Content |
|---|---|
| 1.0 | `git init`, Cargo workspace, Tauri 2 + React + Vite + Tailwind 4 + shadcn scaffold, fonts, palette, CSP, capabilities |
| 1.1 | `kryn-core`: errors, migrations, `config.db` and `data.db` |
| 1.2 | Layout: sidebar, top bar, resizable and remembered panels, basic shortcuts |
| 1.3 | Projects: adding (dialog), list, removal, opening of the folder, Git branch |
| 1.4 | Providers: Ollama + OpenAI-compatible (LM Studio), connection test, model list, runtime state at the bottom of the sidebar |
| 1.5 | Chat sessions: streaming, stop, persistence, history, Markdown + Shiki, text attachments |
| 1.6 | Model parameters, default model, Dashboard (only sections with real data), export and deletion of a session |

**MVP 2: coding agent**: 2.1 tool framework + `decide()` (done); 2.2 file tools + search (done); 2.3 proposed writes + diff + accept/refuse (done); remote providers and translations (done, added on 2026-12-15); 2.4 `run_command` (Job Object, timeout) + "agent" terminal (done); external agents (paused, see §11); 2.5 user PTY terminal with tabs (done); 2.6 Git (status, diff, log, branches, confirmed commit) (done); 2.7 Context, Files, Changes, Tools and Details tabs, undoing an accepted change (done).

Points raised by impact analysis:
- **2.2**: done. Reading a secret file needs the agreement of the user at every level (once, for the session, names of the variables only, refusal). The confirmation mechanism, planned for 2.3, was therefore built here.
- **2.3**: done (see ARCHITECTURE). Decisions: two tools (`edit_file`, `write_file`), waiting at each change, whole file, no agreement "for the session"; ReadOnly or Confirm level per session, Autonomous postponed to 3.2; versions before and after kept, undo button in 2.7; diff computed in Rust (`similar`). Deletion and renaming: not planned then, added in December 2026 (`move_file`, `delete_file`, see ARCHITECTURE).
- **2.4**: done (see ARCHITECTURE). Decisions: no shell; agreement once or for the session, compared whole (`decide` too: allowing "cargo test" by prefix would allow `cargo test --config …`, which runs anything). The list of allowed commands per project (§5.4, §5.6) only serves the Autonomous level: postponed to 3.2, and not to be read from the `project.toml` of a cloned repository.
- **2.5**: done (see ARCHITECTURE). Decisions: one shell, PowerShell 7 or the one of Windows (revised later: the user can choose cmd or Git Bash too); tabs not restored after a restart (revised later: the tabs come back, never their text); one bottom panel, on all screens, shared with the commands of the agent.
- **2.6**: done (see ARCHITECTURE). `git diff` may run `diff.external` and `textconv`: disabled. Decisions: a commit takes whole files as they are on the disk, without a staging area to manage; hooks run as in a terminal; merges, partial commits, push and pull stay in the terminal. Push and pull added on 2026-12-17: never forced, pull only when the branch can simply move forward, folder of the project only. Added on 2026-12-18: commit of chosen blocks (temporary index), merges in conflict resolved file by file (mine, theirs, corrected), and bringing commits when both sides have new ones (a merge after a question, never a rebase); rebase and cherry-pick conflicts stay in the terminal.
- **3.1**: done (see ARCHITECTURE). Decisions: the agent is chosen when the session is created and does not change (the mock-up of §5.2 had a menu): another agent is another session, and each answer has a clear author (since 2026-12-18, `@Name` gives one message to another agent, and the answer bears its name); no generation parameters per agent, those of the model serve; presets can be changed, not deleted; "Assistant" stays as the choice without a role.
- **3.2**: done (see ARCHITECTURE). Decisions: the copy is chosen when the session is created; Autonomous only in a copy, raised by the user session by session, never by an agent; the allowed commands are kept in `data.db`, not in a file of the project, which a cloned repository could bring; no automatic deletion of a copy.
- **3.4**: done (see ARCHITECTURE). Decisions: the planner proposes through a tool, not a text to parse; a dependent task starts from a local commit of the work it needs, so the copies it reads never change; "done" is the end of the answer, not a check of the work; nothing goes on by itself after a restart; merging stays manual until 3.5.
- **3.5**: done (see ARCHITECTURE). Decisions: the Reviewer gets the commits of each task and reads them with `git_diff`, without a new tool; its opinion blocks nothing, the user decides; a real merge and not a squash, so that Git knows what is already merged when a copy goes on; nothing is started if there is a conflict, rather than leaving the project in the middle of a merge; the branch that receives the work is the one of the project, chosen in the Git screen.
- **After 3.5**: a copy moves to the commit of the work given to another task (3.4 left it where it was): going on with a task no longer conflicts with those that started from it, unless both change the same lines.
- **4.1**: done (see ARCHITECTURE). Decisions: tools chosen one by one per agent, none for the general assistant (revised later: the user can choose some for it); every call asked, the hints of the server ignored; agreement for the session on the tool and not on its arguments, which change at each call; a failed server blocks the answer instead of removing its tools silently; nothing restarts by itself.

**MVP 3: multi-agent**: 3.1 agents CRUD + 6 presets (done); 3.2 worktrees per session (done); 3.3 parallel sessions + concurrency limit per provider (done); 3.4 plans and tasks (DAG, human approval) (done); 3.5 Reviewer on worktree diffs, comparison per agent, confirmed merge (done).

**MVP 4: extensibility**: 4.1 MCP stdio client (`rmcp`) with start, stop, exposed tools, activation per agent and Execute risk by default, then remote servers (HTTP, OAuth) and undoing the files of the project that a call changed (done); 4.2 ACP client (for Antigravity only, see §11); 4.3 routing by type of task, chosen in Agents and shown where it applies; no switch during a session (done); 4.4 OpenAI, Anthropic and Google connectors, official API key only (done, never tried with a real key); vault of secrets built into Kryn (done, added on 2026-12-16); 4.5 monitoring (provider metrics, `sysinfo`, PDH GPU) and Logs screen (done).

---

## 9. Risks

| # | Risk | Prob. | Impact | Mitigation |
|---|---|---|---|---|
| R1 | Windows 10 out of security support | Certain | Medium | WebView2 updated until 10/2028 at least; documented; code not specific to Windows 10 |
| R2 | Unreliable tool calling of local models | High | High | Filter by capability, strict validation of arguments, visible errors, round limit, reference model for acceptance |
| R3 | 12 GB of VRAM and parallelism | High | Medium | Concurrency limit per provider, shown; no promise of parallel inference |
| R4 | False sense of security (no sandbox) | Medium | High | Explicit notice in the interface, Ask by default, Critical always confirmed, Job Objects, filtered environment |
| R5 | Prompt injection through files or MCP | High | High | Permissions independent from the text of the model, MCP untrusted by default, delimited data |
| R6 | Diverging APIs (Ollama, LM Studio and OpenAI-compatible evolve) | Medium | Medium | Tolerant parsers (optional fields), fixtures of real answers, version shown by the connection test |
| R7 | ConPTY called directly (own unsafe code) | Low | Medium | Isolated in `terminal.rs`, tested with real shells |
| R8 | Long paths, antivirus and file locks on Windows | Medium | Medium | `core.longpaths`, worktrees under a short path, retries on `ERROR_SHARING_VIOLATION`, dedicated tests |
| R9 | Streaming performance in the WebView (re-renders) | Medium | Low | Grouped deltas, virtualisation of long conversations if measured necessary |
| R10 | Future migration to Tauri 3 | Medium | Medium | Thin Tauri layer (D1), no logic in `src-tauri` |
| R11 | Scope creep (11 screens, 4 MVPs) | High | High | One feature at a time, acceptance criteria, sidebar entries added only when they are real |

---

## 10. Approved decisions (2026-12-15)

1. **ACP** = *Agent Client Protocol* (Zed). Kryn is an ACP client (I1).
2. **Git command line** (D2): Git ≥ 2.40 is a requirement.
3. **Two SQLite databases** and project configuration in `.kryn/` (D3, I5).
4. **Plugins = MCP + declarative providers** (D5, I2).
5. **License**: permissive, dual `MIT OR Apache-2.0`.
6. **Language**: everything published is in English; the interface is translated (English and French to begin with).

---

## 11. Compatibility: providers and external agents

Goal (2026-12-15): work with Claude Code, Codex, Antigravity and API providers without breaking their terms. Official texts read on 2026-12-15; they change often, **to be read again before writing each connector**.

**Single rule**: Kryn never reads, stores or forwards a subscription token. One exception, decided on 2026-12-27: the token that OpenAI issues **to Kryn** through "Sign in with ChatGPT" (see "ChatGPT" below). Otherwise only two ways:
1. the user's official **API key**;
2. the **unmodified official agent**, installed and signed in by the user, started through its documented interface.

| Service | API key | Subscription, through the official agent | Forbidden |
|---|---|---|---|
| Anthropic | yes | yes: unmodified Claude Code, the user signs in themselves, no sign-in method removed. Starting it from a product requires accepting the *Commercial Terms*; neither name nor logo in our brand | offering Claude.ai sign-in in Kryn, sending requests with the credentials of a subscription |
| OpenAI | yes | yes for a local or open source application, with "Sign in with ChatGPT": directly (done) or through `codex app-server`. The sign-in built into Codex is only confirmed for applications that already use it (see below) | either one in a paid or hosted service without an agreement with OpenAI; taking the tokens of Codex |
| Google | yes (AI Studio) | yes: `agy acp` or `agy -p`, quoted as allowed uses | using Antigravity or Gemini CLI tokens in third-party software (account suspension) |
| OpenRouter, DeepInfra, Refuseless… | yes, OpenAI-compatible API | not applicable | — |

Sources: [Claude Code](https://code.claude.com/docs/en/legal-and-compliance), [Codex app-server](https://learn.chatgpt.com/docs/app-server), [Antigravity, clause 6](https://antigravity.google/terms), [FAQ](https://antigravity.google/docs/faq), [`agy acp`](https://antigravity.google/docs/cli/acp/), [Gemini CLI](https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/tos-privacy.md).

**OpenAI-compatible providers** (done; only Refuseless tried with a real key). Tools are offered if the server declares them, or if the user decides so for the model.
- OpenRouter (`https://openrouter.ai/api/v1`): `/models` gives `supported_parameters` (including `tools`) and `context_length` (checked).
- DeepInfra (`https://api.deepinfra.com/v1/openai`): `/models` gives the context but not the tools (checked): to be set per model.
- Refuseless (`https://api.refuseless.com/v1`): tools announced in their documentation. `/models` without a key returns a Cloudflare check; used with a real key, it worked, tools and a few MCP calls included.

**Antigravity: first version** (decided on 2026-12-27, terms read again that day). Clause 6 names the use made here: running the unmodified program through its supported interfaces, "such as wrapping it with a third-party user interface (e.g., via agent client protocol)". It forbids using its tokens in third-party software, using it "as a raw model proxy for an external agent loop", and sharing accounts. A violation can suspend Antigravity, not the Google account. Hence the choices of Kryn:
- `agy acp` and not `agy -p`; the program is never modified, its tokens never read, its approvals never skipped;
- it only answers messages written by the user, in conversations of its own, one at a time. Nothing of Kryn that works by itself can start it;
- turned off when added, the lightest thinking by default, the quota always in sight;
- its rules are its own, which Kryn says wherever it is chosen. Consequence: no undo, no protected folders and no masked secrets in these conversations.

How it works: [ARCHITECTURE.md](ARCHITECTURE.md), "Antigravity".

**ChatGPT: direct, not through Codex** (decided on 2026-12-27, pages of OpenAI read again that day). "Sign in with ChatGPT" gives an open source or locally hosted application a token to call the Responses API with the plan of the user. The same token could be handed to `codex app-server`. Kryn calls the API itself:
- the tools, approvals, protected folders, masked secrets, undo, MCP servers and agents of Kryn apply, as with any provider; nothing to install. In exchange, it is not the Codex agent;
- the exception to the single rule: Kryn keeps, renews and revokes a token. It is Kryn's own, in the vault, bound to the address of the API; that of Codex (`~/.codex`) is never read. The user can limit or disconnect Kryn in their ChatGPT settings;
- turned off when added. Nothing that starts or goes on by itself can use it: scheduled tasks, plans, duels, "Until it passes", titles;
- consequence: a paid or hosted version of Kryn would need an agreement with OpenAI, and the service is a preview that can change.

How it works: [ARCHITECTURE.md](ARCHITECTURE.md), "ChatGPT". What follows is about the other agents.

**Other external agents: paused** (decided on 2026-12-15). Driving these agents from another application is allowed under conditions that can change, and the account at risk is that of the user: the benefit is not worth it for now. A connector that cannot be tried with a real account would not be finished either. Instead, the integrated terminal (2.5) lets the user start `claude`, `codex` or another agent themselves, as in any terminal; Kryn sends it nothing and sees nothing of what it does. What follows is kept for a possible return.

Planned design: ACP client, except for Codex, whose documented interface is `codex app-server`. Consequence to show clearly: an external agent reads, writes and runs with **its own** rules. The controls of Kryn (secrets, diff, level) only apply to what the agent submits through the protocol.

**Codex: what was checked on 2026-12-15** (Codex 0.177.4, Windows 10, its sandbox not set up, no OpenAI account)
- Codex runs through `app-server` (JSON lines on stdin/stdout) with a local Ollama model and no account.
- With a scripted model server, 5 actions (read, read outside the project, write, network, patch) under 4 settings (`untrusted` or `on-request`, `read-only` or `workspace-write`): Codex asked in all 20 cases, and nothing was changed after a refusal. After an agreement the command or the patch was applied.
- A patch request does not hold the change itself: it is in the `item/started` event with the same item id.
- `acceptWithExecpolicyAmendment` proposes a lasting rule: Kryn should not offer it.
- Not checked: a set up Windows sandbox (Codex may then ask less often), MCP servers and hooks of the user's Codex configuration, resuming a thread, a real OpenAI account.

**Codex: ways to pay for the model**

| Way | Terms | Consequence |
|---|---|---|
| OpenAI API key, or local model | No subscription involved | Billed by use, or free |
| "Sign in with ChatGPT" (preview) | Documented by OpenAI for open source and locally hosted applications | OpenAI issues a token **to Kryn**, which must store, renew and revoke it: an exception to the single rule, accepted for direct use (see "ChatGPT"), not used with Codex. The user sees the application in their ChatGPT settings, can limit it or disconnect it |
| Sign-in built into Codex | "If you've built a local or open-source application […] you can continue using it", migration recommended; nothing clear for a new application | Not used as long as this is unclear |

Sources: [auth section of app-server](https://learn.chatgpt.com/docs/app-server), [plan usage for open source applications](https://developers.openai.com/siwc/token-sharing-open-source), [with app-server](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server), [preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations).

**Reuse of [t3code](https://github.com/pingdotgg/t3code)** (MIT, TypeScript): its recorded exchanges with real agents (Codex, Claude and others) can serve as test data, with its copyright notice. Its handling of agent processes and its checkpoints are read for ideas and rewritten in Rust. Its telemetry and its own sign-in flows are not reused: the ChatGPT one is written again from the pages of OpenAI.
