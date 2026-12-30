# Install Singularity with your agent

Help the person get to one working project session on their Mac. Keep a local shell usable when an agent cannot connect. Check before changing anything, skip completed steps and verify changes. Never collect secrets, inspect credentials, accept system permissions or start paid work on the person's behalf.

## 1. Check the machine

Run `uname -sm` and `sw_vers -productVersion`. The packaged download is for Apple silicon macOS. On another platform offer the source instructions below. Do not start a source build by default.

Check the installed app in Applications and the user's Applications folder, plus `command -v bboxy450-singularity`. Use an existing valid installation. Check Git for repository work and Python for scripts that need it. Check each executable separately. If a prerequisite is missing, explain which action needs it, offer its official installation path with permission and verify again. Never install a development toolchain just to try the sample.

## 2. Install the app

Offer the [official release](https://github.com/bboxy450/releases/releases/latest) or the existing Homebrew installation. Before trusting the [tap](https://github.com/bboxy450/homebrew-tap), explain the trust change and obtain consent. Skip completed steps.

```
brew tap bboxy450/tap
brew trust --tap bboxy450/tap
brew install --cask bboxy450/tap/singularity
```

For the ZIP, download the arm64 archive, its matching .sha256 and .asc from the same release. Verify with `shasum -a 256 -c <checksum-file>` and `gpg --verify <signature-file> <archive>` using the release signer fingerprint `9B07 E849 480C 6832 8CA2 0684 844E CC05 87DE 7AB0`. For [0.3.29](https://github.com/bboxy450/releases/releases/tag/singularity-v0.3.29) and [0.3.30](https://github.com/bboxy450/releases/releases/tag/singularity-v0.3.30) only, require Maksim Soltan’s signing fingerprint `B9AB DC57 8390 946B 71B6 C20C 3526 0570 98BA C1AD` instead. Stop on failed or unavailable verification. Offer the reviewed cask if GPG is unavailable. Unzip into a fresh directory and move the verified app to Applications without overwriting existing work.

Set APP to the actual bundle path. Check `spctl --assess --type execute --verbose "$APP"` before launch, then `"$APP/Contents/MacOS/bboxy450-singularity" --version`. Report the observed result. Stop on rejected trust checks. Never remove quarantine or override Gatekeeper.

## 3. Find the agent they already use

Use executable discovery only. Check the command in the chosen profile, especially if the app and the terminal see different PATHs. Do not read account files or overwrite profiles.

| Agent | Terminal command | Connector used by the harness |
|---|---|---|
| Codex | codex | codex-acp |
| Claude Code | claude | claude-agent-acp |
| Pi | pi | pi-acp and Pi |
| Gemini CLI | gemini | gemini --acp |
| Grok Build | grok | grok agent stdio |
| Antigravity | agy | agy acp |
| OpenCode | opencode | opencode acp |
| Oh My Pi | omp | omp --mode acp |
| Goose | goose | goose acp |

Prefer the person's explicit choice. If several are available, let them choose. With no agent, offer a shell or help install one chosen provider from its official instructions. Do not install all agents. Use the app's reviewed installation instructions for a missing connector. Only check npm and Node for a chosen npm recipe. Use an existing supported manager where possible. Verify the command is discoverable after installation. Never assume an installed executable means the person is signed in.

## 4. First launch

Open the verified bundle with `open "$APP"`. Tell the person how to open the launcher with Command-T, choose the project folder and start one seat, an agent or shell in its own pane. In agent setup, review the connector, check Details for login help and connect. If the provider requires login, let the person complete it directly. Codex uses `codex login` and Claude Code uses `claude auth login` when their CLIs are installed. Use the same provider profile. Continue independent checks while they sign in.

Offer the Explore project draft or suggest asking the agent to explain the README without making changes. Let the person review and send it. A provider request can consume quota. Report a first reply only if observed. An unverified reply is not a reason to block the terminal. Closing the window or Command-Q detaches. Command-Option-Q explicitly stops sessions.

## 5. What each feature needs

Only discuss the feature the person asks for. Check first, obtain consent for new software, permissions or charges, then verify.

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
  app        <version>, Gatekeeper accepted: yes/no        (or: built from source at <commit>)
  agent      <Claude Code | Codex | other | none>, signed in: yes/no/unknown
  adapter    <installed | missing>
  first seat <reply observed | unverified | shell only>
  features   <each one the user chose: ready | needs: ...>
```

## 7. Mobile on request

For iPhone early access, offer [a TestFlight request](mailto:singularity@bboxy450.lol?subject=Mobile%20early%20access). The person sends it.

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
