# bboxy450-singularity · Credit reuse accurately
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
# Design goals, not assertions of verification.
intent = {
    "TermFirehose": (
        "Feed repeatable bursts of terminal output into a PTY so rendering changes can be compared.",
        "Keep scene content stable across runs so a throughput gain cannot hide dropped output.",
    ),
    "Audio": (
        "Turn microphone input into text an agent or editor can use.",
        "Keep recognition behind the selected backend and surface unavailable local engines.",
    ),
    "Cef": (
        "Let a seat inspect and drive an embedded web page through DevTools.",
        "Isolate browser state and keep browser prompts out of unattended runs.",
    ),
    "Code": (
        "Let agents locate definitions and read just the relevant source ranges.",
        "Bound returned material and keep ordering consistent across local and MCP calls.",
    ),
    "Den": (
        "Turn hand-editable specifications into checked records, dependency graphs and finite models.",
        "Keep inert links distinct from inputs and state the bounds of each check.",
    ),
    "DesktopNotificationsLinux": (
        "Give Linux callers an explicit answer when native alerts are unavailable.",
        "Never report that a notification reached the desktop through this placeholder.",
    ),
    "DesktopNotificationsMacos": (
        "Deliver a desktop alert through macOS and route its response back to the application.",
        "Preserve the notification identifier across the native callback.",
    ),
    "DesktopNotificationsWindows": (
        "Keep Windows builds usable before a native notification backend exists.",
        "Return an unsupported result so callers can choose another delivery path.",
    ),
    "DesktopNotifications": (
        "Connect a desktop alert to the action that should handle its response.",
        "Keep stable identifiers independent of the platform backend.",
    ),
    "HarnessWakeUp": (
        "Wake the intended harness through its own protocol when work arrives.",
        "Fence delayed work by generation and distinguish a successful write from a model reply.",
    ),
    "KeychainFile": (
        "Give the caller a private file location for key material on machines without a keychain.",
        "Restrict file access to the owner and make the absence of passphrase protection explicit.",
    ),
    "KeychainMacos": (
        "Look up existing credentials without interrupting the person using the Mac.",
        "Keep reads noninteractive and leave stored entries unchanged.",
    ),
    "KeychainWindows": (
        "Keep identity files private to the intended Windows account.",
        "Enforce ownership at the Windows permissions boundary.",
    ),
    "Keychain": (
        "Route identity operations to the custody backend chosen by the caller.",
        "Do not silently move keys between backends when one is unavailable.",
    ),
    "KittyGraphics": (
        "Assemble image chunks and locate their placements inside a terminal grid.",
        "Keep image identity separate from placement so deleting one placement preserves other uses.",
    ),
    "SeatKeys": (
        "Decide offline whether a signed grant still authorizes a seat.",
        "Account for revocations and root changes before accepting a grant.",
    ),
    "ServitorKit": (
        "Take a new servitor from a working example to a checked cartridge.",
        "Make template errors and build failures visible before launch.",
    ),
    "Servitor": (
        "Let a small Rust guest draw and exchange messages with its host.",
        "Keep the guest independent of the desktop and of the Rust standard library.",
    ),
    "Svg": (
        "Convert vector artwork into reusable drawing and text primitives.",
        "Bound scene complexity before handing geometry to the renderer.",
    ),
    "TermDesktopCore": (
        "Describe desktop actions and lifecycle changes in terms portable clients can understand.",
        "Keep platform object lifetimes outside these contracts.",
    ),
    "TermDesktopMacos": (
        "Translate AppKit events and window operations into shared desktop actions.",
        "Confine native handles and callbacks to the macOS backend.",
    ),
    "TermDesktop": (
        "Offer one entry point for application code to request desktop services.",
        "Expose unavailable features without leaking platform types into callers.",
    ),
    "TermRemote": (
        "Carry terminal operations and observations between a client and a remote supervisor.",
        "Keep message boundaries explicit and session ownership at the supervisor.",
    ),
    "TermWasm": (
        "Run contract plugins compiled for WASI behind the Singularity plugin interface.",
        "Keep protocol output separate from diagnostics and expose only intended host resources.",
    ),
    "Term": (
        "Give an operator one place to see terminals, follow agents and direct work.",
        "Let a view detach while the session owner keeps running.",
    ),
    "Tlc": (
        "Explore small specifications in Rust and compare the result with the reference checker.",
        "Report unsupported semantics and incomplete exploration explicitly.",
    ),
    "Usage": (
        "Show machine pressure and account consumption without slowing down the desktop.",
        "Bound sampling and distinguish missing observations from zero use.",
    ),
    "Wallet": (
        "Let a swarm spend within an allowance delegated by its owner.",
        "Check the applicable authority and amount before submitting a transfer.",
    ),
    "Wasm": (
        "Keep an interactive cartridge running independently of its authoring turn.",
        "Limit communication to granted ports and give the host a way to stop the instance.",
    ),
    "Book": (
        "Exercise document layouts and native widgets in repeatable scenes.",
        "Use comparable inputs for visual checks so layout drift is visible.",
    ),
    "TermCore": (
        "Reconstruct a terminal screen from a stream of bytes and resume it from a checkpoint.",
        "Preserve partial parser state across input boundaries.",
    ),
    "Doc": (
        "Turn Markdown into readable, selectable blocks on the retained desktop.",
        "Share text measurement with painting so selections follow the visible text.",
    ),
    "Mermaid": (
        "Give document views positioned nodes, labels and connectors for flowcharts and sequence diagrams.",
        "Return geometry in diagram coordinates and leave fonts, colors and painting to the caller.",
    ),
    "TermMux": (
        "Keep sessions alive and route work, messages and knowledge requests between seats.",
        "Reject stale owners and distinguish storage, delivery and acknowledgement.",
    ),
    "TermPluginFixture": (
        "Give host tests a controllable plugin peer with predictable responses.",
        "Keep test behavior out of production providers.",
    ),
    "TermPluginSdk": (
        "Let a Rust plugin expose its capabilities and serve MCP calls over standard streams.",
        "Keep human diagnostics off the protocol stream.",
    ),
    "Plugin": (
        "Define what a provider offers so hosts can discover compatible operations.",
        "Keep the shared contract independent of how the provider runs.",
    ),
    "TermProto": (
        "Describe the viewport and changes a graphical client needs from session logic.",
        "Keep wire data independent of GPU and native window objects.",
    ),
    "Render": (
        "Shape terminal text and compose retained layers into a GPU frame.",
        "Keep drawing aligned to cell and glyph positions supplied by the layout.",
    ),
    "Rt": (
        "Move I/O work off the interface thread and return results in bounded batches.",
        "A slow consumer must not block the desktop event loop.",
    ),
    "HarnessHost": (
        "Own child terminals and keep recent output available to reconnecting clients.",
        "Fence old clients and bound retained output even when nobody is watching.",
    ),
    "UiCore": (
        "Compute cockpit layout and interaction state independently of the operating system.",
        "Keep hit regions and visible placement tied to the same layout data.",
    ),
    "Ui": (
        "Turn design tokens and component states into consistent controls.",
        "Resolve styles from shared tokens so state changes stay coherent across views.",
    ),
    "YarnMacros": (
        "Translate declarative orchestration into code the compiler can check.",
        "Surface invalid wiring during expansion or compilation.",
    ),
    "Yarn": (
        "Coordinate asynchronous work through explicit reactor state without a standard library.",
        "Keep transitions inspectable and scheduling decisions explicit.",
    ),
    "ServitorPrecompile": (
        "Prepare a Wasmtime module ahead of time for the firmware experiment.",
        "Match the compiled artifact to the runtime and target that will consume it.",
    ),
    "ServitorUefi": (
        "Exercise a servitor in firmware before an operating system starts.",
        "Keep firmware boot requirements distinct from the Linux live desktop.",
    ),
    "TermDataSourceGitkb": (
        "Expose existing GitKB documents and tasks through the data source interface.",
        "Preserve source identity when returning records from different origins.",
    ),
    "TermEventSinkWasm": (
        "Deliver Singularity events to a cartridge so it can react independently of a viewer.",
        "Route input through the configured port and keep plugin failures local.",
    ),
    "Verification": (
        "Connect Singularity model claims to observable behavior in the running implementation.",
        "Record checked bounds and exercise broken controls alongside positive witnesses.",
    ),
    "Harness": (
        "Run an agent turn once and let multiple frontends reconstruct it from recorded events.",
        "Replay recorded outcomes without repeating tool effects.",
    ),
    "HarnessPluginImsorrydave": (
        "Review a possible refusal and decide whether a configured alternative should retry the request.",
        "Limit retries to listed alternatives and keep the original reply inspectable.",
    ),
    "HarnessChecks": (
        "Test harness protocol, execution and recovery guarantees against their models.",
        "Distinguish a bounded model result from an observed provider or tool interaction.",
    ),
    "System": (
        "Trace a role from a Den record through execution, durable state and the visible desktop.",
        "Keep authority with the host and make every view replaceable.",
    ),
    "Prompt": (
        "Give a builder the exact inputs and checks needed to reconstruct this snapshot.",
        "Label inferred behavior and report every missing input or mismatched digest.",
    ),
}
