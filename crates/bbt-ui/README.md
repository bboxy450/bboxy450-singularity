# bboxy450-ui

L3 owns serialisable `Style { tokens: Preset, overrides: Overrides }`.
Token references stay symbolic in JSON and resolve against the compile-time
`bbt-ui-model::TOKENS` / `STYLE`, a theme, density and seat/swarm colours.
It has no renderer dependency, input, clock or window ownership.

The ten web presets plus `pane-glow` cover material name, independent fill and
border, per-corner radii, shadow, height, padding and text. Overrides replace a
whole field; a zero-width border, transparent fill or `Shadow::None` clears it.
`Shadow::Positioned` carries a finite x/y offset with blur and colour; the
existing `Custom` shadow retains its zero offset. Opacity and dim are explicit data. Invalid lengths, colours, alpha and unknown
Style/Overrides fields fail rather than silently falling back. L2 Glow is effect-only;
the `pane-glow` Style owns its surface fill and seat border. Modal likewise
owns its tint and ring separately from L2 Frosted.

`cargo test -p bboxy450-ui -p bboxy450-book --locked` checks round trips, late resolution
across densities/themes, override validation and native Style preview pixels.
`cargo run -p bboxy450-book --locked -- styles` writes the isolated L3 review at
`target/bboxybook/style/index.html` and the actual symbolic/resolved records in
`styles.json`. Canonical keys are `style/<state>-<density>-<theme>`.

The same low-level fixture paints each Style; it remains separate from the L6
Box/Text components and later module rebases. The gallery reuses the web's
outer fixture bounds and diagnostic backdrop, then draws material, fill,
border, shadow and text natively. It does not establish layout or app parity.
L1/L2 conformance is recorded in the bboxybook README; remaining raster differences stay visible under the unchanged tolerance. No FPS target or operator browser is involved.
The web's 1.35 text line-height and .22em uppercase tracking remain explicitly
cited Style geometry until the design sources name tokens for them.


## Floating windows

Use `floating_window::Frame` for detached surfaces. Construct it with the
window's current logical width and height, paint it with the active theme and
caption, and fit the supplied content within `frame.content`. Recompute the
frame on resize or display-scale changes. A host draws the content and chrome
using its existing renderer and converts physical pointer coordinates to logical
pixels before calling `Frame::hit`.

Create the host window without OS decorations. Route the returned actions to
that window's close, minimize, fullscreen, drag and resize operations. The
title and edge regions consume their own input and leave the content rectangle
for the hosted surface. Use the host's normal close path so closing a detached
artifact returns the same player to its source. `floating_window::Control`
provides the shared corner-arrow, float, dock and show icons together with their
action labels. It can be used in an inline artifact without a native window.

## L5 atoms

`atoms` owns Hairline, Glyph, Icon, Badge, Chip, Pill, Swatch, Spinner and
Checkerboard. Each implements `Atom::paint(bounds, context, draw_list)`.
`AtomCtx` supplies the existing `DrawCtx`, an injected `TextMeasure` and device
scale. The library never selects a font or opens a GPU device. A caller supplies
spinner phase; repeated calls with the same inputs produce the same list.

Glyph uses the model's activity, grade and waiting kind as independent axes;
active uses the seat colour, other states use their tokens. Reported has no
ring, shim has an outer ring, inferred has a dashed ring at 72% opacity. Waiting
kind geometry follows `.glyph .kind` in lab.css. Icons carry a logical asset
name and current colour; the renderer reports missing assets. Hairlines stay
one physical pixel across scales. Pill shadow resolves through L3 Style.

`cargo run -p bboxy450-book --locked -- atoms` writes nine painters across four
densities and two themes, plus a separate glyph/harness-icon parity matrix.
These are isolated painters. Module rebases, focus, input and animated state
controllers remain later layers.

## L6 Box, Text, Stack, ScrollView

