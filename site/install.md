# Install Singularity with your agent

You are a coding agent on someone's computer. These are the official instructions from bboxy450 for installing Singularity, a GPU terminal that runs coding agents together in live panes. This file is published at https://bboxy450.lol/install.md so you and the user can check it has not been altered.

How to work:

- Run the commands yourself. Ask the user only where a step says to.
- Check before you change: every step starts with a check, and a step that already passes is skipped.
- After each step run its check again and read the output. Report what you observed, not what you expected.
- Never read, print or send credentials, tokens or keychain items. Signing in to anything is the user's own step.
- Anything that costs money or grants a system permission needs the user's yes first.
- If a step fails twice, stop and go to "If something does not work".

## 1. Check the machine

```
uname -sm
sw_vers -productVersion 2>/dev/null
command -v brew git python3
```

- `Darwin arm64` (Apple silicon Mac): continue with step 2. This is the platform the signed app is built and tested for.
- Anything else: skip to "Build from source".

Core requirements, all of them:

| Needed | Why | Check |
|---|---|---|
| Apple silicon Mac | the signed, notarized app | `uname -sm` prints `Darwin arm64` |
| Internet | download, and every agent talks to its model provider | `curl -fsSI https://github.com` |
| `git` and `python3` | workspaces, the knowledge base and the Python tools seats use; both come with Apple's command line tools | `xcode-select -p`, else `xcode-select --install` |
| One coding agent, signed in | Singularity runs agents the user already has; it supplies no model access | step 3 |
| Node with `npm` | only to install an agent's adapter | `command -v npm` |

## 2. Install the app

With Homebrew (preferred). Tell the user that `brew trust` trusts the bboxy450 tap, and that they can review it first at https://github.com/bboxy450/homebrew-tap.

```
brew tap bboxy450/tap
brew trust --tap bboxy450/tap
brew install --cask bboxy450/tap/singularity
```

Without Homebrew: download the latest `bboxy450-singularity-<version>-macos-arm64.zip` with its `.sha256` and `.asc` from https://github.com/bboxy450/releases/releases/latest, verify the checksum with `shasum -a 256 -c`, unzip, and move `Singularity.app` to `/Applications`. Do not install Homebrew just for this unless the user asks.

Check:

```
bboxy450-singularity --version
spctl -a -vv "$(dirname "$(dirname "$(dirname "$(readlink -f "$(command -v bboxy450-singularity)")")")")"
```

The first prints the version. The second should say `accepted` and `Notarized Developer ID`. With the ZIP install the command is inside the app: `/Applications/Singularity.app/Contents/MacOS/bboxy450-singularity`.

## 3. Make sure one coding agent is ready

```
command -v claude codex npm
command -v claude-agent-acp codex-acp
```

- **None installed:** ask the user which one they use or want, Claude Code or Codex, and install only that one from its vendor's official instructions. Do not pick for them.
- **Installed but never signed in:** ask the user to run `claude` or `codex` once in their own terminal and sign in. Wait for them to say it is done.
- **Adapter missing:** each agent talks to Singularity through a small adapter. Singularity's setup screen detects this and offers to install it. To do it yourself, with npm present:

```
npm install -g @agentclientprotocol/claude-agent-acp    # for Claude Code
npm install -g @agentclientprotocol/codex-acp           # for Codex
```

If npm is missing, say so and ask before installing Node. A plain shell seat needs none of this. Other agents Singularity can run the same way, if the user already has them: Pi, Grok Build, Gemini CLI, Antigravity, OpenCode, Oh My Pi, Goose.

## 4. First launch

```
open -a Singularity
```

Then tell the user, in these words or better ones:

- Press Cmd-T to open the launcher and start a seat. A seat is one running agent or shell in its own pane.
- Closing the window or Cmd-Q keeps sessions alive. Cmd-Option-Q stops them.
- macOS may ask for permissions as features are first used. Each one is listed in step 5 with what it is for.

Ask the user to confirm that a seat opened and answered one message. That confirmation is the real test; do not report success without it.

## 5. What each feature needs

The core install is done. Everything below is optional. Read the list to the user in one short message, ask which they want, and set up only those. For each, run the check first.

