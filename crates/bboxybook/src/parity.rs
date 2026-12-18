// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use crate::{
    Result,
    gallery::{self, Case},
};
use bbt_render::chrome::{ChromeRenderer, diff};
use std::{fmt::Write, fs, path::Path};
/// Image-only renderer regression: no geometry snapshots or parity acceptance.
pub fn replay_images(out: &Path, cases: &[Case]) -> Result<usize> {
    let mut renderer = ChromeRenderer::new(crate::images()?)?;
    println!("adapter: {:?}", renderer.context.adapter_info);
    for (i, case) in cases.iter().enumerate() {
        let rgba = if case.fixture.as_ref().is_some_and(|f|f["layer"]=="toolkit") {
            crate::toolkit::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="close") {
            crate::close::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="paths") {
            crate::paths::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="documents") {
            crate::documents::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="settings") {
            crate::settings::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="perf") {
            crate::perf::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="graphs") {
            crate::graphs::render_case(&mut renderer,case)?
        } else if case.fixture.as_ref().is_some_and(|f|f["layer"]=="streams") {
            crate::streams::render_case(&mut renderer, case)?
        } else if case
            .fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "launchers")
        {
            crate::launchers::render_case(&mut renderer, case)?
        } else if case
            .fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "titlebars")
        {
            crate::title_bars::render_case(&mut renderer, case)?
        } else if case.fixture.as_ref().is_some_and(|f| f["layer"] == "panes") {
            crate::panes::render_case(&mut renderer, case)?
        } else if case
            .fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "swarms")
        {
            crate::swarms::render_case(&mut renderer, case)?
        } else if case.fixture.as_ref().is_some_and(|f| f["layer"] == "tabs") {
            crate::tabs::render_case(&mut renderer, case)?
        } else if case
            .fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "seat-row")
        {
            crate::seat_rows::render_case(&mut renderer, case)?
        } else if case
            .fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "components")
        {
            crate::components::render_case(&mut renderer, case)?
        } else if case
            .fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "floating-surfaces")
        {
            crate::overlays::render_surface_case(&mut renderer, case)?
        } else if case.fixture.as_ref().is_some_and(|f| f["layer"] == "atoms") {
            crate::atoms::render_case(&mut renderer, case)?
        } else if case.component == "materials" {
            crate::materials::render_case(&mut renderer, case)?
        } else if case.component == "style" {
            crate::styles::render_case(&mut renderer, case)?
        } else {
            let list = gallery::draw(case)?;
            renderer.render_to_rgba(&list, case.width, case.height, 1.0)?
        };
        let path = out.join(case.relative());
        fs::create_dir_all(path.parent().unwrap())?;
        bbt_render::write_png(&path, &rgba, case.width, case.height)?;
        if (i + 1) % 100 == 0 {
            println!("rendered {}/{}", i + 1, cases.len());
        }
    }
    fs::create_dir_all(out)?;
    fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(cases)?)?;
    Ok(cases.len())
}