`components::Element` retains a tree. `Box` combines a resolved Style with
children, an axis, alignment and optional clipping. `Text` holds styled runs,
word wrapping, ellipsis and selectable metadata. `Stack` supplies axis/gap/
alignment; `Item::extent` selects intrinsic, fixed, fill or weighted flex size.
`ScrollView` supplies a viewport and explicit offset, clamps it to the content
range and clips its translated child. Wheel and selection controllers follow
in the input pass. There is no autonomous clock or scrolling behaviour.

The host implements `components::Measure` (width plus ascent/descent) and calls
`Element::layout(bounds, context, measure)`. Root width/origin are external;
height comes from content. Rows and columns allocate through the existing
`bbt-ui-model::layout::solve_box`. Shrunk text is remeasured for wrapping, mixed
font sizes share baselines, and line boxes use the CSS 1/64 px unit. No DOM child
rectangle enters native layout. Intrinsic flow includes an explicit
`Content.min`. Wrapping permits 0.001px of floating-point subtraction error;
a real CSS 1/64px shortage still wraps.

`components::paint(layout, context)` emits an ordered `Paint` plan: draw lists,
shadow underlays and named material surfaces. The host executes it on the L1/L2
renderer; it keeps a frosted material's own shadow out of the sampled backdrop.
Fill/border/radii stay Style-owned; no module is rebased in this layer.

`cargo run -p bboxy450-book --locked -- components` writes 24 paired box/text/stack
cases at `target/bboxybook/components/index.html`, diagnostic child rectangles
in `layouts.json`, and 64 native previews under `gallery/`: four Box materials
with radii 0/6/12/20, three ScrollView offsets and mixed/wrapped/ellipsized text,
each across four densities and two themes.

Limits: wrapping permits spaces and literal hyphens, with no automatic
hyphenation; an unbreakable word can overflow. `Text::max_lines` optionally
clamps content and ellipsizes the last visible line.
Selection is metadata until input is assigned. Draw lists and the material host preserve complete rounded ancestor clip
chains.
Opacity and dim isolate the completed Box subtree; `Box::group` also forces
isolation at full strength. Layout stays unchanged. The host paints the layer
at full strength, then applies saturation and one source-over opacity in L1.

`Element::Image` retains an atlas asset key, square size and corner radius. It
uses the existing untinted image primitive, follows ancestor clipping and
group filters, and scales its radius with a parent transform. The host owns
asset loading; the component accepts no file path or renderer dependency.

## L6 Button, List, Table, Input

`widgets` builds these controls from Box/Text/Stack/ScrollView and logical icons.
Button supplies primary/ghost/danger and idle/hover/pressed/focus/disabled
states. A pressed transform changes visual bounds while retaining its flow
slot. Input supplies empty/value/focus/invalid visuals and an error caption;
it does not own editing, validation or keyboard focus.

List and Table take caller-owned rows, selection and an optional `Viewport`.
Only rows intersecting that viewport become elements; fixed spacers preserve
the complete scroll extent. Table's header stays outside the scrolling body.
Columns have positive fractional weights and text cells. No autonomous scroll
loop or sorting model is added. An empty input retains its control height.

Style `border_sides` selects top/right/bottom/left layout borders; ordered
`rings` paint outside without consuming layout space. Transparent borders
reserve their inset while allowing the background to fill through the edge.
Inline header labels share the inherited line-height strut and baseline.

`cargo run -p bboxy450-book --locked -- widgets` writes 32 primitive comparisons
against `components.html` (four controls × four densities × two themes),
rect/baseline snapshots, and 48 native 1000-row previews at top/middle/end.
The paired reference's list is a four-row sample; the large-data previews and
GPU clipping/header checks independently exercise actual virtualization.
SeatRow and Settings module rebases follow in their assigned layer. Overflowing
wrapping control rows are explicitly rejected by the capture adapter until a
flow-layout pass; no DOM child bounds are used to position native controls.