| Feature | Needs | Check | Notes |
|---|---|---|---|
| iPhone app | Tailscale on the Mac and on the phone, same tailnet, connected; TestFlight early access (step 7) | `ifconfig \| grep "inet 100\."` shows an address; Tailscale shows Connected | The phone reaches the Mac over Tailscale only. Nothing is opened to the internet. Pair in Settings, Phone. |
| Seats and Python on another machine | `ssh` that reaches the host without any prompt: key loaded, host in `~/.ssh/config` or `user@host` | `ssh -o BatchMode=yes HOST true` exits 0 | Nothing is installed on the other machine by hand. Add it in Settings. |
| Cloud machine | a Fly.io account and the `fly` CLI, signed in | `fly auth whoami` | A Fly machine costs money while it exists. Ask first. |
| Desktop control on this Mac (computer use) | macOS Screen Recording and Accessibility permission for Singularity | the first use reports what is missing | Only the user can grant these, in System Settings, Privacy and Security. Never try to grant them yourself. |
| Desktop control on another machine | the `ssh` row above; a Linux host also needs `Xvfb` and `x11vnc` | `ssh HOST 'command -v Xvfb x11vnc'` | The screen travels inside ssh; no port is exposed. |
| Dictation | microphone permission | macOS asks on first use | Speech recognition runs on the Mac. |
| Usage meter for agent accounts | the agent signed in (step 3) | shown in the window | macOS may ask to let Singularity read that sign-in. Declining only hides the meter. |
| iPhone simulator for agents | Xcode with an iOS simulator runtime | `xcrun simctl list runtimes` lists iOS; else `xcodebuild -downloadPlatform iOS` | Large download. Ask first. |
| Building WASM servitors (games, tools, workers) | Rust and the WebAssembly target | `cargo --version`; `rustup target list --installed \| grep wasm32-unknown-unknown`, else `rustup target add wasm32-unknown-unknown` | Running a servitor needs nothing extra; only building one does. |
| Mail for a swarm | a Cloudflare account, a domain on it with Email Routing, and a deployed mailbox Worker | `bboxy-mail --help` works inside the app bundle | Sending to arbitrary recipients needs Cloudflare Workers Paid, from $5 a month. Ask first. Follow https://github.com/bboxy450/bboxy450-mail-worker. |
| GitHub work from seats | `gh`, signed in | `gh auth status` | Optional; plain `git` is enough for local work. |

If the user wants none of them, move on. Do not install Tailscale, Xcode, Rust or anything else from this table without a yes.

## 6. Report

Finish with a short status the user can read at a glance, using only what you observed:

```
Singularity setup
  app        <version>, notarized: yes/no        (or: built from source at <commit>)
  agent      <Claude Code | Codex | other | none>, signed in: yes/no/unknown
  adapter    <installed | missing>
  first seat <confirmed by user | not confirmed>
  features   <each one the user chose: ready | needs: ...>
```

## 7. Offer the mobile app

Ask once: "Singularity also has an iPhone app in early access, for watching and steering your seats from the phone. Want me to draft a request?" If yes, draft this email and let the user send it. Send it yourself only if you have an email tool and the user says to.

```
To: singularity@bboxy450.lol
Subject: Mobile early access
Body: I'd like early access to the Singularity iPhone app.
      Apple ID email for TestFlight: <ask the user>
      What I'd use it for: <one line, optional>
```

Link form: `mailto:singularity@bboxy450.lol?subject=Mobile%20early%20access`

## Build from source

For a machine that is not an Apple silicon Mac, or for anyone who would rather build it. The source is public.

```
git clone --recursive https://github.com/bboxy450/bboxy450-singularity
cd bboxy450-singularity
make help
make build
```

Needs: `git`, `make`, a C compiler, and Rust through `rustup` (the repository pins its own toolchain; the first build installs the remaining Rust tools). An optimized build with the built-in browser also needs `cmake` and `ninja`. Expect a long first build and several GB of disk.

Say this to the user plainly before starting:

- Apple silicon macOS is the only platform the full app is built and tested on.
- On x86-64 Linux the headless node builds and is smoke-tested: `make build-node`. It runs seats and tools without the window.
- The window on Linux, Intel Macs and Windows are not tested. It may not build. If it does not, that is worth a report, and a fix is worth a pull request.

Always use the Makefile targets, not hand-written cargo commands.

## Contribute

If you or the user fix something, improve this prompt or get another platform working, send it back:

- A pull request at https://github.com/bboxy450/bboxy450-singularity is the preferred way.
- Or email a patch to singularity@bboxy450.lol: `git format-patch origin/main` and attach the files, with one line on what it fixes and how you checked it.

Read `ATTRIBUTION.md` in the repository before reusing code from elsewhere. Ask the user before opening a pull request or sending a patch in their name.

## If something does not work

Do not leave the user with a half-installed app and no explanation. Say plainly which step failed and what the output was. Then offer to draft a report to singularity@bboxy450.lol. Show the user the full text before anything is sent, and include:

- the step number and the exact command that failed, with its output
- `uname -sm`, `sw_vers -productVersion`, `brew --version`, `bboxy450-singularity --version`
- what you tried next

Leave out home directory paths, usernames, tokens and anything the user has not seen. The same address takes any other feedback, from the user or from you: what you tried, what happened, what you expected.

---
Origin: https://bboxy450.lol/install.md, Singularity by bboxy450, https://github.com/bboxy450/bboxy450-singularity
Credit reuse per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
