# Kryn

Open source, local-first desktop application to run and orchestrate AI agents
(local models first: Ollama, LM Studio, OpenAI-compatible servers). Windows only for now.

![The agent proposes a change to a file and waits for your decision](docs/screenshot.png)

> **Status: in development. MVP 1 to 4 done, except the use of external agents (paused).**
>
> What works today:
> - local projects with their git state;
> - Ollama, OpenAI-compatible servers, OpenAI, Anthropic and Google, turned on and off one by one: connection test, model list, runtime state;
> - chat sessions per project: streaming, stop, history, Markdown, attached text files, project
>   instructions (`.kryn/INSTRUCTIONS.md`), Markdown and JSON export;
> - generation parameters per model, default model, dashboard;
> - if the model can call tools, the agent lists, reads and searches the project. Reading a file that
>   holds secrets (`.env`, keys…) needs your agreement. File changes are proposed as a diff that you accept or refuse, and can undo later;
> - the agent runs commands, each one with your agreement; "Stop" ends them with everything they started;
> - your own terminals (PowerShell) in tabs, in the folder of the project. The agent has no access to them;
> - Git screen: changes, history, branches (create, switch), commit of the files you choose, after a
>   confirmation. The agent can look at the changes and propose a commit, always confirmed by you;
> - agents: six presets (Planner, Coder, Reviewer, Debugger, Researcher, Tester) that you can change, and
>   your own, each with its instructions, the tools it may use and, if you want, its model;
> - a session can work in its own copy of the project (Git worktree, its own branch). Only there, the
>   Autonomous level lets it change files without asking; commands still ask, except those you allowed;
> - several sessions at once, up to 4 side by side. Each provider has a limit of answers at the same time (1 by default
>   for a local server): the other sessions wait for their turn;
> - plans: an agent cuts your request into tasks, you change and approve them, then each one is done by an
>   agent in its own copy of the project, in the order of their dependencies. A Reviewer can read what
>   the others changed. You compare the results by agent, then merge the ones you choose into your branch, after a preview;
> - MCP servers (local programs or remote): you add them, choose which of their tools each agent may use, and confirm
>   the calls. The files of the project that a local one changed can be put back;
> - a model for each type of task (planning, code, review…), proposed for new sessions and plans;
> - a vault for API keys and other secrets, encrypted on your computer; each one is only given to the server it was entered for;
> - monitoring: load of the processor, memory and graphics card, requests, tokens, speed and errors of each model;
> - logs: every answer, tool call and event, with a filter for the problems;
> - interface in English, French, Spanish and Brazilian Portuguese.
>
> OpenAI, Anthropic, Google, OpenRouter, DeepSeek, DeepInfra and Refuseless can be set up with your own API key (not tried
> with a real key yet, only with simulated servers). Subscriptions (ChatGPT, Claude, Gemini) cannot be used.
> See [docs/DESIGN.md](docs/DESIGN.md) for the design and
> [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for what is really implemented.

Data is stored in `%APPDATA%\dev.kryn.app\` (`config.db`, `data.db`, `vault\`).

## Requirements (Windows 10/11, 64-bit)

| Tool | Tested version |
|---|---|
| Rust (MSVC toolchain) | ≥ 1.94 (pinned in `rust-toolchain.toml`: 1.98.1) |
| Visual Studio Build Tools (C++) | 2022 |
| Node.js / npm | 24 / 11 |
| Git | ≥ 2.40 (tested with 2.53): required, Kryn runs the `git` command line |
| WebView2 Runtime | installed by default; otherwise the installer adds it |

Optional: [Ollama](https://ollama.com) and/or [LM Studio](https://lmstudio.ai) for local models.

## Development

```powershell
npm install
npm run tauri dev     # starts the application (Vite + Tauri)
npm run check         # TypeScript check + frontend tests + clippy + Rust tests
npm run tauri build   # installer in target/release/bundle/nsis/
```

## Structure

- `src/`: React/TypeScript frontend (no direct access to the disk, the network or processes)
- `src-tauri/`: Tauri shell (IPC commands, no business logic)
- `crates/kryn-core/`: all the logic, testable without a WebView
- `docs/`: design (`DESIGN.md`) and current state (`ARCHITECTURE.md`)

## Adding a language

1. Copy `src/i18n/en.json`, translate it, and add it to `LANGUAGES` in `src/i18n/index.ts`.
2. Copy `src/i18n/fr.messages.json` (errors and messages of the Rust side), translate its values, and
   add it to `MESSAGES` in `src/i18n/messages.ts`.
3. Run `npm run check`: the tests list missing texts and variables.

## Known limitations

- Windows only: commands, terminals and API key storage are not written for macOS and Linux, where the application was never built.
- The installer is not signed: Windows SmartScreen warns before running it.
- Windows 10 no longer gets security fixes for consumers. WebView2 is still updated until at least October 2028.
- No system isolation of what agents run: Windows 10 Home has neither Windows Sandbox nor Hyper-V. Permissions are control points, not a sandbox.

## License

Either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, except for the parts taken from
other projects, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