## L6 Overlay and Modal

`components::Overlay` places one content subtree within an independently styled
backdrop. It centres by default, grows to its content with a 220px minimum,
and exposes alignment, insets and clipping. `overlays::Modal` composes a title,
body and trailing action row inside the shared frosted Style. Its 380px width
clamps to the available space; content reflows before height is calculated.
The host owns opening, focus, dismissal and input.

Style `width` constrains intrinsic Box width. `blur` resolves radius and
saturation independently of fill, border and shadow and passes them to the
existing frosted material. Defaults preserve the panel tokens; Overlay uses
the backdrop tokens. Blur samples previously painted content; Modal children
paint afterward, so foreground stays sharp. A shadow remains an underlay,
outside the material's sampled backdrop.

`cargo run -p bboxy450-book --locked -- overlays` produces 16 complete primitive
comparisons plus 16 explicitly marked surface-only comparisons from the
launcher and document-modal pages. Full module content is retained as context
only; those rebases follow in L7. The native gallery and GPU check use a sharp
striped backdrop to demonstrate blur, clipping and foreground separation.

## L7 TabRow and MiniGrid

`modules::tab_row::TabRow` composes a name, worst-first state roll-up, shortcut
and MiniGrid; expansion adds the accepted SeatRow/subagent/task/artifact
compositions. A single-seat tab reduces to that SeatRow with its shortcut.
`components::namespace` qualifies repeated subtrees for independent diagnostics.

MiniGrid composes flat clipped Boxes and optional first-word labels. It keeps
split ratios, the 3px big-root / 1px nested gap, 2px cell minima and zero
automatic minimum for clipped nested grids. Waiting/error colour overrides
focus colour. These modules own no input, clock, renderer or controller.

## L7 SwarmCard and Sidebar

SwarmCard composes the `SwarmCard`, `Band` and `CardRow` Styles, accepted
tab/seat subtrees, pending rows, shadows and a clipped identity bumper. Sidebar adds a
fixed viewport and caller-owned scroll offset. A collapsed thousand-seat card
builds only its bounded roll-up. Content keeps source order and supplied state.

`Element::Filter` retains an isolated `Paint::Group` with CSS sRGB saturation
and opacity. The group owns its child paint records, including materials and
nested groups; children keep their original colours and alpha. Inherited dim
contexts use the same group path. Identity bumpers/borders remain outside the
content filter.
The host supplies all navigation, focus, lifecycle and input handling.

The 7.3b Style records match lab revision `759fdde`. Resolved `SwarmCard`
geometry supplies the inner/body padding and open/closed bumper heights;
`CardRow` supplies the external inset, row radius and padding; `NewSwarm`
supplies the action height and text. Band geometry and tracking also resolve
from its shared record. Standalone rows retain their small corners; rows in a
swarm use `CardRow`. No module reads descendant web rectangles to place content.

`atoms::KindColors` optionally sets a waiting annotation's foreground/background
without recolouring the main state glyph. `Element::Glyph` forwards those
colours; defaults preserve the existing appearance. Grade and context opacity
apply once, including on coloured surfaces with a transparent annotation base.

`Overrides::glow` carries per-node activity, inferred strength and a deterministic
seed through resolved Style and the retained material operation. Its absence
keeps the default gallery. The host maps state to the existing L2 effect and
token particle counts; the multiplier affects idle, waiting and error colours
as well as the seat colour. Fill, border and shader tuning are unchanged.

Optional `Glow::halo_alpha` and `particles` forward existing L2 inputs; `None`
keeps its defaults. This lets a Pane use its state halo without an emitter.

## L7 Pane and Strip

`Strip` composes seat identity, the optional authority/interrupt notice,
caller-supplied stop/mute capabilities, shortcut and state glyph. The waiting
annotation uses the contrasting L5 colour override. It owns no commands.

