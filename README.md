<p align="center">
  <img src="docs/logo.svg" alt="Kryn logo" width="96">
</p>

<h1 align="center">Kryn</h1>

<p align="center">
  <b>Run AI agents on your own projects. Local models first. You approve every change.</b>
</p>

<p align="center">
  <a href="#license"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue"></a>
  <img alt="Platform: Windows 10/11" src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6">
  <img alt="Status: early development" src="https://img.shields.io/badge/status-early%20development-orange">
</p>

![An agent proposes a change to a file and waits for your decision](docs/screenshot.png)

Kryn is an open source desktop app for Windows. You open a project folder, pick a model, and give the work to an agent. The agent reads your code, proposes changes and runs commands. Each change comes as a diff that you accept or refuse.

Kryn works with models that run on your computer: Ollama, LM Studio, or any OpenAI-compatible server. You can also use a paid API with your own key.

> [!NOTE]
> Kryn is in early development and runs on Windows only. Read the [known limitations](#known-limitations) before you use it on important work.

## Why Kryn

- **Local first.** Kryn is made for models that run on your own computer. A paid API is optional.
- **You stay in control.** The agent asks before it runs a command. File changes are shown as a diff, and you can undo them later.
- **Several agents at once.** A session can work in its own copy of the project (a Git worktree, on its own branch). You compare the results and merge only what you want.
- **Plans.** An agent splits a big request into tasks. You edit and approve the tasks, then agents do them in order.
- **Duels.** Give the same request to 2 to 4 models, each in its own copy of the project. Your check command runs on each result, and you keep the one you prefer. Each project ranks its models from your choices.
- **Until it passes.** The agent works, Kryn runs your tests and gives it the failures, until they pass or a limit you set is reached.
- **Try again.** Regenerate the last answer, or start again from any of your messages, with the file changes of the agent undone if you want.
- **Scheduled tasks.** A message sent to an agent at the time you choose, once or on days of the week, while Kryn is open. A time missed is offered to you, never started late.
- **Updates.** Kryn tells you when a new version is published on GitHub and installs it when you ask, after checking its signature. The check can be turned off in the settings.
- **Your keys stay on your computer.** API keys are kept in an encrypted vault. Each key is only sent to the server it was saved for, and never to the model.

## Features

### Chat and models

- Chat sessions per project, with streaming answers, a Stop button and history. Sessions can be pinned, archived, or put to sleep until a time: they come back with a notification.
- Conversations without a project, for a question that needs none of your files: the agent has no folder and no command, only your skills and the MCP tools you chose for it. You can add such a conversation to a project later, and go on with its files.
- Search all the conversations (`Ctrl+K`), without case or accents: a result opens the session at the right message.
- Write to the agent while it works: it reads your message after its current step. Start a conversation again from any of your messages.
- Side questions: ask about the conversation in a panel beside it, without disturbing the agent. The model answers from what it already knows, without tools; the agent does not see it and only the number of tokens used is saved.
- `/compact`: the model summarizes a long conversation, and the next requests start from this summary instead of the old messages. They stay displayed, searched and exported, and you can remove the summary. Add what to keep after `/compact` if you want. Kryn proposes a summary when the conversation gets long (from 70% of the context or 100,000 tokens, to be changed in Settings).
- Slash commands: `/` lists message templates (`/review`, `/explain`, `/tests`, and your own in `.kryn/commands/<name>.md`) and actions such as `/check`. A template goes in the box, where you read and complete it before sending.
- Diagrams written in Mermaid syntax are drawn in the answers, by Kryn itself, without the Mermaid library: flowcharts, sequence, class, state and entity diagrams, pies, mindmaps, timelines and Gantt charts; the other types, and what Kryn does not read, stay as code.
- Folders outside the project, on your computer or a network share, that you let its agents read (Projects). They change files there only if you allow it, and Kryn asks each time.
- Write `@` and a few letters of a name in a message to attach a file of the project, or to point to a folder.
- Markdown answers, attached text files, images, and Word, Excel, PowerPoint or PDF files, of which the model gets the text, scans included (chosen, dropped on the conversation, or pasted, a screenshot for example), and export to Markdown or JSON, with the system prompt the agent got.
- What you write in a message box and have not sent is kept for each session, also after a restart.
- Project instructions in `.kryn/INSTRUCTIONS.md`, given to the agent. A button of the session opens them in Kryn, where you edit them.
- A gauge next to your message shows how full the context of the model is. Near the limit, old tool results are left out to make room.
- A model that writes the same passage again and again is stopped, and the answer says so. Only exact copies are recognised.
- Conversations with Antigravity, the coding agent of Google, through its own program and your account. It decides by its own rules when to ask: Kryn then shows you the change or the command, and you allow or refuse. Off by default: add it, then turn it on (see [Providers](#providers)).
- Generation settings per model, a default model, a preferred agent and model for each project, projects that only use local models, and a model for each type of task (planning, code, review...).
- An optional small model writes the titles of the sessions, proposes commit messages, and reviews commands at the Auto level.
- Estimated cost of each answer, from the prices you give for each model.

### Agents and tools

- You choose how many answers in a row an agent may give before it stops.
- An agent can give a task to another one, such as a review, and gets its answer. It can ask others in turn. You see the whole conversation and answer its questions in the same session.
- Write `@Reviewer` in a message to have this agent answer it, in the same conversation.
- Six ready-made agents: Planner, Coder, Reviewer, Debugger, Researcher and Tester. You can change them or create your own, each with its instructions, its tools, its icon and colour (or your own image) and, if you want, its model.
- If the model supports tool calls, the agent lists, reads and searches the files of the project, and looks at its images (PNG, JPEG, GIF, WebP) if the model reads them. Otherwise the session is a plain chat, and Kryn says so.
- The agent creates, edits, moves and deletes files (one at a time, not folders). Moves and deletions can be undone too.
- Reading a file that holds secrets (`.env`, keys...) needs your approval.
- The agent runs commands, each one after your approval. If you allowed one for the session, Kryn asks again when a script it names has changed, or when the agent has since written code that may delete files or start programs without showing it to you; it always asks for shells, deletions, code written in the command and places outside the project, and says why. "Stop" ends the command and everything it started.
- A **Check** button runs the command you chose for the project (its tests, its build...) in the folder of the session. A failure can be given to the agent, after you read it.
- **Until it passes**: Kryn runs that command, plays the tests of the page you tick (see Web preview), or both, by itself after each answer and gives the failure back to the agent, until it passes, the number of fixes you allowed is reached, or the same failure comes back three times. The end of the output goes to the model without you reading it first, and each fix costs tokens. Kryn tells you which tests the agent changed, as far as it sees them. A check that passes does not prove that the code is good. You can choose up to three models that take over, one after the other, when the one before is stuck: a local model can start and a paid one comes only if needed. Each receives the whole conversation. Closing Kryn ends the loop.
- A `.kryn/project.toml` file sets the environment of the commands (a conda environment, folders of PATH, variables). It applies once you approve its content, and again after each change.
- Skills: folders of instructions (`SKILL.md`, the format of Claude Code) that an agent loads only when the work matches. Yours work in every project, and you turn them on one by one. Those of a project are used once you approved them, and again after each change of their files.
- The agent reads a public web page (documentation, an issue...) at an address you give or that it found. Kryn shows you the whole address first, and you agree once or for this site in the session. It sends no cookie nor account, and refuses the addresses of your local network.
- The agent searches the web, without an account or a key, if you turn it on for it. Kryn shows you the search first, and you agree once or for the session. It uses the free service of [Parallel](https://parallel.ai), which may keep the searches and train AI models with them. If you prefer the search of an MCP server, leave it off: nothing is sent to Parallel.
- MCP servers (Model Context Protocol), local or remote: you choose which of their tools each agent may use, and you approve each call. Their prompts and resources can be put in your messages.

### Permission levels

Each session has a level:

- **Read only**: the agent cannot change anything.
- **Confirm** (default): the agent asks before each change and each command.
- **Accepted edits**: the agent changes the files of the project without asking, and you can undo each change. Deletions, secret files, protected folders (`.git`, `.vscode`, `.claude`...), MCP tools, commits and the commands you have not allowed for the session still ask. You can switch to it while the agent works.
- **Auto**: as Accepted edits, and a model you choose in Settings reviews the ordinary commands: it lets them run or asks you, with its reason. Fixed rules come first: what publishes, deploys, uses an address of the web or a dependency from outside the usual registries, and code the agent wrote that may delete files, always ask. The model can be wrong and nothing holds back a command once it runs: do not use it with access to production.
- **Autonomous**: only in a session with its own copy of the project. The agent changes files without asking. Commands still ask, except the ones you allowed for this project. Deletions, secret files and commits always ask.

### Parallel work and plans

- Several sessions at once, up to 8 side by side.
- Each provider has a limit of answers at the same time (by default 1 for a local server, 8 for the others). The other sessions wait for their turn. When a provider refuses because it is busy, Kryn asks it again by itself, up to 5 times.
- In a plan, each task runs in its own copy of the project, in the order of their dependencies. A Reviewer agent can read what the others changed. You compare the results and merge the ones you choose into your branch, after a preview.
- In a duel, 2 to 4 models get the same request, each in its own copy. A table compares the check, the files changed, the duration, the tokens and the estimated cost; you look at the changes and merge the one you keep. Local models take turns. The check command runs by itself there, on code the models wrote, and each paid model is billed. A check that passes does not prove that the code is good.
- A copy only holds what Git tracks. A command you set for the project (`npm install`...) prepares each new copy: in a terminal you see for the sessions you create, and before the work starts for the tasks of a plan and the contestants of a duel.
- The Projects screen lists the copies that no session uses any more, and deletes them after a warning if files would be lost.
- The Dashboard shows the sessions at work, with the agents they asked, and the plans under way.

### Files, Git and terminals

- A Files screen: the tree of the project, search by name, and the text of each file with its colours. You can edit it there (undo, find and replace), and Kryn asks before it replaces a file that changed on the disk meanwhile. You can also create, rename, move and delete files and folders: what you delete goes to the Recycle Bin.
- A Git screen: changes, history, branches (create, switch), commit of the files or blocks of changes you choose, merge conflicts resolved file by file, and sending to or bringing from the server (never forced, a merge only after a question).
- The agent can look at the changes and propose a commit. You always confirm it.
- Comments on the lines of a diff in the Git screen, given to a session in its message box: you read the message before sending it.
- Pull requests and issues of GitHub, through its command line (`gh`) and the account you signed in there: open ones, description, checks, changed files, comments and reviews; creation of a pull request from the current branch, after a question; and a button that puts an issue or a pull request in the message box of a session. Kryn never sees your token. Merging, reviewing and commenting stay on GitHub.
- Your own terminals in tabs (PowerShell, cmd or Git Bash), opened in the project folder and opened again at the next start (never their text), with a search in their text. Ctrl+click opens the addresses they display. Several lines are only pasted after a question. The agent has no access to them.
- Launch the commands of your project (`npm run dev`, `cargo run`, or your own) in one click, each in a tab. When a server writes its address, one more click opens it in the web preview.

### Web preview

- See the page of your development server beside any screen: type its address or just its port. You start the server yourself, with the Play button of the top bar for example.
- Back, forward, reload, and tablet or phone width.
- Choose an element with the mouse: its selector, HTML and main styles go to the message box of the session, with its source file or its components when the development build gives them. You read the message before sending it.
- Give the session a capture of the page as it is shown (for a model that reads images), or the errors of its console, with their place in your source files when the server gives source maps. Nothing of it leaves before you send the message.
- The agent can look at the page by itself: it changes the code, sees the result and the errors of the console, and corrects. It asks you first, for each site, once or for the session.
- The agent can also use the page to test its work: click, fill a form, press a key, scroll, answer a question such as “Are you sure?”, also inside frames. It can give the page a file of the project: Kryn asks each time, and refuses those that probably hold secrets. It asks for each action, or once for all those on a site for the session, and shows you the element and the text. It does not take the keyboard while you write in Kryn.
- Keep what the agent did in the page as a test, with the texts the page must show at the end. One click plays it again, without a model and so without tokens, and shows the step that fails. When in doubt about an element, it stops instead of clicking another one.
- The page has no access to Kryn, and downloads are refused.

### Monitoring and logs

- CPU, memory and GPU load.
- Requests, tokens, speed and errors of each model.
- Logs of every answer, tool call and event, with a filter to show only problems.

### Interface

- In English, French, Spanish and Brazilian Portuguese.
- Themes: night, graphite, light, or that of Windows.
- Your own layout: hide and reorder the screens of the menu and the blocks of the Dashboard, hide the buttons of the top bar, choose the screen at startup and the side of each panel (menu, terminal, web preview, list and details of the sessions).
- Keyboard shortcuts, which you can change in Settings.
- Windows notifications when an answer ends, fails or waits for you, while Kryn is not in front.

## Providers

| Type | Supported |
|---|---|
| On your computer | Ollama, LM Studio, any OpenAI-compatible server |
| Paid API, with your own key | OpenAI, Anthropic, Google |
| Your ChatGPT plan | ChatGPT (OpenAI), signed in from Kryn |
| Agent program | Antigravity (Google), installed and signed in by you, 1.5.31 or newer |
| Paid API through the OpenAI-compatible connector | OpenRouter, DeepSeek, DeepInfra, Refuseless, and others |

Turn each provider on or off. Kryn tests the connection and lists the models. Only the providers you turn on are contacted.

Refuseless was used with a real key, tools and MCP tools included. The other paid APIs were only tried against simulated servers. Chat subscriptions cannot be used, except those of ChatGPT and Antigravity: the others need an API key.

**ChatGPT** uses the GPT models with your ChatGPT plan, without an API key: add it, then click "Continue with ChatGPT" and sign in on the page of OpenAI. Kryn keeps the access that OpenAI gives it in its vault, and has it withdrawn when you sign out. Your messages count in the limits of your plan. Scheduled tasks, plans, duels, "Until it passes" and automatic titles never use it. Only tried against a simulated server for now: with a free account, the page of OpenAI says that the plan does not include it.

**Antigravity** answers in conversations of its own, only to the messages you write: scheduled tasks, plans, duels and "Until it passes" never start it. Kryn uses its official program and never reads your account. What is left of your quota is shown next to the message. Its [terms](https://antigravity.google/terms) apply, and Google may use the exchanges to improve its products unless you turn that off in its settings.

## Install

Download `Kryn_<version>_x64-setup.exe` from the [latest release](https://github.com/AntoineChatry/kryn/releases/latest) and run it.

This page describes the current code: some features come after 0.3.0 and will be in the next release.

The installer has no Windows certificate, so Windows SmartScreen shows a warning before it runs. Windows Defender may also block Kryn at its first run: see the [known limitations](#known-limitations). After that, Kryn tells you when a new version is out.

You can also build the installer from source:

```powershell
npm install
npm run tauri build   # installer in target/release/bundle/nsis/
```

### Requirements (Windows 10/11, 64-bit)

To run Kryn:

- **Git** 2.40 or newer (tested with 2.53). Kryn uses the `git` command line.
- Optional: [GitHub CLI](https://cli.github.com) (`gh`, written for 2.94), signed in with `gh auth login`, for pull requests and issues.
- **WebView2 Runtime**. It is installed by default on Windows 10/11. If it is missing, the installer downloads it.
- A model server ([Ollama](https://ollama.com), [LM Studio](https://lmstudio.ai) or any OpenAI-compatible server), or a paid API key.

To build Kryn:

| Tool | Version |
|---|---|
| Rust (MSVC toolchain) | 1.94 or newer (pinned in `rust-toolchain.toml`: 1.98.1) |
| Visual Studio Build Tools (C++) | 2022 |
| Node.js / npm | 24 / 11 (tested) |

## Getting started

The first time, Kryn shows three steps:

1. **A model.** Kryn looks for Ollama and LM Studio on your computer: start one of them before, or enter the API key of an online provider ("Other…" takes any OpenAI-compatible address).
2. **A folder**, that of your project. You can also go on without one.
3. **A first request.** The agent asks you before each change and each command.

You can skip them, and do the same later in **Providers**, **Projects** and **Sessions**.

## Your data

Everything Kryn saves stays on your computer, in `%APPDATA%\dev.kryn.app\` (`config.db`, `data.db`, `vault\`). The key of the vault is in the Credential Manager of Windows, unless you move it. Captures of the web preview and pasted images are kept for a day, or as long as a message not sent yet has them, in `%LOCALAPPDATA%\dev.kryn.app\captures\`.

**Settings › Data** saves your conversations, projects, agents and settings in one file, and restores it, also on another computer. The API keys are not in it, and it is not encrypted. By itself, Kryn makes a backup before a restoration and when its version changes (the last 3 are kept), in the `backups` folder. Turn on the **daily backup** to have one each day Kryn is open, in the folder you choose, on another drive for example: one is kept for each of the last 7 days that have one, and the top bar says when one could not be made.

With a paid API, what the agent reads and writes is sent to that provider, also from the folders outside the project that you add in Projects. With a model on your computer, it stays local, except with the cloud models that Ollama also offers: those run on its servers. To be sure, tick **Local models only** for a project in Projects: Kryn then refuses remote providers and these cloud models everywhere in it. It cannot tell if another local server passes requests on to a remote one. The web searches, addresses, commands and MCP servers you allow can still send data out, in such a project too.

## Known limitations

- **Windows only.** Commands, terminals and key storage are only written for Windows. Kryn was never built on macOS or Linux: [help is welcome](#help-wanted-a-linux-version) for Linux.
- **The installer has no Windows certificate.** Windows SmartScreen warns before running it.
- **Windows Defender may block Kryn 0.3.0.** On our own computer, it quarantined `kryn.exe` at the first run as `Trojan:Win32/Bearfoos.A!ml`, a verdict of its machine learning. We believe it is a false positive and sent the file to Microsoft, which has not answered yet. If you would rather not take the risk, wait for the answer or build Kryn from source.
- **Updates only tried against a local server.** 0.3.0 is the first version published: no installed copy was updated from GitHub yet.
- **Most paid APIs not tested with real keys.** Only Refuseless was used with a real key (tools and MCP tools included); the others were only tried against simulated servers.
- **GitHub not tested with a real account.** Pull requests and issues were only tried against a simulated `gh`.
- **In the web preview, agents click and type by simulation**: a few pages may ignore it, and a file can only be given to a file field, not dropped on the page. A frame of another site is asked for apart. A click has real effects, so Kryn asks first. They get no image while the window of Kryn is minimized. The agents you made or that came with Kryn need the tools `web_preview` (look) and `web_preview_act` (act) ticked; the assistant has them. Cookies and sign-ins are lost when it closes. It was only tried on small React, Vue and Svelte projects made with Vite.
- **The web search depends on a free service** (Parallel): its limit is not published, and it may change or stop. Tick `search_web` in Agents to use it, also for the assistant. The Researcher that came with Kryn is told that it has no internet access: change its instructions too.
- **Web pages are only read**: no sign-in, and no text for the pages built by scripts. The agents you made or that came with Kryn need the tool `read_web_page` ticked; the assistant has it.
- **Antigravity is a first version**, only tried with a few short messages on the real program. It works with its own rules: Kryn shows what it asks, but its protected folders, masked secrets and undo do not apply to it. Other agent programs (Claude Code, Codex) are not run by Kryn for now.
- **No subscriptions**, except ChatGPT and Antigravity (through its own program). Everything else takes API keys.
- **No sandbox.** Approvals let you stop an action before it runs. They do not isolate the agent: a command you allow runs with your rights.
- Windows 10 no longer gets security fixes for consumers. WebView2 is still updated until at least October 2028.

The full list is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Help wanted: a Linux version

We have no Linux computer to build Kryn and try it on, so help is welcome. Nothing was compiled there yet. This is what we know is missing, from reading the code:

1. **Programs.** Outside Windows, `crates/kryn-core/src/process.rs` refuses to start any: no commands, no project check, no commits, no `gh`, no local MCP servers. `tools/command.rs` only looks for `.exe`, `.cmd` and the like.
2. **Keys.** `secrets/keychain.rs` only knows the Credential Manager of Windows: it needs the keyring of the system.
3. **Files.** A changed file would lose its permissions (`tools/write.rs`), and some names that are valid on Linux are refused (`paths.rs`).
4. **Terminals.** `terminal.rs` only knows the shells of Windows: it needs a Linux pseudo-terminal and the shell of the user.
5. **Tests.** 11 test modules only run on Windows.
6. **Web preview.** It needs another way to show the page under Wayland, to capture it and to read the errors of its console. It can stay hidden at first.
7. **Smaller parts.** Files pasted from the clipboard, and the graphics cards of the Monitoring screen.
8. **Package.** An AppImage, and its entry in `latest.json` for the updates.

The first step is to compile it and open the window. Open an issue to say what you start on, or what stops you.

## Documentation

- [docs/DESIGN.md](docs/DESIGN.md): the plan and the reasons behind it.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): what is implemented today, the tests and the known limitations.

## Development

```powershell
npm install
npm run tauri dev     # starts the app (Vite + Tauri)
npm run check         # TypeScript check + frontend tests + clippy + Rust tests
npm run tauri build   # installer in target/release/bundle/nsis/
```

### Project layout

- `src/`: React/TypeScript frontend. It has no direct access to the disk, the network or processes.
- `src-tauri/`: Tauri shell (IPC commands, no business logic).
- `crates/kryn-core/`: all the logic, testable without a WebView.
- `docs/`: design and current state.

### Adding a language

1. Copy `src/i18n/en.json`, translate it, and add it to `LANGUAGES` in `src/i18n/index.ts`.
2. Copy `src/i18n/fr.messages.json` (errors and messages of the Rust side), translate its values, and add it to `MESSAGES` in `src/i18n/messages.ts`.
3. Run `npm run check`: the tests list missing texts and variables.

## License

Either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option, except for the parts taken from other projects, listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
