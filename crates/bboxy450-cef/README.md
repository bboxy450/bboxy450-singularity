# bboxy450-cef

Chromium for bboxy450, through the Chromium Embedded Framework
([CEF](https://github.com/chromiumembedded/cef), via
[tauri-apps/cef-rs](https://github.com/tauri-apps/cef-rs)).

- `defaults`: the one place our Chromium settings live. Windowless (offscreen)
  rendering, a private cache root, no remote-debugging port, the process's own
  arguments ignored, and the switches that keep Chromium from touching the
  login Keychain or phoning home.
- `cdp`: a Chrome DevTools Protocol client with no I/O: it numbers requests,
  encodes them, and matches every reply to exactly one request. It builds and
  tests without Chromium.
- `engine` (feature `engine`): applies the defaults to CEF and passes CDP bytes
  to and from a browser. Only this feature brings Chromium into a build.

Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md

## Video on macOS

Open X or Twitter in a fresh seat browser. When Google Chrome is installed in
`/Applications`, the pane uses its H.264/AAC decoder through a private headless
process and the same in-app frame stream. A new blank pane also supports typed
feed URLs. Other initial URLs use bundled CEF. Navigation keeps the existing
session. Close and reopen to change engines. No personal Chrome profile is used.
`make test-browser-video` checks real offline MP4 playback and pane delivery.

## Browser host on macOS

`make install` and `make release` bundle the CEF framework, its sandbox
library, Chromium notices and the five macOS helper app names. The helpers run
the same executable in CEF subprocess mode with the macOS sandbox initialized.
The app's visible terminal and its browser host run in different processes.
`BROWSER=0` omits Chromium. Use `BROWSER=1` to enable it in a debug bundle.

The logic owner starts one host per authenticated seat and process generation on
its first `browser_open` or `browser_pane`. It passes an absolute private profile directory to
`bboxy450-singularity browser-host PRIVATE_PROFILE_ROOT`. The host opens one windowless page, initially 1024×768. The visible pane
reports its logical content size and device scale to that same page. Stdin carries UTF-8 JSON CDP requests with numeric IDs, one per
line. Stdout carries a single `{"method":"BBoxy.browserReady"}` event when
registration succeeds, followed by CEF replies and events, one JSON message per
line. Diagnostics go to the profile log. The pipe is inherited by the owner
and Chromium listens on no DevTools port. GUI input shares the inherited
stdin with a separate `pane` envelope, written only by the logic owner.
`BBoxy.address` is internal host metadata for the address field. EOF closes
the browser and exits the host.

| MCP tool | Arguments | Result |
| --- | --- | --- |
| `browser_pane` | `url` with HTTP(S), `data:`, or `about:blank`, optional `split` (`right` or `bottom`) | Reveal a tab or split for the same seat browser and return its `pane` and `seat` IDs with the navigation result. |
| `browser_open` | `url`, optional `pane` | Final `url`, `title` and `http_status` after the main frame loads. Status is null when no HTTP status is available. |
| `browser_cdp` | `method`, optional object `params`, optional `timeout_ms` in 1–8000, optional `pane` | CDP `result` or `error`, with `events` and `events_dropped` accumulated since the previous CDP call. |
| `browser_screenshot` | Optional `full_page`, default false, optional `pane` | Stored PNG artifact receipt with its `id`, revision and embeddable `reference`. Full-page capture fits within 8192 pixels per side and 4,000,000 pixels total. |
| `browser_close` | Optional `pane` | `closed` reports whether there was a host to retire. |

With an omitted selector, the browser tools use the authenticated seat's
browser. A supplied `pane` must belong to that same seat and process
generation. Repeat `browser_pane` navigates the existing tab's page.
A running seat's context menu **Open Browser Pane** opens that seat's page at
`about:blank`. `ctl ui open browser URL` uses the same window control.
The toolbar provides Back, Forward, Reload and an editable address, with
Return to navigate. Cmd-L focuses the address, Cmd-R reloads and Cmd-W
closes the tab and retires the browser. Mouse and keyboard events use the
ordinary window input path. Copy and paste use the focused Chromium frame. The address field and private
test windows use the window's clipboard provider.

Closing the window detaches its frame subscription and keeps the browser and
pane with the backend. Reopening attaches to the same page. When the host retires after a crash, the visible pane clears the old frame and
remains available for Reload. A replacement
host uses a new incarnation and new frame ticket.

CEF produces accelerated IOSurfaces at up to 30 frames per second. The host
blits each frame to an immutable IOSurface while CEF still owns the source.
A private Mach message transfers a send right to the window. The window
keeps the latest frame for the current ticket and imports it as a Metal
texture into the existing wgpu picture pass. Hidden panes unsubscribe, a full
Mach queue drops the incoming frame, and resize changes the subscription
ticket. The viewport is bounded to 4096 device pixels per side and 8 million
device pixels total. The window never needs PNG encoding or a CDP screenshot
to draw a pane.

One CDP request is in flight per seat. An overlapping call gets `browser_busy`.
Window input shares the page through a bounded control queue during CDP work.
Closing interrupts active work, closes the pipe and reaps the owned process
group before releasing its profile. Seat close, seat exit and backend stop
retire the same owner. A host crash returns `browser_disconnected` and the
next open starts a fresh profile and pipe. Timeouts cancel that request ID;
late replies cannot complete another call. A startup or open has an
eight-second budget. CDP replies are capped at 24 MiB on the pipe and at the
normal MCP budget in tool results. The event buffer holds up to 128 events and
96 KiB, evicts oldest first, and counts each discarded event. Oversized MCP
results include a `cut` note. Open, CDP and close use transient correlation IDs.
Screenshot artifacts use the existing durable operation receipts. If the
artifact publisher is busy, `provider_busy` reports that no artifact operation
was admitted and the capture can be retried. Without browser support, the
advertised tools return `browser_unavailable` with the build flag.

`make test-browser` runs a throwaway signed bundle with two local seats and
offline data pages. It checks the retained pane with a headless `--capture`,
clicks through the native window control, compares the next capture's pixels,
and reads the changed DOM with `browser_cdp` for that pane. It also checks CDP
screenshot artifacts, seat isolation, keyboard and scroll input, and cleanup
after a crash or close. The owner model and controls for stale replies and
frames are listed in `verification/contracts.toml`.