`Pane` accepts structured terminal spans, a supplied retained timestamp and
resume notice, focus/stale flags, minimum height and emitter seed. It composes
Strip and the preformatted body, clips to the identity border and centres the
reconnect pill. Gap text never invents an evicted line count. A stale frame
keeps its content and state. Content height and the minimum determine the frame;
child web geometry never enters layout. Window opacity applies to fill only.

The retained effect layer precedes the frame, matching the web emitter behind
the pane. Per-node state/grade/seed and the existing halo/count controls reach
L2. The fixture host supplies a frozen 0ms pose; it owns animation time, input,
path resolution, process lifecycle and event handling. Current previews are
`bboxy450-book panes` (136 current + 80 historical cases). The older DrawList-only
gallery adapter composes chrome; full materials use the retained host executor.

## L7 TitleBar

`TitleBar` composes the window dots, sidebar toggle, circular identity image,
title, shrinking crumb and theme toggle. The frosted panel Style supplies blur,
fill, highlight and bottom hairline. Its height, spacing, radii and type resolve
from the shared design. Narrow widths wrap the title at literal hyphens and
ellipsize the crumb while control slots keep their size. An unfocused window
filters only its portrait and dots, matching the lab. Action handling and
window ownership remain with the caller.

## L7 Launcher

`Launcher` takes an item tree, query, path, selection, cap, rolled name/colour
and action hints. Its pure projection preserves stable lexical tiers and AND
matching, descends typed parent aliases and retains explicit breadcrumbs.
The same row composition covers harnesses, placements, remote hosts/regions,
seats/swarms, Settings and Resume. Caps dim completed row groups and hide launch
number badges while navigation remains available. No command is executed.

The panel composes Box/Text/Stack/Icon, isolated filters and the existing
materials in the Spotlight and compact presentations. `launcher_banner::Banner`
composes MiniGrid with a placement caption; its text uses contiguous styled runs
so inline spacing and baselines survive. The caller owns overlay placement,
input, navigation mutations, launching and name generation.

## L7 StreamDock

`stream_dock::StreamDock` composes public message, presence, audit, channel-tab,
epic, external-event and participant-filter entries in supplied order. Message
rows preserve delivery evidence, unread marks and subagent targets independently;
a held ended-agent target has no delivery ladder or implicit reroute. A foreign
Oracle has no p0 chip. Role rails and priority marks do not reorder the stream.

The same retained composition covers standalone messages and the sidebar dock.
Flow wraps centred presence and rejected notices; Text centres audit lines.
Epics use supplied expansion/status, and the external lane shows the newest five
events first. The caller owns scrolling, selection/mute actions, scheduling,
subscriptions, message routing and animation. No command is sent by this module.

## L7 GraphTab

`graph_tab::GraphTab` projects the supplied agents, work tree, subscriptions,
channel tree, provenance and artifact history through retained components.
`element_width` receives the enclosing viewport width; the channel drawing
uses native font measurements at 1:1 and scrolls when the viewport is narrower.
Its links are L6 Paths, its dots/pills are Box, and its labels are ordinary Text.

Work status, authority, signed-digest flags, subscriptions and activity are
host records. This module owns no index, verification, routing or commands.
Provenance keeps the first six items and newest six log entries; artifact
history keeps the newest twelve. Annotated wikilinks preserve slug, display,
relation and weight. The caller owns navigation, updates and subscriptions.

## L7 Settings

`settings::Settings` takes ordered roles and harnesses, account/device records,
providers, machines, appearance values, shortcuts and their defaults. It composes
seven sections, the custom-harness draft and the same view inside a Settings tab.
Native font measurements determine wrapping and the responsive card columns;
the host supplies only the enclosing viewport. Changed values get the dot/reset
projection. The full fingerprint, certification path, local-revocation wording
and identity-only recovery caption remain visible; generic PTY harnesses never
claim they can submit from an inferred state.