pub fn render(out: &Path, cases: &[Case]) -> Result<usize> {
    replay_images(out,cases)?;
    let surfaces = crate::overlays::surface_snapshots(cases)?;
    if !surfaces.is_empty() {
        fs::write(
            out.join("surface-layouts.json"),
            serde_json::to_vec_pretty(&surfaces)?,
        )?;
    }
    let mut snapshots = crate::components::snapshots(cases)?;
    snapshots.extend(crate::styles::snapshots(cases)?);
    snapshots.extend(crate::atoms::snapshots(cases)?);
    snapshots.extend(crate::seat_rows::snapshots(cases)?);
    snapshots.extend(crate::tabs::snapshots(cases)?);
    snapshots.extend(crate::swarms::snapshots(cases)?);
    snapshots.extend(crate::close::snapshots(cases)?);
    snapshots.extend(crate::panes::snapshots(cases)?);
    snapshots.extend(crate::title_bars::snapshots(cases)?);
    snapshots.extend(crate::launchers::snapshots(cases)?);
    snapshots.extend(crate::streams::snapshots(cases)?);
    snapshots.extend(crate::graphs::snapshots(cases)?);
    snapshots.extend(crate::settings::snapshots(cases)?);
    snapshots.extend(crate::perf::snapshots(cases)?);
    snapshots.extend(crate::documents::snapshots(cases)?);
    snapshots.extend(crate::paths::snapshots(cases)?);
    if !snapshots.is_empty() {
        fs::write(
            out.join("layouts.json"),
            serde_json::to_vec_pretty(&snapshots)?,
        )?;
        println!(
            "native/web layout snapshots: {}",
            out.join("layouts.json").display()
        );
    }
    println!("rendered {} PNGs to {}", cases.len(), out.display());
    Ok(cases.len())
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub fn compare(root: &Path, cases: &[Case]) -> Result<()> {
    compare_paths(root, cases, "web", "native")
}
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct CasePolicy {
    pub historical: bool,
    pub text: bool,
    /// renderer.md §4.4c: the real engine owns body layout; pixels stay visible.
    pub diagram_body_advisory: bool,
    pub channel_tolerance: u8,
    pub changed_pixel_budget: f64,
    pub geometry_tolerance_px: Option<f64>,
    pub scope: &'static str,
}
impl CasePolicy {
    pub fn for_case(case: &Case) -> Result<Self> {
        fn contains_text(v: &serde_json::Value) -> bool {
            v["kind"] == "text"
                || v["children"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(contains_text))
        }
        let f = case.fixture.as_ref();
        let surface_only = f.is_some_and(|f| f["layer"] == "floating-surfaces");
        // Geometric glyphs have no font baseline. A waiting-kind annotation
        // still does, so mixed/waiting cases retain the text geometry checks.
        let vector_glyphs = f.is_some_and(|f| f["layer"] == "atoms"
            && f["atoms"].as_array().is_some_and(|atoms| !atoms.is_empty()
                && atoms.iter().all(|atom| atom["kind"] == "glyph"
                    && matches!(atom["activity"].as_str(), Some("active" | "idle" | "errored")))));
        let vector = vector_glyphs || f.is_some_and(|f| f["layer"] == "paths");
        let text = if case.component == "materials" || surface_only || vector {
            false
        } else if case.component == "style"
            || f.is_some_and(|f| {
                matches!(
                    f["layer"].as_str(),
                    Some("toolkit" | "close" | "seat-row" | "tabs" | "swarms" | "panes" | "titlebars" | "launchers" | "streams" | "graphs" | "settings" | "perf" | "documents")
                )
            })
        {
            true
        } else if f.is_some_and(|f| f["layer"] == "components") {
            contains_text(&f.unwrap()["component"]["tree"])
        } else if f.is_some_and(|f| f["layer"] == "atoms") {
            f.unwrap()["atoms"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["kind"] == "glyph"))
        } else {
            gallery::draw(case)?
                .primitives
                .iter()
                .any(|p| matches!(p, bbt_ui_model::draw::Prim::Text { .. }))
        };
        Ok(Self {
            historical: f.is_some_and(|f| f["reference"] == "baseline"),
            text,
            diagram_body_advisory: crate::documents::has_diagram_body(case),
            channel_tolerance: diff::CHANNEL_TOLERANCE,
            changed_pixel_budget: if vector { diff::VECTOR_CHANGED_BUDGET } else if text { diff::TEXT_CHANGED_BUDGET } else { diff::CHANGED_BUDGET },
            geometry_tolerance_px: if vector { Some(0.) } else { text.then_some(diff::TEXT_GEOMETRY_TOLERANCE_PX) },
            scope: if f.is_some_and(|f|f["layer"]=="close") {
                "T7 full window: native split, sidebar grace strip, panes and retained notice; public constructor data and an external viewport"
            } else if f.is_some_and(|f|f["layer"]=="paths") {
                "L6 Path strokes in caller-owned slots; public points tessellated natively; 1x/2x"
            } else if f.is_some_and(|f|f["layer"]=="documents") {
                if crate::documents::has_diagram_body(case) { "Document figure chrome; engine canvas height removed from comparison coordinates only (renderer 4.4c); raw diagram pixels advisory" } else { "DocumentModal and static document views; public document records, native layout, shared enclosing backdrop" }
            } else if f.is_some_and(|f|f["layer"]=="settings") {
                "Settings; public records and outer viewport only, read-mostly controls"
            } else if f.is_some_and(|f|f["layer"]=="perf") {
                "Perf HUD; public meter records and outer position only, module-owned width; flash animations finished"
            } else if f.is_some_and(|f|f["layer"]=="graphs") {
                "GraphTab cards; public records, independent native geometry; demo backdrop shared"
            } else if f.is_some_and(|f|f["layer"]=="streams") {
                "StreamDock/message rows; public entries, independent native geometry; demo backdrop shared"
            } else if f.is_some_and(|f| f["layer"] == "launchers") {
                "Launcher/picker and placement banner; enclosing backdrop remains shared context"
            } else if f.is_some_and(|f| f["layer"] == "titlebars") {
                "TitleBar composition; external rounded window and empty content remain shared context"
            } else if f.is_some_and(|f| f["layer"] == "panes") {
                "Pane/Strip; supplied terminal spans, notes and adjacent SeatRows retained as shared context"
            } else if f.is_some_and(|f| f["layer"] == "swarms") {
                "SwarmCard/Sidebar; pane previews retained as shared context"
            } else if f.is_some_and(|f| f["layer"] == "tabs") {
                "TabRow and MiniGrid compositions, including expanded SeatRows"
            } else if f.is_some_and(|f| f["layer"] == "seat-row") {
                "SeatRow/subagent/task/artifact content; row-menu overlays excluded"
            } else if f.is_some_and(|f| f["layer"] == "atoms") {
                "L5 Glyph/Icon in caller-owned slots; vector viewports and kind text independently measured"
            } else if surface_only {
                "container surfaces only; module children hidden"
            } else {
                "native component content"
            },
        })
    }
    fn label(self) -> String {
        if self.scope == "legacy diagnostic pixels only" {
            return format!("legacy diagnostic pixels: {:.1}%", self.changed_pixel_budget * 100.);
        }
        let scope = if self.scope.starts_with("container") {
            "surfaces only · "
        } else {
            ""
        };
        let label = if !self.text && self.geometry_tolerance_px == Some(0.) {
            "vector: 0.5% + exact bounds/endpoints".into()
        } else if self.text {
            "text: 2% + rect/baseline ≤0.5px".into()
        } else {
            format!("{scope}pixels: 0.1%")
        };
        if self.historical {
            format!("historical v2 · {label}")
        } else {
            label
        }
    }
    fn geometry_status(self, geometry: Option<&Geometry>) -> Option<&'static str> {
        let limit = self.geometry_tolerance_px?;
        let Some(g) = geometry.filter(|g| g.complete && g.rects > 0 && (!self.text || g.baselines > 0)) else {
            return Some("unproven geometry");
        };
        if g.max_rect_error > limit || g.max_baseline_error > limit {
            Some("review geometry")
        } else {
            None
        }
    }
    fn status(self, score: f64, geometry: Option<&Geometry>) -> &'static str {
        if let Some(status) = self.geometry_status(geometry) {
            return status;
        }
        if score > self.changed_pixel_budget {
            "review pixels"
        } else {
            "within policy"
        }
    }
}
#[derive(Debug, Default, Clone, serde::Serialize)]
struct Geometry {
    complete: bool,
    rects: usize,
    baselines: usize,
    max_rect_error: f64,
    max_baseline_error: f64,
}
impl Geometry {
    fn from_tree(tree: &serde_json::Value) -> Self {
        fn visit(v: &serde_json::Value, g: &mut Geometry) {
            let pair = v["native"].as_array().zip(v["web"].as_array());
            if let Some((n, w)) = pair.filter(|(n, w)| n.len() == 4 && w.len() == 4) {
                g.rects += 1;
                for (n, w) in n.iter().zip(w) {
                    if let Some((n, w)) = n
                        .as_f64()
                        .zip(w.as_f64())
                        .filter(|(n, w)| n.is_finite() && w.is_finite())
                    {
                        g.max_rect_error = g.max_rect_error.max((n - w).abs());
                    } else {
                        g.complete = false;
                    }
                }
            } else {
                g.complete = false;
            }
            if v["kind"] == "text" {
                if let Some((n, w)) = v["baseline"]["native"]
                    .as_f64()
                    .zip(v["baseline"]["web"].as_f64())
                    .filter(|(n, w)| n.is_finite() && w.is_finite())
                {
                    g.baselines += 1;
                    g.max_baseline_error = g.max_baseline_error.max((n - w).abs());
                } else {
                    g.complete = false;
                }
            }
            if let Some(children) = v["children"].as_array() {
                for child in children {
                    visit(child, g);
                }
            }
        }
        let mut g = Self {
            complete: true,
            ..Default::default()
        };
        visit(tree, &mut g);
        g
    }
    fn label(&self) -> String {
        if self.complete {
            format!(
                "rect {:.3}px / baseline {:.3}px ({} / {})",
                self.max_rect_error, self.max_baseline_error, self.rects, self.baselines
            )
        } else {
            "incomplete".into()
        }
    }
}
pub fn compare_paths(
    root: &Path,
    cases: &[Case],
    web_prefix: &str,
    native_prefix: &str,
) -> Result<()> {
    compare_paths_with_gate(root, cases, web_prefix, native_prefix, false)
}
pub fn compare_paths_with_gate(
    root: &Path,
    cases: &[Case],
    web_prefix: &str,
    native_prefix: &str,
    strict_geometry: bool,
) -> Result<()> {
    compare_report(root, cases, web_prefix, native_prefix, strict_geometry, false)
}

