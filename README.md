# Dream Command

Dream Command runs coding agents on your own computer, one project folder at a time, and leaves you in charge of what they are allowed to do.

It is a desktop application. The window and the work stay on that machine. It is a Tauri 2 program: a Rust core and a React interface. You install it, open it, and choose one project. It does not host the agents, and it does not upload the project.

## How it works

The same window has six layouts: Command Center, Code & files, Focus chat, Timeline, Board, and Analytics. The project selector at the top is the only one. Command Center keeps a conversation and the work beside it. Code & files is files, a terminal, and the editor. Analytics shows counts that were actually recorded. Focus chat is a quiet conversation. Timeline and Board show work orders when Dream Studio has them.

An agent is a record you create. It names a provider, a model, instructions, and a gate profile. The providers are Claude, Codex, Grok, and Antigravity. Starting an agent runs that provider's command-line program on this computer. When the agent is allowed to edit, the session uses a worktree for that conversation. An agent can hand a task to another agent that is already registered in the same project. An agent that answers to nobody can also register a specialist that answers to it, with `register_agent`. An agent that already answers to someone cannot register a new agent by itself. A project with no agent can stand up one orchestrator, then that conversation registers the rest.

The person icon is an account profile for this computer. Each profile has its own sign-in directory for the command-line tools and its own keychain scope, so a work login and a personal login stay apart. Connections name the tools an agent may call. A connection secret can come from the keychain, an environment variable, Bitwarden, or 1Password. The value stays in the keychain. Skills you import are stored in the local agent database and can be equipped on an agent. The equipped text is added when that agent's session starts. The instructions you saved stay as you wrote them.

Dream Studio's database, when it is installed on this computer, is opened read-only. A change to Dream Studio is attempted only by running the `ds` command, and it counts only when a later read shows the change. The Audit view shows Dream Command's own log.

## Install

The current Windows build is 64-bit and expects the WebView2 runtime, which current Windows 11 already has.

Download `Dream.Command_0.2.0_x64-setup.exe` from this repository's Releases page and run it. `Dream.Command_0.2.0_x64_en-US.msi` is the same build. The installed program contains the interface. It does not need a development server.

## Build

Install Node.js, a stable Rust toolchain, and the Microsoft C++ build tools. From a checkout of this repository:

```
npm install
npm test
npm run tauri:dev
npm run tauri:build
```

`npm run tauri:dev` starts a development server and a debug program that loads the interface from that server. `npm run tauri:build` produces the installer under `src-tauri/target/release/bundle/`. Rust tests:

```
cargo test --manifest-path src-tauri/Cargo.toml
```

## License

Dream Command is licensed under the Apache License, Version 2.0. The terms are in the LICENSE file.

## Other repositories you can bring in

None of these are required to run Dream Command.

[Dream Studio](https://github.com/SeayInsights/dream-studio) is the system of record for projects and work orders. When it is installed with Dream Command, it reads that record and can ask `ds` to write a change.

Agent templates and skill templates are opened from Templates in the top bar. You choose a folder, JSON, Markdown, or other files there, then switch between the agent templates and the skill templates. A catalog folder becomes packages. When you build or edit an agent, you can start from a template and attach skills. A Markdown template that does not name a provider asks for one on that form.
