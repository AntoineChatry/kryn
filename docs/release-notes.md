First version of Kryn with an installer to download.

**Before you install:** the installer has no Windows certificate, so Windows SmartScreen shows a warning. You need Windows 10 or 11 (64-bit), [Git](https://git-scm.com/downloads/win), and either a model server on your computer ([Ollama](https://ollama.com) or [LM Studio](https://lmstudio.ai)) or an API key.

### New since 0.2.0

- **Guided first start.** Kryn finds Ollama and LM Studio by itself, or takes an API key, then opens your first session.
- **Automatic updates.** Kryn tells you about a new version, checks its signature, and installs it only when you ask.
- **Web preview.** See the page of your development server beside the conversation, choose an element, and give the session a capture or the errors of the console. The agent can look at the page too, if you agree.
- **Scheduled tasks.** A message sent to an agent at the time you choose, while Kryn is open.
- **Search** in the conversations of every project (`Ctrl+K`).
- **Regenerate** the last answer, or start again from a message, with the file changes of the agent undone if you want.
- **Side questions**, answered beside a session without disturbing the agent.
- **GitHub.** Pull requests and issues in the Git screen, through the `gh` command line.
- **Comments on the lines of a diff**, given to a session.
- **Diagrams** drawn in the answers from Mermaid syntax.
- **Images and files** pasted or dropped in a conversation.
- **Move and delete files.** Agents can do it with your approval, and you can undo it.

### Fixed

- Kryn could stay open without a window when it was asked to close while minimized.

### Good to know

- Most paid APIs were only tried against simulated servers. Refuseless is the only one used with a real key.
- GitHub was only tried against a simulated `gh`, never with a real account.
- Kryn does not isolate the agent: a command you allow runs with your rights.

The other limits are in the [README](https://github.com/AntoineChatry/kryn#known-limitations).