pub fn compare_historical_paths(
    root: &Path,
    cases: &[Case],
    web_prefix: &str,
    native_prefix: &str,
) -> Result<()> {
    compare_report(root, cases, web_prefix, native_prefix, false, true)
}

fn compare_report(
    root: &Path,
    cases: &[Case],
    web_prefix: &str,
    native_prefix: &str,
    strict_geometry: bool,
    legacy: bool,
) -> Result<()> {
    fs::create_dir_all(root)?;
    let surface_path = root.join(native_prefix).join("surface-layouts.json");
    if surface_path.exists() {
        fs::write(root.join("surface-layouts.json"), fs::read(&surface_path)?)?;
    }
    let layout_path = root.join(native_prefix).join("layouts.json");
    let layout_path = if layout_path.exists() {
        Some(layout_path)
    } else {
        let p = root.join("layouts.json");
        p.exists().then_some(p)
    };
    let layouts: Vec<serde_json::Value> = if let Some(p) = &layout_path {
        serde_json::from_slice(&fs::read(p)?)?
    } else {
        vec![]
    };
    if let Some(p) = layout_path.filter(|p| *p != root.join("layouts.json")) {
        fs::copy(p, root.join("layouts.json"))?;
    }
    struct Row {
        case: Case,
        policy: CasePolicy,
        geometry: Option<Geometry>,
        score: f64,
        error: f64,
        status: String,
        diff: Option<String>,
    }
    let mut rows = vec![];
    for case in cases {
        let rel = case.relative();
        let web = root.join(web_prefix).join(&rel);
        let native = root.join(native_prefix).join(&rel);
        let geometry = layouts
            .iter()
            .find(|v| v["key"] == rel)
            .filter(|_| !legacy)
            .map(|v| Geometry::from_tree(&v["tree"]));
        let mut policy = CasePolicy::for_case(case)?;
        if legacy {
            policy.historical = true;
            policy.geometry_tolerance_px = None;
            policy.scope = "legacy diagnostic pixels only";
        }
        let mut row = Row {
            case: case.clone(),
            policy,
            geometry,
            score: 1.,
            error: 1.,
            status: String::new(),
            diff: None,
        };
        if !web.exists() {
            row.status = "missing web reference".into();
        } else if !native.exists() {
            row.status = "missing native render".into();
        } else {
            let (w, h, a) = crate::read_png(&web)?;
            let (nw, nh, b) = crate::read_png(&native)?;
            if (w, h) != (nw, nh) {
                row.status = format!("size mismatch: web {w}×{h}, native {nw}×{nh}");
            } else {
                let result = diff::compare(&a, &b)?;
                row.score = result.changed_fraction;
                row.error = result.mean_error;
                row.status = row.policy.status(row.score, row.geometry.as_ref()).into();
                let dest = root.join("diff").join(&rel);
                fs::create_dir_all(dest.parent().unwrap())?;
                bbt_render::write_png(&dest, &result.rgba, w, h)?;
                row.diff = Some(format!("diff/{rel}"));
            }
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| {
        a.policy
            .historical
            .cmp(&b.policy.historical)
            .then((b.status != "within policy").cmp(&(a.status != "within policy")))
            .then(b.score.total_cmp(&a.score))
            .then(b.error.total_cmp(&a.error))
            .then(a.case.relative().cmp(&b.case.relative()))
    });
    let review = rows
        .iter()
        .filter(|r| (legacy || !r.policy.historical) && r.status != "within policy")
        .count();
    let historical = rows.iter().filter(|r| r.policy.historical).count();
    let geometry_failures = rows
        .iter()
        .filter(|r| !r.policy.historical && r.policy.geometry_status(r.geometry.as_ref()).is_some())
        .count();
    let pixel_reviews = rows
        .iter()
        .filter(|r| !r.policy.historical && r.status == "review pixels")
        .count();
    let component_layer = cases.iter().all(|c| {
        c.fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "components")
    });
    let sources = if legacy {
        "The original 1664-case registry is retained as a non-gating historical diagnostic. Only pixels are compared: no native geometry is inferred or claimed, and these rows are not the current-design gate. Original reference identities remain in capture.json."
    } else if cases.iter().any(|c| {
        c.fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "floating-surfaces")
    }) && cases.iter().all(|c| c.fixture.as_ref().is_some_and(|f| matches!(f["layer"].as_str(), Some("components" | "floating-surfaces")))) {
        "L6 floating components plus explicitly marked surface-only launcher/document shells. Module children are hidden; the unrendered content is an external fixed-height slot. Full web context is retained in context/. Native computes shell position, width, fill, blur, shadow and border. surface-layouts.json records independent rectangle diagnostics; module contents are not claimed as implemented."
    } else if cases.iter().all(|c| {
        c.fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "launchers")
    }) {
        "L7 Launcher/picker and placement banner compositions. Public item trees, query/path/cap/name/action inputs are shared. Native independently projects lexical tiers and nested scope, then computes all child layout from tokens and CoreText. The outer backdrop is external fixture context, already exercised in L6 Overlay. Current launcher/picker pages gate; launcher-v2 is historical. Child bounds and actual text-range baselines are diagnostics only. Input/launching controllers are not claimed."
    } else if cases
        .iter()
        .all(|c| c.fixture.as_ref().is_some_and(|f| f["layer"] == "seat-row"))
    {
        "L7 SeatRow and nested subagent/task/artifact compositions. Current lab states use committed HEAD; the 9-state legacy matrix uses ux-prototype-v2. Constructor data and external parent flow origin/width/gap are shared, never child geometry. Notes remain common context; separate row-menu overlays are hidden on both sides. layouts.json independently checks every exported part and text baseline."
    } else if cases
        .iter()
        .all(|c| c.fixture.as_ref().is_some_and(|f| f["layer"] == "tabs"))
    {
        "L7 TabRow and MiniGrid retained compositions. Current lab states use committed HEAD; legacy states use ux-prototype-v2. Public constructor data, external parent bounds and grid viewport sizes are shared, never child geometry. Every part and text baseline is independently checked in layouts.json."
    } else if cases.iter().all(|c| {
        c.fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "titlebars")
    }) {
        "L7 TitleBar composition. Public title/crumb/sidebar/blurred inputs and parent bounds are shared. Native solves control slots, wrapping, ellipsis and text baselines from tokens and CoreText. Ancestor window clipping is external; empty content remains shared context. Current titlebar.html gates; title_bar v2 is historical only. Child DOM bounds are diagnostics, never layout inputs."
    } else if cases
        .iter()
        .all(|c| c.fixture.as_ref().is_some_and(|f| f["layer"] == "panes"))
    {
        "L7 Pane/Strip compositions. Seat/options and semantic terminal span content are shared fixture inputs; caller origin/width and min-height define the viewport. Native solves frame height, strip, text, clipping and reconnect placement with CoreText metrics. Child DOM bounds and independent text-range baselines are diagnostics only. Notes and adjacent SeatRows stay shared context. CSS/canvas pose is fixed at 0ms; full web content remains visible."
    } else if cases
        .iter()
        .all(|c| c.fixture.as_ref().is_some_and(|f| f["layer"] == "swarms"))
    {
        "L7 SwarmCard and Sidebar compositions. Public constructor data and external flow/viewport bounds are shared. Child DOM rectangles and fonts are diagnostic only. Current space-header/sidebar pages use committed HEAD; band/sidebar-v2 retain ux-prototype-v2. Pane previews remain shared web context and are not claimed as native module content. layouts.json checks every exported part and baseline."
    } else if cases
        .iter()
        .all(|c| c.fixture.as_ref().is_some_and(|f| f["layer"] == "atoms"))
    {
        "L5 Glyph/Icon atoms in caller-owned slots. Child text and waiting-kind bounds/baselines come from the same emitted native primitives and CoreText metrics as paint; browser rectangles and inline-baseline probes are independent diagnostics."
    } else if component_layer {
        "L6 retained components. Public constructor inputs and external host origin/width are shared. Child DOM rectangles and first-line baselines are diagnostics only; native layout uses the shared solver and CoreText metrics."
    } else if cases.iter().all(|c| c.component == "materials") {
        "L2 effect-only materials. CSS backdrop and diagnostic labels are common fixtures; native paints material surfaces. No native text is compared."
    } else if cases.iter().all(|c| c.component == "style") {
        "L3 Style paints material, fill, border, shadow and text. Native box/text rects and baselines in layouts.json use the same paint-frame helpers and CoreText advances as the render pass. CSS metrics remain independent diagnostics; no native child bounds are copied from them."
    } else {
        "Per-gallery fixture layers select native composition and independent geometry snapshots. Reference revisions and capture policy are recorded in capture.json. Required geometry remains unproven when missing, regardless of pixel score."
    };
    let policy = if legacy {
        "LEGACY DIAGNOSTIC — PIXELS ONLY — NON-GATING. Channel tolerance and each case's pixel budget are retained. Geometry is not checked or claimed. The canonical current galleries form the separate strict gate."
    } else {
        "Per-case policy: channel tolerance 8; text-bearing cases require every rect and Text baseline within 0.5px plus ≤2% changed pixels; vector paths require exact public-input bounds/endpoints plus ≤0.5%; other pixel-only cases keep ≤0.1%. Missing geometry never passes. The policy gates evidence, not human acceptance. Frozen v2 cases are labelled historical diagnostics; raw results remain visible and do not gate the current design."
    };
    let title = if legacy { "bboxybook legacy diagnostic (pixels only)" } else { "bboxybook parity" };
    let has_legacy = !legacy && root.join("legacy/index.html").exists();
    let legacy_link = if has_legacy { "\n\n[Legacy pixel diagnostics (non-gating)](legacy/index.html)" } else { "" };
    let historical_kind = if legacy { "legacy diagnostic" } else { "historical v2" };
    let mut md = format!(
        "# {title}\n\n{} cases; {} require review. {}\n\nSources: {}{legacy_link}\n\n| Case | Policy | Geometry | Changed | Mean error | Status | Web | Native | Diff |\n|---|---|---|---:|---:|---|---|---|---|\n",
        rows.len(),
        review,
        policy,
        sources
    );
    let mut html = format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title><style>body{{background:#10121c;color:#eee;font:14px system-ui;margin:24px}}a{{color:#9bc3ff}}table{{width:100%;border-collapse:collapse}}td,th{{padding:8px;border-bottom:1px solid #383c55;text-align:left}}img{{max-width:100%;height:auto}}article{{margin:24px 0;padding:12px;background:#1a1d2b}}section{{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}}h3{{font-size:14px}}figure{{margin:0}}figcaption{{margin:6px 0;color:#aab}}</style><h1>{title}</h1><p>{}</p><p>{}</p><p>{} cases · {} require review · review cases first, then worst pixels. <a href=report.md>Report</a> · <a href=report.json>Per-case policy/results JSON</a></p>",
        escape(policy),
        escape(sources),
        rows.len(),
        review
    );
    if has_legacy {
        html.push_str("<p><a href=legacy/index.html>Legacy pixel diagnostics (non-gating)</a></p>");
    }
    if historical > 0 {
        write!(
            html,
            "<p>{historical} {historical_kind} cases are diagnostic only.</p>"
        )?;
    }
    if component_layer || cases.iter().all(|c| c.component == "style") {
        html.push_str("<p><a href=layouts.json>Rects and baselines</a></p>");
        if root.join("gallery/index.html").exists() {
            html.push_str("<p><a href=gallery/index.html>Native gallery</a></p>");
        }
    }
    if cases.iter().all(|c| c.component == "style") && root.join("styles.json").exists() {
        html.push_str("<p><a href=styles.json>Style records</a></p>");
    }
    html.push_str("<table><tr><th>Case</th><th>Policy</th><th>Geometry</th><th>Changed</th><th>Mean error</th><th>Status</th></tr>");
    for (i, row) in rows.iter().enumerate() {
        let key = row.case.relative();
        let geometry = row
            .geometry
            .as_ref()
            .map(Geometry::label)
            .unwrap_or_else(|| {
                if row.policy.geometry_tolerance_px.is_some() {
                    "missing".into()
                } else {
                    "not required".into()
                }
            });
        write!(
            html,
            "<tr><td><a href='#case-{i}'>{}</a></td><td>{}</td><td>{}</td><td>{:.2}%</td><td>{:.4}</td><td>{}</td></tr>",
            escape(&key),
            escape(&row.policy.label()),
            escape(&geometry),
            row.score * 100.,
            row.error,
            escape(&row.status)
        )?;
        writeln!(
            md,
            "| {} | {} | {} | {:.2}% | {:.4} | {} | [web]({}/{}) | [native]({}/{}) | {} |",
            key,
            row.policy.label(),
            geometry,
            row.score * 100.,
            row.error,
            row.status,
            web_prefix,
            key,
            native_prefix,
            key,
            row.diff
                .as_ref()
                .map(|s| format!("[diff]({s})"))
                .unwrap_or_else(|| "—".into())
        )?;
    }
    html.push_str("</table>");
    if historical > 0 {
        writeln!(
            md,
            "\n{historical} {historical_kind} cases are diagnostic only.\n"
        )?;
    }
    for (i, row) in rows.iter().enumerate() {
        let key = row.case.relative();
        write!(
            html,
            "<article id='case-{i}'><h3>{} · {:.2}% · {} · {}</h3><section>",
            escape(&key),
            row.score * 100.,
            escape(&row.policy.label()),
            escape(&row.status)
        )?;
        for (label, path) in [
            ("web", format!("{web_prefix}/{key}")),
            ("native", format!("{native_prefix}/{key}")),
            ("diff", row.diff.clone().unwrap_or_default()),
        ] {
            if path.is_empty() {
                html.push_str("<figure>Unavailable</figure>");
            } else {
                write!(
                    html,
                    "<figure><figcaption>{label}</figcaption><a href='{}'><img loading=lazy src='{}'></a></figure>",
                    escape(&path),
                    escape(&path)
                )?;
            }
        }
        html.push_str("</section>");
        if row.policy.scope.starts_with("container") {
            let context = Path::new(web_prefix)
                .parent()
                .unwrap_or(Path::new(""))
                .join("context")
                .join(&key);
            if root.join(&context).exists() {
                write!(
                    html,
                    "<p><a href='{}'>Full web module context (reference only)</a></p>",
                    escape(&context.to_string_lossy())
                )?;
            }
        }
        html.push_str("</article>");
    }
    let records:Vec<_>=rows.iter().map(|r|serde_json::json!({"key":r.case.relative(),"policy":r.policy,"geometry":r.geometry,"changed_fraction":r.score,"mean_error":r.error,"status":r.status})).collect();
    fs::write(
        root.join("report.json"),
        serde_json::to_vec_pretty(&records)?,
    )?;
    fs::write(root.join("index.html"), html)?;
    fs::write(root.join("report.md"), md)?;
    println!(
        "parity: {} cases, {} review; {}",
        rows.len(),
        review,
        root.join("index.html").display()
    );
    if legacy {
        println!("legacy diagnostic: {} cases; {review} pixel reviews (non-gating)", rows.len());
        return Ok(());
    }
    let required_geometry = rows.iter().filter(|r| !r.policy.historical && r.policy.geometry_tolerance_px.is_some()).count();
    let unproven_geometry = rows.iter().filter(|r| !r.policy.historical && r.policy.geometry_status(r.geometry.as_ref()) == Some("unproven geometry")).count();
    println!("geometry: {required_geometry} required; {} measured; {unproven_geometry} unproven; {} mismatches", required_geometry - unproven_geometry, geometry_failures - unproven_geometry);
    if geometry_failures > 0 {
        if strict_geometry {
            return Err(format!("parity gate: {geometry_failures} geometry failures (fail)").into());
        }
        println!(
            "parity gate: {geometry_failures} geometry failures (advisory; enable --strict-geometry); {pixel_reviews} pixel reviews advisory"
        );
    } else {
        println!("parity gate: pass ({pixel_reviews} pixel reviews advisory)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // keeps: invariant parity-geometry
    #[test]
    fn legacy_pixels_do_not_claim_geometry_or_weaken_the_current_gate() -> Result<()> {
        let temp = std::env::temp_dir().join(format!(
            "bboxybook-legacy-pixels-{}", std::process::id()
        ));
        fs::create_dir(&temp)?;
        let mut case = crate::seat_rows::cases().remove(0);
        case.width = 1;
        case.height = 1;
        for (side, pixel) in [("web", [0, 0, 0, 255]), ("native", [255, 255, 255, 255])] {
            let path = temp.join(side).join(case.relative());
            fs::create_dir_all(path.parent().unwrap())?;
            bbt_render::write_png(&path, &pixel, 1, 1)?;
        }
        let report = temp.join("legacy");
        compare_historical_paths(&report, &[case.clone()], "../web", "../native")?;
        let rows: serde_json::Value = serde_json::from_slice(&fs::read(report.join("report.json"))?)?;
        assert_eq!(rows[0]["policy"]["historical"], true);
        assert_eq!(rows[0]["policy"]["scope"], "legacy diagnostic pixels only");
        assert!(rows[0]["policy"]["geometry_tolerance_px"].is_null());
        assert!(rows[0]["geometry"].is_null());
        assert_eq!(rows[0]["status"], "review pixels");
        assert!(fs::read_to_string(report.join("report.md"))?.contains("PIXELS ONLY — NON-GATING"));
        assert!(compare_paths_with_gate(&temp.join("current"), &[case], "../web", "../native", true).is_err());
        let rows: serde_json::Value = serde_json::from_slice(&fs::read(temp.join("current/report.json"))?)?;
        assert_eq!(rows[0]["policy"]["historical"], false);
        assert_eq!(rows[0]["status"], "unproven geometry");
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    // keeps: invariant parity-geometry
    #[test]
    fn first_report_resolves_relative_reference_directories() -> Result<()> {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let temp =
            std::env::temp_dir().join(format!("bboxybook-report-{}-{suffix}", std::process::id()));
        let mut case = crate::materials::cases().remove(0);
        case.width = 1;
        case.height = 1;
        let image = temp.join("images").join(case.relative());
        fs::create_dir_all(image.parent().unwrap())?;
        bbt_render::write_png(&image, &[17, 83, 201, 255], 1, 1)?;
        let report = temp.join("review");
        assert!(!report.exists());
        compare_paths(&report, &[case], "../images", "../images")?;
        assert!(
            fs::read_to_string(report.join("report.md"))?.contains("1 cases; 0 require review")
        );
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    // keeps: invariant parity-geometry
    #[test]
    fn historical_diffs_stay_visible_without_gating_the_current_design() -> Result<()> {
        let temp = std::env::temp_dir().join(format!(
            "bboxybook-history-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let mut case = crate::materials::cases().remove(0);
        case.width = 1;
        case.height = 1;
        for (side, pixel) in [("web", [0, 0, 0, 255]), ("native", [255, 255, 255, 255])] {
            let path = temp.join(side).join(case.relative());
            fs::create_dir_all(path.parent().unwrap())?;
            bbt_render::write_png(&path, &pixel, 1, 1)?;
        }
        case.fixture = Some(serde_json::json!({"reference":"baseline"}));
        compare_paths(
            &temp.join("history"),
            &[case.clone()],
            "../web",
            "../native",
        )?;
        let rows: serde_json::Value =
            serde_json::from_slice(&fs::read(temp.join("history/report.json"))?)?;
        assert_eq!(rows[0]["policy"]["historical"], true);
        assert_eq!(rows[0]["status"], "review pixels");
        assert_eq!(rows[0]["changed_fraction"], 1.);
        assert!(
            fs::read_to_string(temp.join("history/report.md"))?
                .contains("1 cases; 0 require review")
        );
        case.fixture = None;
        compare_paths(&temp.join("current"), &[case], "../web", "../native")?;
        assert!(
            fs::read_to_string(temp.join("current/report.md"))?
                .contains("1 cases; 1 require review")
        );
        fs::remove_dir_all(temp)?;
        Ok(())
    }

    // keeps: invariant parity-geometry
    #[test]
    fn text_policy_requires_rects_and_baselines_even_when_pixels_pass() {
        let p = CasePolicy {
            diagram_body_advisory: false,
            historical: false,
            text: true,
            channel_tolerance: 8,
            changed_pixel_budget: 0.02,
            geometry_tolerance_px: Some(0.5),
            scope: "native component content",
        };
        let tree = serde_json::json!({"kind":"text","native":[0.,0.,100.,20.],"web":[0.,0.,100.5,20.],"baseline":{"native":15.,"web":15.5},"children":[]});
        let g = Geometry::from_tree(&tree);
        assert_eq!(p.status(0.02, Some(&g)), "within policy");
        assert_eq!(p.status(0.02001, Some(&g)), "review pixels");
        assert_eq!(p.status(0., None), "unproven geometry");
        let mut bad = tree.clone();
        bad["baseline"]["web"] = serde_json::json!(15.501);
        assert_eq!(
            p.status(0.01, Some(&Geometry::from_tree(&bad))),
            "review geometry"
        );
        bad["baseline"] = serde_json::Value::Null;
        assert_eq!(
            p.status(0., Some(&Geometry::from_tree(&bad))),
            "unproven geometry"
        );
    }

    // keeps: invariant parity-geometry
    #[test]
    fn vector_policy_requires_exact_geometry_and_keeps_other_pixel_budgets() -> Result<()> {
        let p=CasePolicy::for_case(&crate::paths::cases()[0])?;
        assert!(!p.text);assert_eq!(p.changed_pixel_budget,0.005);assert_eq!(p.geometry_tolerance_px,Some(0.));
        let mut tree=serde_json::json!({"kind":"box","native":[4.,8.,232.,64.],"web":[4.,8.,232.,64.],"children":[]});
        assert_eq!(p.status(0.005,Some(&Geometry::from_tree(&tree))),"within policy");
        assert_eq!(p.status(0.005001,Some(&Geometry::from_tree(&tree))),"review pixels");
        tree["native"][0]=serde_json::json!(4.000001);
        assert_eq!(p.status(0.,Some(&Geometry::from_tree(&tree))),"review geometry");
        assert_eq!(p.status(0.,None),"unproven geometry");
        assert_eq!(CasePolicy::for_case(&crate::materials::cases()[0])?.changed_pixel_budget,0.001);
        Ok(())
    }

    // keeps: invariant parity-geometry
    #[test]
    fn glyph_only_vectors_require_exact_geometry_and_waiting_kind_keeps_its_baseline() -> Result<()> {
        let mut case = crate::atoms::cases().into_iter().find(|c| c.component == "glyph").unwrap();
        let mut tree = serde_json::json!({"kind":"box","native":[4.,8.,12.,12.],"web":[4.,8.,12.,12.],"children":[]});
        for activity in ["active", "idle", "errored"] {
            case.fixture = Some(serde_json::json!({"layer":"atoms","atoms":[{"kind":"glyph","activity":activity}]}));
            let policy = CasePolicy::for_case(&case)?;
            assert!(!policy.text);
            assert_eq!(policy.geometry_tolerance_px, Some(0.));
            assert_eq!(policy.changed_pixel_budget, 0.005);
            assert_eq!(policy.status(0.005, Some(&Geometry::from_tree(&tree))), "within policy");
            assert_eq!(policy.status(0.005001, Some(&Geometry::from_tree(&tree))), "review pixels");
            assert_eq!(policy.status(0., None), "unproven geometry");
            let mut shifted = tree.clone();
            shifted["native"][0] = serde_json::json!(4.000001);
            assert_eq!(policy.status(0., Some(&Geometry::from_tree(&shifted))), "review geometry");
        }
        case.fixture = Some(serde_json::json!({"layer":"atoms","atoms":[{"kind":"glyph","activity":"waiting","wait_kind":"question"}]}));
        let policy = CasePolicy::for_case(&case)?;
        assert!(policy.text);
        assert_eq!(policy.geometry_tolerance_px, Some(0.5));
        assert_eq!(policy.changed_pixel_budget, 0.02);
        tree["kind"] = serde_json::json!("text");
        assert_eq!(policy.status(0., Some(&Geometry::from_tree(&tree))), "unproven geometry");
        tree["baseline"] = serde_json::json!({"native":10.,"web":10.});
        assert_eq!(policy.status(0.02, Some(&Geometry::from_tree(&tree))), "within policy");
        Ok(())
    }

    // keeps: invariant parity-geometry
    #[test]
    fn one_percent_pixel_error_passes_only_the_text_case_with_measured_geometry() -> Result<()> {
        let temp = std::env::temp_dir().join(format!(
            "bboxybook-policy-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let mut text = crate::components::cases().remove(0);
        text.fixture =
            Some(serde_json::json!({"layer":"components","component":{"tree":{"kind":"text"}}}));
        let pixel = crate::materials::cases().remove(0);
        for case in [&text, &pixel] {
            for (folder, changed) in [("web", false), ("native", true)] {
                let path = temp.join(folder).join(case.relative());
                fs::create_dir_all(path.parent().unwrap())?;
                let mut bytes = [0, 0, 0, 255].repeat(100);
                if changed {
                    bytes[0..4].copy_from_slice(&[255; 4]);
                }
                bbt_render::write_png(&path, &bytes, 100, 1)?;
            }
        }
        fs::write(
            temp.join("native/layouts.json"),
            serde_json::to_vec(
                &serde_json::json!([{"key":text.relative(),"tree":{"kind":"text","native":[0,0,100,1],"web":[0,0,100,1],"baseline":{"native":1,"web":1},"children":[]}}]),
            )?,
        )?;
        compare_paths(&temp, &[text, pixel], "web", "native")?;
        let rows: serde_json::Value = serde_json::from_slice(&fs::read(temp.join("report.json"))?)?;
        let rows = rows.as_array().unwrap();
        assert!(rows.iter().any(|r| r["policy"]["text"] == true
            && r["policy"]["changed_pixel_budget"] == 0.02
            && r["status"] == "within policy"));
        assert!(rows.iter().any(|r| r["policy"]["text"] == false
            && r["policy"]["changed_pixel_budget"] == 0.001
            && r["status"] == "review pixels"));
        assert!(fs::read_to_string(temp.join("report.md"))?.contains("2% + rect/baseline"));
        fs::remove_dir_all(temp)?;
        Ok(())
    }
}