Controls are retained read-mostly projections. The host owns section/query/input
handling, config persistence, pinentry, enrollment and all grant mutations. No
file, process, keyring or network operation runs from this module.

## L7 DocumentModal

`document_modal::DocumentModal` projects supplied document metadata, a static
body, provenance claims and a graph neighbourhood. It renders both the document
page and the plain or work-item modal. The enclosing viewport determines modal
placement and its scroll range; the reading measure comes from
`STYLE.spacing.doc_measure`. Feed, selection, copy, find, pin and close are
visual controls. The host owns their actions and restores keyboard focus.

The fixture body supports headings, paragraphs, unordered lists, code fences
and annotated wikilinks. A diagram producer supplies semantic flow nodes and
edges with the source; native code computes layers, back lanes, true-size
Paths and ordinary Text. Link targets remain in those records. Drawing/Source
and scroll offsets are supplied state. Unsupported diagrams retain their source.
Full Markdown/Mermaid parsing, file/index access and document interaction belong
to the later `bbt-doc` and input work.

## Dependency name

The Rust library name remains `bbt_ui`. Use the existing import name with a versioned package alias:

```toml
bbt-ui = { package = "bboxy450-ui", version = "0.1.0" }
```

## Respectful slopping

Project-owned contributions use [bboxy450 Software License 1.0-Draft](LICENSE).
Retained upstream material keeps its original terms; earlier grants are not
withdrawn. [ATTRIBUTION.md](ATTRIBUTION.md) identifies the scope, source and reuse
examples; [NOTICE](NOTICE) preserves factual upstream notices.
Slop respectfully. Keep the credit attached.

## Rich conversation controls

- `modules::transcript::Transcript` composes keyed, prepared `Message` bodies.
  A host supplies each body's `bbt_doc::Markdown::body_element` (or highlighted
  equivalent), avoiding a UI → document dependency cycle. Cache completed bodies
  and use the existing list windowing for long histories.
- `StreamToView<T>` allocates nonreusable generation tokens. `apply` mutates only
  the exact next sequence for the active token; duplicate/gap/retired results
  are explicit. Retry gaps or replace from a host snapshot. Retain the controller
  across replacements and call `retire` on drop.
- `ScrollStick` starts following. Supply real user scroll offsets to
  `user_scroll`; reaching or passing the current maximum restores following.
  Layout clamps only the projection and preserves manual intent during
  growth/reflow. `jump_to_latest` restores following and resets manual intent.
- `diff::Diff::parse` prepares unified hunks and old/new line numbers. `DiffView`
  applies token colours (`color.ui.ok`, `color.state.errored`) and `Folds` per
  hunk. Toggle a hunk from its `<key>/hunk/<index>/toggle` hit region; reset fold
  state when replacing the diff source. Damaged headers/lines and truncated hunks
  remain visible as local notes. Git file markers always start a new region;
  paired headers before a hunk recover incorrect counters. Valid body rows such
  as removals of `-- comment` and additions of `++ x` keep their hunk and numbering.
  Diff parsing runs on a host worker.
- `tool_call::ToolCall` uses two `Accordion`s with independent argument/output
  disclosure and a status chip. `toggle` accepts the named header hit regions.
- `approval::Approval` skips disabled options and handles Up/Down/Home/End/Enter;
  Enter returns the selected host action. It performs no approval or IO itself.

`text_edit::Editor` now supports logical Up/Down with a retained UTF-16 column,
word/line/document motions, selection extension, bounded undo/redo and input
history with draft restoration. Hosts translate platform key events to Commands.
IME preedit stays separate and blocks ordinary editing/history commands until
commit or cancel. `completion()` captures `/` or `@` and its query/range;
`CompletionPopover` renders host candidates using the shared keyboard choice
control. Applying a completion rejects a stale query/selection/caret capture.
Hosts fetch suggestions off-thread and own popup placement/focus/dismissal.
