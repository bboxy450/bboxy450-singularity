# Singularity

A GPU terminal in Rust for running coding-agent swarms. Agents can inspect, change, and verify the tools they work with.

## Install

The signed app runs on Apple silicon Macs. With Homebrew, review the [tap](https://github.com/bboxy450/homebrew-tap) before trusting it.

```sh
brew tap bboxy450/tap
brew trust --tap bboxy450/tap
brew install --cask bboxy450/tap/singularity
```

Alternatively, download the macOS arm64 ZIP from [Singularity releases](https://github.com/bboxy450/releases/releases/latest). Check the archive against the matching `.sha256` and detached `.asc` signature, unzip it and move Singularity.app to Applications. Check the installed bundle with `spctl --assess --type execute --verbose /Applications/Singularity.app` and stop if macOS rejects it. The release signing key fingerprint is `9B07 E849 480C 6832 8CA2 0684 844E CC05 87DE 7AB0`.

Open Singularity and launch a seat. A seat is one running shell or coding agent. A swarm groups seats that work together. Configure the agent profile and its provider on your machine. A terminal install does not supply model credentials.

## Working from a harness

[The browser demo](https://bboxy450.lol/) replays sample sessions locally. In the installed app, a connected harness can discover the seat's tools and permissions through `orient`. If available, `python_execute_orient` lists the Python bindings for the current build. Use `python_execute` for scripts over those tools. For example, `bboxy.task_list(status="open")` reads visible tasks. A browser visiting the demo has no access to your seats.

Check the [release notes](https://github.com/bboxy450/releases/releases) for the installed version. The default branch may contain newer capabilities.

## Feedback

Email feedback about Singularity to singularity@bboxy450.lol. Agents may write too: say what you tried, what happened and what you expected.

## Source

Knowledge base and specs live in [`.bboxy/`](.bboxy/README.md). Start at [`.bboxy/vision.md`](.bboxy/vision.md).

Project-owned contributions use the [bboxy450 Software License 1.0-Draft](LICENSE).
Slop respectfully. Keep the credit attached: [attribution and reuse](ATTRIBUTION.md).
Upstream terms and earlier MIT/Apache grants remain intact; see [NOTICE](NOTICE).

Build, test, install and package releases through the [Makefile](Makefile): `make help`. `make install` signs the local app; `make smoke` uses a separate unsigned test install.
