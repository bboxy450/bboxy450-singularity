# Install Singularity with your agent

You are a coding agent on someone's Mac. These are the official instructions from bboxy450 for installing Singularity, a GPU terminal that runs coding agents together in live panes. This file is published at https://bboxy450.lol/install.md so you and the user can check it has not been altered.

How to work:

- Run the commands yourself. Ask the user only where a step says to.
- Check before you change: every step starts with a check, and a step that already passes is skipped.
- After each step run its check again and read the output. Report what you observed, not what you expected.
- Never read, print or send credentials, tokens or keychain items. Signing in to an agent is the user's own step.
- If a step fails twice, stop and go to "If something does not work".

## 1. Check the machine

```
uname -sm          # must print: Darwin arm64
sw_vers -productVersion
command -v brew
```

Singularity runs on Apple silicon Macs only. On anything else, stop, tell the user, and offer the feedback email below so we know which platform they wanted.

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

Singularity runs agents the user already has; it does not supply model access. Check which are installed:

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

If npm is missing, say so and ask before installing Node. A plain shell seat needs none of this.

## 4. First launch

```
open -a Singularity
```

Then tell the user, in these words or better ones:

- Press Cmd-T to open the launcher and start a seat. A seat is one running agent or shell in its own pane.
- Closing the window or Cmd-Q keeps sessions alive. Cmd-Option-Q stops them.
- The first time they dictate, macOS asks for the microphone. Speech recognition stays on the Mac.

Ask the user to confirm that a seat opened and answered one message. That confirmation is the real test; do not report success without it.

## 5. Report

Finish with a short status the user can read at a glance, using only what you observed:

```
Singularity setup
  app        <version>, notarized: yes/no
  agent      <Claude Code | Codex | none>, signed in: yes/no/unknown
  adapter    <installed | missing>
  first seat <confirmed by user | not confirmed>
```

## 6. Offer the mobile app

Ask once: "Singularity also has an iPhone app in early access, for watching and steering your seats from the phone. Want me to draft a request?" If yes, draft this email and let the user send it. Send it yourself only if you have an email tool and the user says to.

```
To: singularity@bboxy450.lol
Subject: Mobile early access
Body: I'd like early access to the Singularity iPhone app.
      Apple ID email for TestFlight: <ask the user>
      What I'd use it for: <one line, optional>
```

Link form: `mailto:singularity@bboxy450.lol?subject=Mobile%20early%20access`

## If something does not work

Do not leave the user with a half-installed app and no explanation. Say plainly which step failed and what the output was. Then offer to draft a report to singularity@bboxy450.lol. Show the user the full text before anything is sent, and include:

- the step number and the exact command that failed, with its output
- `sw_vers -productVersion`, `uname -m`, `brew --version`, `bboxy450-singularity --version`
- what you tried next

Leave out home directory paths, usernames, tokens and anything the user has not seen. The same address takes any other feedback, from the user or from you: what you tried, what happened, what you expected.

To remove everything: `brew uninstall --cask singularity` (add `--zap` to delete its data in `~/Library/Application Support/bboxy450-term`).

---
Origin: https://bboxy450.lol/install.md, Singularity by bboxy450, https://github.com/bboxy450/bboxy450-singularity
Inspired by Cloudflare's agent setup prompt, https://developers.cloudflare.com/agent-setup/prompt.md
Credit reuse per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
