// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Retained composition only. All measurements use the host's real text pipeline.
use super::*;
use bbt_ui::{
    self as ui, components as c,
    modules::document_modal::{Diagram, Document, DocumentModal, Provenance},
};
use bbt_ui_model::{
    STYLE, TOKENS,
    layout::{Axis, Box_, Child, Insets, Rect, Size, TextStyle, solve_box},
};
use unicode_segmentation::UnicodeSegmentation;

fn named(key: impl Into<String>, element: c::Element) -> c::Element {
    c::Element::Named {
        name: key.into(),
        content: Box::new(element),
    }
}
fn style(fill: ui::Color, alpha: f32, radius: f32, pad: [f32; 4]) -> ui::Style {
    let mut s = ui::Style::new(ui::Preset::Card);
    s.overrides.material = Some(ui::Material::Flat);
    s.overrides.fill = Some(ui::Paint {
        color: fill,
        alpha: ui::Alpha::Value(alpha),
    });
    s.overrides.border = Some(ui::Border {
        width: ui::Length::Px(0.),
        paint: ui::Paint::solid(ui::Color::Transparent),
        outside: false,
    });
    s.overrides.shadow = Some(ui::Shadow::None);
    s.overrides.radii = Some([ui::Length::Px(radius); 4]);
    s.overrides.padding = Some(pad.map(ui::Length::Px));
    s
}
fn plain(pad: [f32; 4]) -> ui::Style {
    style(ui::Color::Transparent, 0., 0., pad)
}
fn border(mut s: ui::Style, ctx: ui::Context, sides: [bool; 4]) -> ui::Style {
    let mut rgba = bbt_ui_model::draw::Color::hex(ctx.theme.palette().line).0;
    rgba[3] *= STYLE.material.hairline_alpha as f32;
    s.overrides.border = Some(ui::Border {
        width: ui::Length::Px(STYLE.material.hairline_px as f32),
        paint: ui::Paint::solid(ui::Color::Rgba(rgba)),
        outside: false,
    });
    s.overrides.border_sides = Some(sides);
    s
}
fn column(
    key: impl Into<String>,
    style: ui::Style,
    gap: f32,
    children: Vec<c::Item>,
) -> c::Element {
    let mut b = c::Box::new(style, children);
    b.direction = Axis::Column;
    b.align = c::Alignment::Stretch;
    b.gap = ui::Length::Px(gap);
    named(key, c::Element::Box(b))
}
fn row(key: impl Into<String>, style: ui::Style, gap: f32, children: Vec<c::Item>) -> c::Element {
    let mut b = c::Box::new(style, children);
    b.gap = ui::Length::Px(gap);
    named(key, c::Element::Box(b))
}
fn fixed(e: c::Element, n: f32) -> c::Item {
    c::Item {
        element: e,
        extent: c::Extent::Fixed(n),
    }
}
fn natural(e: c::Element) -> c::Item {
    c::Item {
        element: e,
        extent: c::Extent::Content {
            grow: 0.,
            shrink: 0.,
            min: 0.,
            max: None,
            max_fraction: None,
        },
    }
}
fn spacer(h: f32) -> c::Item {
    fixed(c::Element::Spacer, h)
}
fn text(key: impl Into<String>, value: impl Into<String>, font: ui::Text) -> c::Element {
    named(key, c::Element::Text(c::Text::new(value, font)))
}
fn nowrap(key: impl Into<String>, value: impl Into<String>, font: ui::Text) -> c::Element {
    let mut t = c::Text::new(value, font);
    t.wrap = false;
    named(key, c::Element::Text(t))
}
fn font(step: ui::TypeStep, weight: u16, mono: bool, paint: ui::Color) -> ui::Text {
    ui::Text {
        step,
        weight,
        mono,
        paint: ui::Paint::solid(paint),
        line_height: 1.6,
        ..Default::default()
    }
}
fn measure_style(f: ui::Text) -> TextStyle {
    TextStyle {
        size: f.size.unwrap_or_else(|| f.step.pixels()),
        weight: f.weight,
        mono: f.mono,
        italic: f.italic,
        tracking_em: f.tracking_em,
    }
}
fn size(e: &c::Element, w: f32, ctx: ui::Context, m: &dyn c::Measure) -> [f32; 2] {
    e.natural(w, ctx, m)
        .expect("valid native document geometry")
        .0
}

impl Frontmatter {
    pub fn string(&self, key: &str) -> Option<String> {
        self.fields.get(key).map(|v| match v {
            serde_yaml::Value::String(s) => s.clone(),
            _ => serde_yaml::to_string(v)
                .unwrap_or_default()
                .trim()
                .to_owned(),
        })
    }
    pub fn strings(&self, key: &str) -> Vec<String> {
        let display = |value: &serde_yaml::Value| {
            if key == "links"
                && let serde_yaml::Value::Mapping(link) = value
                && let Some(target) = link.get("to").and_then(serde_yaml::Value::as_str)
            {
                let Some(relation) = link.get("rel").and_then(serde_yaml::Value::as_str) else {
                    return target.to_owned();
                };
                if target.starts_with("[[") && target.ends_with("]]") {
                    let weight = link
                        .get("weight")
                        .or_else(|| link.get("w"))
                        .and_then(serde_yaml::Value::as_f64)
                        .filter(|w| w.is_finite() && *w >= 0.)
                        .map(|w| format!(":{w}"))
                        .unwrap_or_default();
                    return format!("{target}{{{relation}{weight}}}");
                }
                return format!("{target} · {relation}");
            }
            match value {
                serde_yaml::Value::String(s) => s.clone(),
                _ => serde_yaml::to_string(value)
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            }
        };
        match self.fields.get(key) {
            Some(serde_yaml::Value::Sequence(values)) => values.iter().map(display).collect(),
            Some(value) => vec![display(value)],
            None => vec![],
        }
    }
}
impl Markdown {
    /// Project known index fields; cryptographic evidence is deliberately not
    /// manufactured from a signature-shaped YAML string.
    pub fn document(&self, path: &str) -> Document {
        let f = &self.frontmatter;
        let title = f
            .string("title")
            .or_else(|| {
                self.blocks.iter().find_map(|b| {
                    if let BlockKind::Heading { content, .. } = &b.kind {
                        Some(Inline::plain_text(content))
                    } else {
                        None
                    }
                })
            })
            .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path).into());
        Document {
            kind: f.string("type"),
            number: f.number(),
            id: f.string("id").unwrap_or_default(),
            path: path.into(),
            title,
            status: f.string("status"),
            assignee: f.string("assignee"),
            role: f.string("role"),
            parent: f.string("parent"),
            children: f.strings("children"),
            depends_on: f.strings("depends_on"),
            links: f.strings("links"),
            allowed_paths: f.strings("allowed_paths"),
            verify: f.string("verify"),
            created: f.string("created"),
            updated: f.string("updated"),
            superseded_by: f.string("superseded_by"),
            broken: f.error.clone(),
            body: self.source.clone(),
            prov: Provenance {
                created_by: f.string("created_by").unwrap_or_default(),
                updated_by: f.string("updated_by"),
                derived_from: f.string("derived_from"),
                digest: f.string("digest").unwrap_or_default(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    /// Compose a previously prepared body. No lexing or IO occurs here.
    pub fn highlighted_body_element(
        &self,
        highlights: &crate::highlight::Highlights,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
    ) -> c::Element {
        let table_width = finite_width(width);
        Render {
            ctx,
            m,
            width: table_width.min(STYLE.spacing.doc_measure as f32),
            table_width,
            fragment_words: false,
            diagrams: &[],
            record_links: None,
            scrolls: None,
            provenance_expanded: false,
            highlights: Some(highlights),
            transcript: false,
        }
        .blocks(&self.blocks, "")
    }
    /// A conversation transcript: highlighted like `highlighted_body_element`, but a
    /// host with no inner horizontal scroll gives diagrams the full column.
    pub fn transcript_body_element(
        &self,
        highlights: &crate::highlight::Highlights,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
    ) -> c::Element {
        let table_width = finite_width(width);
        Render {
            ctx,
            m,
            width: table_width.min(STYLE.spacing.doc_measure as f32),
            table_width,
            fragment_words: false,
            diagrams: &[],
            record_links: None,
            scrolls: None,
            provenance_expanded: false,
            highlights: Some(highlights),
            transcript: true,
        }
        .blocks(&self.blocks, "")
    }
    /// Entire Markdown presentation, including generic YAML fields.
    pub fn element(&self, ctx: ui::Context, m: &dyn c::Measure, width: f32) -> c::Element {
        self.element_with_title(ctx, m, width, None)
    }
    fn element_with_title(
        &self,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
        title: Option<&str>,
    ) -> c::Element {
        let table_width = finite_width(width);
        let width = table_width.min(STYLE.spacing.doc_measure as f32);
        let r = Render {
            ctx,
            m,
            width,
            table_width,
            fragment_words: false,
            diagrams: &[],
            record_links: None,
            scrolls: None,
            provenance_expanded: false,
            highlights: None,
            transcript: false,
        };
        let mut children = vec![];
        if !self.frontmatter.fields.is_empty() || self.frontmatter.error.is_some() {
            children.push(r.metadata(&self.frontmatter, &[]).into());
            children.push(spacer(STYLE.spacing.s7 as f32));
        }
        children.push(r.blocks(self.display_blocks(title), "").into());
        column("markdown", plain([0.; 4]), 0., children)
    }
    /// Body seam used by DocumentModal. Diagram records carry Source/scroll
    /// state; their illustrative graph geometry is not consumed.
    pub fn body_element(
        &self,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
        diagrams: &[Diagram],
    ) -> c::Element {
        self.body_element_with_title(None, ctx, m, width, diagrams)
    }
    /// A header is already visible. Suppress only the lab's matching leading
    /// ATX H1; retain the original Markdown bytes and every other heading.
    pub fn body_element_with_title(
        &self,
        title: Option<&str>,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
        diagrams: &[Diagram],
    ) -> c::Element {
        let table_width = finite_width(width);
        let width = table_width.min(STYLE.spacing.doc_measure as f32);
        let r = Render {
            ctx,
            m,
            width,
            table_width,
            fragment_words: false,
            diagrams,
            record_links: None,
            scrolls: None,
            provenance_expanded: false,
            highlights: None,
            transcript: false,
        };
        r.blocks(self.display_blocks(title), "")
    }
    /// Body with authoritative record resolutions; missing targets stay inert.
    pub fn body_element_with_links(
        &self,
        title: Option<&str>,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
        diagrams: &[Diagram],
        links: &ui::modules::document_modal::controller::RecordLinks,
    ) -> c::Element {
        Render {
            ctx,
            m,
            width: finite_width(width).min(STYLE.spacing.doc_measure as f32),
            table_width: finite_width(width),
            fragment_words: false,
            diagrams,
            record_links: Some(links),
            scrolls: None,
            provenance_expanded: false,
            highlights: None,
            transcript: false,
        }
        .blocks(self.display_blocks(title), "")
    }
    /// A live provider retains generic frontmatter alongside the known header
    /// fields. No YAML bytes or verification badge are reconstructed here.
    pub fn hosted_body_element(
        &self,
        title: &str,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
        links: &ui::modules::document_modal::controller::RecordLinks,
        scrolls: &std::collections::BTreeMap<String, f32>,
    ) -> c::Element {
        let r = Render {
            ctx,
            m,
            width: finite_width(width).min(STYLE.spacing.doc_measure as f32),
            table_width: finite_width(width),
            fragment_words: false,
            diagrams: &[],
            record_links: Some(links),
            scrolls: Some(scrolls),
            provenance_expanded: false,
            highlights: None,
            transcript: false,
        };
        self.hosted_body(title, &r)
    }
    /// The native host retains disclosure and horizontal-scroll state together.
    /// Presentation never removes or rewrites the provider's evidence values.
    pub fn hosted_body_element_with_controller(
        &self,
        title: &str,
        ctx: ui::Context,
        m: &dyn c::Measure,
        width: f32,
        links: &ui::modules::document_modal::controller::RecordLinks,
        control: &ui::modules::document_modal::controller::Controller,
    ) -> c::Element {
        let r = Render {
            ctx,
            m,
            width: finite_width(width).min(STYLE.spacing.doc_measure as f32),
            table_width: finite_width(width),
            fragment_words: false,
            diagrams: &[],
            record_links: Some(links),
            scrolls: Some(control.horizontal()),
            provenance_expanded: control.provenance_expanded,
            highlights: None,
            transcript: false,
        };
        self.hosted_body(title, &r)
    }
    fn hosted_body(&self, title: &str, r: &Render<'_>) -> c::Element {
        let typed = self.frontmatter.fields.contains_key("type");
        let extra: Vec<_> = self
            .frontmatter
            .fields
            .keys()
            .filter(|key| {
                !typed || (!KNOWN_FIELDS.contains(&key.as_str()) && key.as_str() != "number")
            })
            .cloned()
            .collect();
        let body = r.blocks(self.display_blocks(Some(title)), "");
        if extra.is_empty() {
            body
        } else {
            column(
                "body-with-metadata",
                plain([0.; 4]),
                STYLE.spacing.s7 as f32,
                vec![r.metadata(&self.frontmatter, &extra).into(), body.into()],
            )
        }
    }
    fn display_blocks(&self, title: Option<&str>) -> &[Block] {
        let Some(title) = title.filter(|title| !title.is_empty()) else {
            return &self.blocks;
        };
        let Some(line) = self
            .source
            .get(self.body_start..)
            .and_then(|body| body.lines().find(|line| !line.trim().is_empty()))
        else {
            return &self.blocks;
        };
        let normalize = |value: &str| {
            value
                .to_lowercase()
                .chars()
                .map(|c| {
                    if matches!(c, '\u{2012}'..='\u{2015}') {
                        '-'
                    } else {
                        c
                    }
                })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        if let Some(h1) = line.strip_prefix("# ")
            && normalize(h1) == normalize(title)
            && matches!(
                self.blocks.first().map(|b| &b.kind),
                Some(BlockKind::Heading { level: 1, .. })
            )
        {
            &self.blocks[1..]
        } else {
            &self.blocks
        }
    }
    pub fn modal_element(
        &self,
        path: &str,
        modal: bool,
        viewport: [f32; 2],
        ctx: ui::Context,
        m: &dyn c::Measure,
    ) -> c::Element {
        let shell = DocumentModal {
            document: self.document(path),
            modal,
            viewport,
            ..Default::default()
        };
        shell.element_with_body(ctx, m, viewport, &|w| {
            let title = if shell.document.title.is_empty() {
                &shell.document.path
            } else {
                &shell.document.title
            };
            if shell.document.kind.is_none() {
                self.element_with_title(ctx, m, w, Some(title))
            } else {
                let table_width = finite_width(w);
                let width = table_width.min(STYLE.spacing.doc_measure as f32);
                let r = Render {
                    ctx,
                    m,
                    width,
                    table_width,
                    fragment_words: false,
                    diagrams: &[],
                    record_links: None,
                    scrolls: None,
                    provenance_expanded: false,
                    highlights: None,
                    transcript: false,
                };
                let extra: Vec<_> = self
                    .frontmatter
                    .fields
                    .keys()
                    .filter(|k| !KNOWN_FIELDS.contains(&k.as_str()) && k.as_str() != "number")
                    .cloned()
                    .collect();
                if extra.is_empty() {
                    r.blocks(self.display_blocks(Some(title)), "")
                } else {
                    column(
                        "body-with-metadata",
                        plain([0.; 4]),
                        STYLE.spacing.s7 as f32,
                        vec![
                            r.metadata(&self.frontmatter, &extra).into(),
                            r.blocks(self.display_blocks(Some(title)), "").into(),
                        ],
                    )
                }
            }
        })
    }
}
const KNOWN_FIELDS: &[&str] = &[
    "type",
    "id",
    "title",
    "status",
    "assignee",
    "role",
    "parent",
    "children",
    "depends_on",
    "links",
    "allowed_paths",
    "verify",
    "created",
    "updated",
    "superseded_by",
    "created_by",
    "updated_by",
    "derived_from",
    "digest",
];
/// A frontmatter value as a reader sees it: no YAML quoting or list dashes.
/// Scalars print bare, a scalar list joins on commas, maps print `key: value`
/// lines with nested values indented beneath their key.
fn plain_value(value: &serde_yaml::Value, depth: usize) -> String {
    use serde_yaml::Value as V;
    let scalar = |v: &V| match v {
        V::String(s) => Some(s.clone()),
        V::Null => Some(String::new()),
        V::Bool(b) => Some(b.to_string()),
        V::Number(n) => Some(n.to_string()),
        _ => None,
    };
    if let Some(s) = scalar(value) {
        return s;
    }
    let pad = "  ".repeat(depth);
    match value {
        V::Sequence(items) if items.iter().all(|v| scalar(v).is_some()) => items
            .iter()
            .filter_map(scalar)
            .collect::<Vec<_>>()
            .join(", "),
        V::Sequence(items) => items
            .iter()
            .map(|v| format!("{pad}{}", plain_value(v, depth + 1).trim_start()))
            .collect::<Vec<_>>()
            .join("\n"),
        V::Mapping(map) => map
            .iter()
            .map(|(k, v)| {
                let k = scalar(k).unwrap_or_default();
                match scalar(v) {
                    Some(s) => format!("{pad}{k}: {s}"),
                    None => format!("{pad}{k}:\n{}", plain_value(v, depth + 1)),
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        V::Tagged(tagged) => plain_value(&tagged.value, depth),
        _ => String::new(),
    }
}
fn finite_width(width: f32) -> f32 {
    if width.is_finite() { width.max(0.) } else { 0. }
}

struct Render<'a> {
    ctx: ui::Context,
    m: &'a dyn c::Measure,
    width: f32,
    table_width: f32,
    /// A transcript host without inner horizontal scroll: diagrams take the
    /// enclosing column like tables instead of the reading measure.
    transcript: bool,
    fragment_words: bool,
    diagrams: &'a [Diagram],
    record_links: Option<&'a ui::modules::document_modal::controller::RecordLinks>,
    scrolls: Option<&'a std::collections::BTreeMap<String, f32>>,
    provenance_expanded: bool,
    highlights: Option<&'a crate::highlight::Highlights>,
}
#[derive(Clone)]
enum Piece {
    Code {
        value: String,
        font: ui::Text,
        target: Option<String>,
    },
    Text {
        value: String,
        font: ui::Text,
        strike: bool,
        underline: bool,
        target: Option<String>,
    },
    Wiki {
        target: String,
        display: String,
        relation: Option<String>,
        weight: Option<f32>,
    },
    /// `[[Done]]`: a word from the emphasis vocabulary, drawn as a pill.
    Pill(bbt_ui_model::emphasis::Pill),
    Image(super::ImageAsset),
    Break,
}
fn code_font(font: ui::Text) -> ui::Text {
    ui::Text {
        mono: true,
        size: Some(font.size.unwrap_or_else(|| font.step.pixels()) * 0.88),
        line_height: 1.25,
        ..font
    }
}
impl Render<'_> {
    fn blocks(&self, blocks: &[Block], prefix: &str) -> c::Element {
        // Tables use their actual enclosing column. Keep ordinary prose and
        // true-size figure viewports on their existing readable measure.
        // Origin: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
        let wide_block = |b: &Block| match &b.kind {
            BlockKind::Table { .. } => true,
            BlockKind::Code { info, .. } => {
                self.transcript && info.split_whitespace().next() == Some("mermaid")
            }
            _ => false,
        };
        let wide_tables = blocks.iter().any(wide_block);
        let width = if wide_tables {
            self.table_width
        } else {
            self.width
        };
        let mut children = vec![];
        let mut previous_bottom = 0.;
        for (i, b) in blocks.iter().enumerate() {
            let key = if prefix.is_empty() {
                format!("block{i}")
            } else {
                format!("{prefix}/block{i}")
            };
            let (e, top, bottom) = self.block(b, &key);
            let e = if width > self.width && !wide_block(b) {
                row(
                    format!("{key}/measure"),
                    plain([0.; 4]),
                    0.,
                    vec![fixed(e, self.width)],
                )
            } else {
                e
            };
            if i > 0 {
                children.push(spacer(f32::max(previous_bottom, top)))
            }
            children.push(e.into());
            previous_bottom = bottom;
        }
        let mut s = plain([0.; 4]);
        s.overrides.width = Some(ui::Length::Px(width));
        row(
            if prefix.is_empty() {
                "body-slot".into()
            } else {
                format!("{prefix}/slot")
            },
            plain([0.; 4]),
            0.,
            vec![fixed(
                column(
                    if prefix.is_empty() {
                        "body".to_owned()
                    } else {
                        prefix.to_owned()
                    },
                    s,
                    0.,
                    children,
                ),
                width,
            )],
        )
    }
    fn block(&self, b: &Block, key: &str) -> (c::Element, f32, f32) {
        let body = font(ui::TypeStep::Body, 400, false, ui::Color::Foreground);
        match &b.kind {
            BlockKind::Paragraph(p) => (
                self.rich(key, p, body),
                STYLE.spacing.s2 as f32,
                STYLE.spacing.s4 as f32,
            ),
            BlockKind::Heading { level, content } => (
                self.rich(
                    key,
                    content,
                    ui::Text {
                        // Heading baseline: reuse the existing named type scale.
                        size: Some(match level {
                            1 => STYLE.r#type.doc_title,
                            2 => STYLE.r#type.heading,
                            3 => STYLE.r#type.subtitle,
                            4 => STYLE.r#type.doc_heading,
                            5 => STYLE.r#type.body,
                            _ => STYLE.r#type.section,
                        } as f32),
                        ..font(ui::TypeStep::Body, 700, false, ui::Color::Foreground)
                    },
                ),
                STYLE.spacing.s7 as f32,
                STYLE.spacing.s2 as f32,
            ),
            BlockKind::Code { info, text } => {
                let language = info.split_whitespace().next();
                if language == Some("mermaid") {
                    let mut options = self
                        .diagrams
                        .iter()
                        .find(|d| d.source.trim_end() == text.trim_end())
                        .map(|d| crate::mermaid::Options {
                            show_source: d.show_source,
                            scroll_x: d.scroll_x,
                        })
                        .unwrap_or_default();
                    if let Some(offset) = self
                        .scrolls
                        .and_then(|scrolls| scrolls.get(&format!("{key}/drawing")))
                    {
                        options.scroll_x = *offset;
                    }
                    (
                        named(
                            key,
                            crate::mermaid::element_with_key(
                                key,
                                text,
                                if self.transcript {
                                    self.table_width
                                } else {
                                    self.width
                                },
                                self.ctx,
                                self.m,
                                options,
                            ),
                        ),
                        0.,
                        0.,
                    )
                } else {
                    let spans = self.highlights.and_then(|h| h.spans(b));
                    // The mdxcn frame belongs to the document viewer
                    // (document-viewer.md, Figures). A transcript keeps its
                    // plain code panel: framing it there (38c63286) panicked
                    // every harness code card and moved transcript geometry.
                    let code = if self.transcript && language == Some("json") {
                        self.code_spans(key, text, 1.35, spans, Some("JSON"))
                    } else if self.transcript {
                        self.code_spans(key, text, 1.6, spans, None)
                    } else {
                        let caption = language.map(str::to_uppercase);
                        self.framed_code(key, text, caption.as_deref(), spans)
                    };
                    (
                        code,
                        ui::TypeStep::Caption.pixels(),
                        ui::TypeStep::Caption.pixels(),
                    )
                }
            }
            BlockKind::List { start, items } => {
                let mut indent = STYLE.spacing.s9 as f32;
                let style = measure_style(body);
                let markers = (0..items.len())
                    .map(|i| {
                        if let Some(start) = start {
                            let label = format!("{}.", start.saturating_add(i as u64));
                            let offset = self.m.width(&label, &style).ceil() + 6.;
                            indent = indent.max(offset);
                            (label, offset)
                        } else {
                            ("•".into(), 12.)
                        }
                    })
                    .collect::<Vec<_>>();
                let inner = Render {
                    width: (self.width - indent).max(0.),
                    table_width: (self.width - indent).max(0.),
                    ..*self
                };
                let mut rows = vec![];
                for (i, (blocks, (label, offset))) in items.iter().zip(markers).enumerate() {
                    let item_key = format!("{key}/li{i}");
                    let child = if let [
                        Block {
                            kind: BlockKind::Paragraph(p),
                            ..
                        },
                    ] = blocks.as_slice()
                    {
                        inner.rich(&item_key, p, body)
                    } else {
                        inner.blocks(blocks, &item_key)
                    };
                    let h = size(&child, inner.width, self.ctx, self.m)[1];
                    let marker = nowrap(format!("{key}/bullet{i}"), label, body);
                    let lh = (body.step.pixels() * body.line_height * 64.).floor() / 64.;
                    rows.push(
                        c::Element::Layers {
                            base: Box::new(child),
                            overlays: vec![c::Placed {
                                content: marker,
                                left: -offset,
                                bottom: h - lh,
                            }],
                        }
                        .into(),
                    );
                }
                (
                    column(key, plain([0., 0., 0., indent]), 0., rows),
                    STYLE.spacing.s2 as f32,
                    STYLE.spacing.s5 as f32,
                )
            }
            BlockKind::Quote(blocks) => {
                let pad = STYLE.spacing.s6 as f32;
                let inner = Render {
                    width: (self.width - pad * 2. - 2.).max(0.),
                    table_width: (self.width - pad * 2. - 2.).max(0.),
                    ..*self
                };
                let mut s = plain([STYLE.spacing.s2 as f32, pad, STYLE.spacing.s2 as f32, pad]);
                s.overrides.border = Some(ui::Border {
                    width: ui::Length::Px(2.),
                    paint: ui::Paint::solid(ui::Color::Muted),
                    outside: false,
                });
                s.overrides.border_sides = Some([false, false, false, true]);
                (
                    column(
                        key,
                        s,
                        0.,
                        vec![inner.blocks(blocks, &format!("{key}/quote")).into()],
                    ),
                    STYLE.spacing.s2 as f32,
                    STYLE.spacing.s4 as f32,
                )
            }
            BlockKind::Callout { kind, blocks } => {
                // Adapted from mdxcn (MIT), https://github.com/shadcn-labs/mdxcn,
                // registry/default/callout/callout.tsx: one glyph per type, the
                // type as the frame title. Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
                let (glyph, tone) = match kind.as_str() {
                    "tip" => ("+", ui::Color::Accent),
                    "important" | "warning" => ("!", ui::Color::Accent),
                    "caution" => (
                        "\u{d7}",
                        ui::Color::Rgba(
                            bbt_ui_model::draw::Color::hex(TOKENS.color.state.errored).0,
                        ),
                    ),
                    _ => ("i", ui::Color::Muted),
                };
                let gutter = STYLE.spacing.s7 as f32;
                let pad = STYLE.spacing.s5 as f32;
                let inset = self.corner_size()[0];
                let inner = Render {
                    width: (self.width - inset - pad * 2. - gutter - 2.).max(0.),
                    table_width: (self.width - inset - pad * 2. - gutter - 2.).max(0.),
                    ..*self
                };
                let mark = nowrap(
                    format!("{key}/glyph"),
                    glyph,
                    ui::Text {
                        line_height: 1.6,
                        ..font(ui::TypeStep::Body, 700, true, tone)
                    },
                );
                let content = row(
                    format!("{key}/callout"),
                    plain([0.; 4]),
                    0.,
                    vec![
                        fixed(mark, gutter),
                        natural(inner.blocks(blocks, &format!("{key}/callout"))),
                    ],
                );
                (
                    self.frame(
                        key,
                        Some(&kind.to_uppercase()),
                        ui::Color::Transparent,
                        content,
                    ),
                    STYLE.spacing.s6 as f32,
                    STYLE.spacing.s6 as f32,
                )
            }
            BlockKind::Table {
                align,
                header,
                rows,
            } => (
                Render {
                    width: self.table_width,
                    ..*self
                }
                .table(key, align, header, rows, true),
                STYLE.spacing.s4 as f32,
                STYLE.spacing.s4 as f32,
            ),
            BlockKind::Footnote { label, blocks } => {
                let heading = nowrap(
                    format!("{key}/label"),
                    format!("[{label}]"),
                    font(ui::TypeStep::Caption, 600, false, ui::Color::Muted),
                );
                (
                    column(
                        key,
                        plain([0.; 4]),
                        STYLE.spacing.s1 as f32,
                        vec![
                            heading.into(),
                            Render {
                                table_width: self.width,
                                ..*self
                            }
                            .blocks(blocks, &format!("{key}/note"))
                            .into(),
                        ],
                    ),
                    STYLE.spacing.s4 as f32,
                    STYLE.spacing.s4 as f32,
                )
            }
            BlockKind::Rule => {
                let mut s = style(
                    ui::Color::Line,
                    STYLE.material.hairline_alpha as f32,
                    0.,
                    [0.; 4],
                );
                s.overrides.height = Some(ui::Length::Px(STYLE.material.hairline_px as f32));
                (
                    row(key, s, 0., vec![]),
                    STYLE.spacing.s7 as f32,
                    STYLE.spacing.s7 as f32,
                )
            }
            BlockKind::Html(value) => (
                self.code(key, value, 1.6),
                STYLE.spacing.s4 as f32,
                STYLE.spacing.s4 as f32,
            ),
        }
    }
    fn pieces(
        values: &[Inline],
        f: ui::Text,
        strike: bool,
        underline: bool,
        target: Option<&str>,
        out: &mut Vec<Piece>,
    ) {
        for value in values {
            let text = |value: String, font: ui::Text| Piece::Text {
                value,
                font,
                strike,
                underline,
                target: target.map(str::to_owned),
            };
            match value {
                Inline::Text(s) => {
                    for (run, tone) in marks(s) {
                        out.push(text(run, tone_font(f, tone)))
                    }
                }
                Inline::Code(s) => out.push(Piece::Code {
                    value: s.clone(),
                    font: f,
                    target: target.map(str::to_owned),
                }),
                Inline::Emphasis(s) => Self::pieces(
                    s,
                    ui::Text { italic: true, ..f },
                    strike,
                    underline,
                    target,
                    out,
                ),
                Inline::Strong(s) => Self::pieces(
                    &with_action(s),
                    ui::Text { weight: 700, ..f },
                    strike,
                    underline,
                    target,
                    out,
                ),
                Inline::Strike(s) => Self::pieces(s, f, true, underline, target, out),
                Inline::Link {
                    target, content, ..
                } => Self::pieces(
                    content,
                    ui::Text {
                        paint: ui::Paint::solid(ui::Color::Accent),
                        ..f
                    },
                    strike,
                    true,
                    Some(target),
                    out,
                ),
                Inline::WikiLink {
                    target, display, ..
                } if let Some(pill) = bbt_ui_model::emphasis::pill(display)
                    .or_else(|| bbt_ui_model::emphasis::pill(target)) =>
                {
                    out.push(Piece::Pill(pill))
                }
                Inline::WikiLink {
                    target,
                    display,
                    relation,
                    weight,
                } => out.push(Piece::Wiki {
                    target: target.clone(),
                    display: display.clone(),
                    relation: relation.clone(),
                    weight: *weight,
                }),
                Inline::Footnote(label) => out.push(text(
                    format!("[{label}]"),
                    ui::Text {
                        step: ui::TypeStep::Micro,
                        size: None,
                        paint: ui::Paint::solid(ui::Color::Accent),
                        ..f
                    },
                )),
                Inline::Task(done) => {
                    out.push(text(if *done { "☑ ".into() } else { "☐ ".into() }, f))
                }
                Inline::SoftBreak => out.push(text(" ".into(), f)),
                Inline::HardBreak => out.push(Piece::Break),
                Inline::Image {
                    asset: Some(asset), ..
                } => out.push(Piece::Image(asset.clone())),
                Inline::Image { target, alt, .. } => out.push(text(
                    format!("[image: {alt}] ({target})"),
                    ui::Text {
                        paint: ui::Paint::solid(ui::Color::Muted),
                        ..f
                    },
                )),
            }
        }
    }
    fn rich(&self, key: &str, values: &[Inline], f: ui::Text) -> c::Element {
        let mut pieces = vec![];
        Self::pieces(values, f, false, false, None, &mut pieces);
        // A heading or a line's leading bold label takes its word's symbol.
        let lead = match values.first() {
            Some(Inline::Strong(s)) => Some(Inline::plain_text(s)),
            _ if values.iter().all(|v| matches!(v, Inline::Text(_))) => {
                Some(Inline::plain_text(values))
            }
            _ => None,
        };
        if let Some(symbol) = lead
            .filter(|t| bbt_ui_model::emphasis::action(t).is_none())
            .and_then(|t| bbt_ui_model::emphasis::label(&t))
        {
            pieces.insert(
                0,
                Piece::Text {
                    value: format!("{symbol} "),
                    font: ui::Text {
                        paint: ui::Paint::solid(ui::Color::Accent),
                        weight: 700,
                        ..f
                    },
                    strike: false,
                    underline: false,
                    target: None,
                },
            );
        }
        if !self.fragment_words
            && pieces.iter().all(|p| {
                matches!(
                    p,
                    Piece::Text {
                        strike: false,
                        underline: false,
                        ..
                    } | Piece::Break
                )
            })
            && !pieces.iter().any(|p| match p {
                Piece::Text { value, font, .. } => value
                    .split_whitespace()
                    .any(|word| self.m.width(word, &measure_style(*font)) > self.width),
                _ => false,
            })
        {
            let mut t = c::Text::new("", f);
            t.runs.clear();
            for p in pieces {
                match p {
                    Piece::Text { value, font, .. } => {
                        t.runs.push(c::TextRun { value, style: font })
                    }
                    Piece::Break => t.runs.push(c::TextRun {
                        value: "\n".into(),
                        style: f,
                    }),
                    _ => unreachable!(),
                }
            }
            if t.runs.is_empty() {
                t.runs.push(c::TextRun {
                    value: String::new(),
                    style: f,
                })
            }
            return named(key, c::Element::Text(t));
        }
        let mut lines = vec![];
        let mut children = vec![];
        let mut i = 0;
        for p in pieces {
            match p {
                Piece::Code {
                    value,
                    font,
                    target,
                } => {
                    // One semantic code span owns its measured padding and
                    // background. Text never carries fake spaces or font-size
                    // markers for a host's post-layout decoration pass.
                    // Adapted from bboxy450-harness gui/rich.rs chip appearance:
                    // https://github.com/bboxy450/bboxy450-harness
                    // Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
                    let code_font = code_font(font);
                    let hair = STYLE.material.hairline_px as f32;
                    let pad = STYLE.spacing.s2 as f32;
                    let inner = Render {
                        width: (self.width - 2. * (pad + hair)).max(1.),
                        ..*self
                    };
                    for fragment in inner.fragments(&value, code_font) {
                        let part = format!("{key}/code{i}");
                        i += 1;
                        let mut t = c::Text::new(fragment, code_font);
                        t.preserve_whitespace = true;
                        let mut capsule = style(
                            ui::Color::Foreground,
                            0.07,
                            STYLE.radius.tag as f32,
                            [hair, pad, hair, pad],
                        );
                        capsule.overrides.border = Some(ui::Border {
                            width: ui::Length::Px(hair),
                            paint: ui::Paint {
                                color: ui::Color::Foreground,
                                alpha: ui::Alpha::Value(0.10),
                            },
                            outside: false,
                        });
                        let mut b = c::Box::new(
                            capsule,
                            vec![named(format!("{part}/text"), c::Element::Text(t)).into()],
                        );
                        b.gap = ui::Length::Px(0.);
                        b.align = c::Alignment::Baseline;
                        children.push(c::Item {
                            element: {
                                let element = named(format!("{part}/capsule"), c::Element::Box(b));
                                match target.as_deref() {
                                    Some(target) => ui::modules::document_modal::controller::link(
                                        element, target, true,
                                    ),
                                    None => element,
                                }
                            },
                            extent: c::Extent::Content {
                                grow: 0.,
                                shrink: 1.,
                                min: 0.,
                                max: None,
                                max_fraction: None,
                            },
                        });
                    }
                }
                Piece::Break => {
                    lines.push(Self::flow(key, std::mem::take(&mut children)));
                }
                Piece::Image(asset) => {
                    if !children.is_empty() {
                        lines.push(Self::flow(key, std::mem::take(&mut children)));
                    }
                    let name = format!("{key}/image{i}");
                    let mut size = asset.size();
                    // A picture wider than its column is scaled to fit, never cut off.
                    if size[0] > self.width && self.width > 0. {
                        size = [self.width, size[1] * self.width / size[0]];
                    }
                    let image = c::Element::ImageRect {
                        asset: asset.source(),
                        size,
                        radius: ui::Length::Px(0.),
                    };
                    let width = self.width.min(size[0]);
                    let viewport = named(
                        &name,
                        c::Element::ScrollView(c::ScrollView {
                            viewport: [width, size[1]],
                            offset: [
                                self.scrolls
                                    .and_then(|s| s.get(&name))
                                    .copied()
                                    .unwrap_or(0.),
                                0.,
                            ],
                            content_width: Some(size[0]),
                            content: Box::new(image),
                        }),
                    );
                    // The containing column stretches a row, not its image.
                    lines.push(row(
                        format!("{name}/row"),
                        plain([0.; 4]),
                        0.,
                        vec![c::Item {
                            element: viewport,
                            extent: c::Extent::Content {
                                grow: 0.,
                                shrink: 1.,
                                min: 0.,
                                max: Some(width),
                                max_fraction: None,
                            },
                        }],
                    ));
                    if let Some(pin) = asset.revision {
                        lines.push(text(
                            format!("{name}/revision"),
                            pin,
                            font(ui::TypeStep::Caption, 400, true, ui::Color::Muted),
                        ));
                    }
                    i += 1;
                }
                Piece::Pill(pill) => {
                    children.push(natural(pill_chip(&format!("{key}/pill{i}"), &pill, f)));
                    i += 1;
                }
                Piece::Wiki {
                    target,
                    display,
                    relation,
                    weight,
                } => {
                    children.push(natural(self.wiki(
                        &format!("{key}/link{i}"),
                        &target,
                        &display,
                        relation.as_deref(),
                        weight,
                        f,
                    )));
                    i += 1;
                }
                Piece::Text {
                    value,
                    font,
                    strike,
                    underline,
                    target,
                } => {
                    for word in value
                        .split_inclusive(' ')
                        .filter(|s| !s.is_empty())
                        .flat_map(|word| self.fragments(word, font))
                    {
                        let part = format!("{key}/word{i}");
                        i += 1;
                        let mut t = c::Text::new(&word, font);
                        t.wrap = false;
                        let e = named(&part, c::Element::Text(t));
                        let mut overlays = vec![];
                        for bottom in [
                            strike
                                .then_some(font.size.unwrap_or_else(|| font.step.pixels()) * 0.55),
                            underline.then_some(1.),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            let mut s = style(font.paint.color, 1., 0., [0.; 4]);
                            s.overrides.width = Some(ui::Length::Px(
                                self.m.width(&word, &measure_style(font)).min(self.width),
                            ));
                            s.overrides.height =
                                Some(ui::Length::Px(STYLE.material.hairline_px as f32));
                            overlays.push(c::Placed {
                                content: row("decoration", s, 0., vec![]),
                                left: 0.,
                                bottom,
                            });
                        }
                        let element = if overlays.is_empty() {
                            e
                        } else {
                            c::Element::Layers {
                                base: Box::new(e),
                                overlays,
                            }
                        };
                        children.push(natural(match target.as_deref() {
                            Some(target) => {
                                ui::modules::document_modal::controller::link(element, target, true)
                            }
                            None => element,
                        }));
                    }
                }
            }
        }
        lines.push(Self::flow(key, children));
        if lines.len() == 1 {
            lines.pop().unwrap()
        } else {
            column(
                key,
                plain([0.; 4]),
                0.,
                lines.into_iter().map(Into::into).collect(),
            )
        }
    }
    fn flow(key: &str, children: Vec<c::Item>) -> c::Element {
        let mut f = c::Flow::new(children);
        f.row_gap = ui::Length::Px(0.);
        f.column_gap = ui::Length::Px(0.);
        f.align = c::Alignment::Baseline;
        named(key, c::Element::Flow(f))
    }
    /// Flow can wrap between retained children. Break only oversized tokens,
    /// at extended grapheme boundaries, using the very same font measurement.
    /// Source bytes and parser spans are never rewritten by presentation.
    fn fragments(&self, value: &str, font: ui::Text) -> Vec<String> {
        let measure = measure_style(font);
        if self.m.width(value, &measure) <= self.width {
            return vec![value.into()];
        }
        let limit = (self.width - self.m.width(" ", &measure)).max(1.);
        let mut out = vec![];
        let mut part = String::new();
        for cluster in value.graphemes(true) {
            let mut next = part.clone();
            next.push_str(cluster);
            if !part.is_empty() && self.m.width(&next, &measure) > limit {
                out.push(std::mem::take(&mut part));
            }
            part.push_str(cluster);
        }
        if !part.is_empty() {
            out.push(part);
        }
        out
    }
    fn wiki(
        &self,
        key: &str,
        target: &str,
        display: &str,
        relation: Option<&str>,
        weight: Option<f32>,
        parent: ui::Text,
    ) -> c::Element {
        let (display, enabled) = ui::modules::document_modal::controller::presentation(
            target,
            display,
            self.record_links,
        );
        let slug = nowrap(
            format!("{key}/slug"),
            display.clone(),
            ui::Text {
                line_height: 16. / 11.,
                ..font(
                    ui::TypeStep::Caption,
                    400,
                    false,
                    if enabled {
                        ui::Color::Rgba(
                            bbt_ui_model::draw::Color::hex(self.ctx.theme.palette().accent_soft).0,
                        )
                    } else {
                        ui::Color::Muted
                    },
                )
            },
        );
        let mut slug_style = style(
            if enabled {
                ui::Color::Accent
            } else {
                ui::Color::Transparent
            },
            if enabled { 0.1 } else { 0. },
            0.,
            [0., 6., 0., 6.],
        );
        if !enabled {
            slug_style.overrides.opacity = Some(0.7);
        }
        let mut cells =
            vec![row(format!("{key}/slug-box"), slug_style, 0., vec![slug.into()]).into()];
        let numbered = self
            .record_links
            .is_some_and(|links| links.contains_key(target))
            && (ui::modules::document_modal::controller::numbered(target).is_some()
                || display.starts_with('#'));
        if let Some(rel) = relation.filter(|_| !numbered) {
            let co = match rel {
                "violates" => {
                    ui::Color::Rgba(bbt_ui_model::draw::Color::hex(TOKENS.color.state.errored).0)
                }
                "constrains" => {
                    ui::Color::Rgba(bbt_ui_model::draw::Color::hex(TOKENS.color.state.waiting).0)
                }
                "derives" | "derived_from" => ui::Color::Rgba(
                    bbt_ui_model::draw::Color::hex(self.ctx.theme.palette().accent_soft).0,
                ),
                _ => ui::Color::Muted,
            };
            let label = format!(
                "{rel}{}",
                weight.map(|w| format!(" {w}")).unwrap_or_default()
            );
            cells.push(
                row(
                    format!("{key}/rel-box"),
                    style(
                        ui::Color::Muted,
                        STYLE.tint.badge_alpha as f32,
                        0.,
                        [0., 5., 0., 5.],
                    ),
                    0.,
                    vec![
                        nowrap(
                            format!("{key}/rel"),
                            label,
                            ui::Text {
                                line_height: 16. / 9.5,
                                ..font(ui::TypeStep::Tiny, 400, true, co)
                            },
                        )
                        .into(),
                    ],
                )
                .into(),
            );
        }
        let mut chip_style = border(plain([0.; 4]), self.ctx, [true; 4]);
        chip_style.overrides.radii = Some([ui::Length::Px(STYLE.radius.tag as f32); 4]);
        chip_style.overrides.border.as_mut().unwrap().outside = enabled;
        let mut b = c::Box::new(chip_style, cells);
        b.gap = ui::Length::Px(0.);
        b.clip = true;
        let chip = c::Element::InlineMiddle {
            content: Box::new(named(format!("{key}/chip"), c::Element::Box(b))),
            parent,
        };
        let mut wrap = c::Box::new(plain([0., 2., 0., 2.]), vec![chip.into()]);
        wrap.inline = true;
        wrap.align = c::Alignment::Baseline;
        wrap.gap = ui::Length::Px(0.);
        wrap.style.overrides.text = Some(parent);
        ui::modules::document_modal::controller::link(
            named(key, c::Element::Box(wrap)),
            target,
            enabled,
        )
    }
    fn code(&self, key: &str, value: &str, line_height: f32) -> c::Element {
        self.code_spans(key, value, line_height, None, None)
    }
    /// A fenced code block in an mdxcn frame, the language as its title.
    fn framed_code(
        &self,
        key: &str,
        value: &str,
        caption: Option<&str>,
        spans: Option<&[crate::highlight::Span]>,
    ) -> c::Element {
        let pad = STYLE.spacing.s5 as f32;
        let text = self.code_text(key, value, 1.6, spans);
        let inner = (self.width - self.corner_size()[0] - pad * 2. - 2.).max(0.);
        let content = self.scroll_wide(key, text, inner);
        self.frame(key, caption, ui::Color::Surface, content)
    }
    /// mdxcn's figure frame, natively: a dashed box, `+` corners and the
    /// title as `[ TITLE ]` on the top edge.
    /// Adapted from mdxcn (MIT), https://github.com/shadcn-labs/mdxcn,
    /// registry/default/graph-knap/frame.ts `frameAscii` and
    /// registry/default/graph-frame/graph-frame.tsx. The top edge is drawn in
    /// pieces (corner, dash, title, dash, corner) because the modal is
    /// translucent and nothing could mask a line under the title.
    /// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
    fn frame(
        &self,
        key: &str,
        caption: Option<&str>,
        fill: ui::Color,
        content: c::Element,
    ) -> c::Element {
        // mdxcn's --graph-frame: the muted ink, receded (oklch .74 light / .46 dark).
        let mut ink = bbt_ui_model::draw::Color::hex(self.ctx.theme.palette().fg_dim).0;
        ink[3] *= 0.5;
        let ink = ui::Color::Rgba(ink);
        let mono = |weight, paint| ui::Text {
            line_height: 1.,
            ..font(ui::TypeStep::Caption, weight, true, paint)
        };
        let corner = |name: &str| self.corner(format!("{key}/{name}"), ink);
        let [cw, ch] = self.corner_size();
        let half = (ch / 2.).round();
        let dashed = |mut s: ui::Style, sides: [bool; 4]| {
            s.overrides.border = Some(ui::Border {
                width: ui::Length::Px(1.),
                paint: ui::Paint::solid(ink),
                outside: false,
            });
            s.overrides.border_sides = Some(sides);
            s.overrides.dashed = Some(true);
            s
        };
        let pad = STYLE.spacing.s5 as f32;
        let fill_alpha = if fill == ui::Color::Transparent {
            0.
        } else {
            1.
        };
        let body = column(
            format!("{key}/frame"),
            dashed(
                style(fill, fill_alpha, 0., [pad, pad, pad, pad]),
                [false, true, true, true],
            ),
            0.,
            vec![content.into()],
        );
        // Inset by half a corner on every side the corners straddle, so the
        // whole figure stays inside its column.
        let base = column(
            format!("{key}/figure"),
            plain([half, cw / 2., half, cw / 2.]),
            0.,
            vec![body.into()],
        );
        // The frame spans the column, whatever its content's natural width.
        let w = self.width;
        let h = size(&base, w, self.ctx, self.m)[1];
        let dash = |name: &str, length: f32| {
            fixed(
                column(
                    format!("{key}/{name}"),
                    dashed(plain([half, 0., 0., 0.]), [false, false, true, false]),
                    0.,
                    vec![],
                ),
                length.max(0.),
            )
        };
        let mut edge = vec![fixed(corner("tl"), cw)];
        match caption.filter(|c| !c.is_empty()) {
            Some(caption) => {
                let gap = STYLE.spacing.s3 as f32;
                let title = nowrap(
                    format!("{key}/title"),
                    format!("[ {caption} ]"),
                    ui::Text {
                        tracking_em: 0.05,
                        ..mono(600, ui::Color::Accent)
                    },
                );
                let tw = size(&title, w, self.ctx, self.m)[0];
                let left = ((w - cw * 2. - tw) / 2. - gap).floor();
                let right = w - cw * 2. - tw - gap * 2. - left;
                edge.push(dash("dl", left));
                edge.push(fixed(c::Element::Spacer, gap));
                edge.push(fixed(title, tw));
                edge.push(fixed(c::Element::Spacer, gap));
                edge.push(dash("dr", right));
            }
            None => edge.push(dash("d", w - cw * 2.)),
        }
        edge.push(fixed(corner("tr"), cw));
        c::Element::Layers {
            base: Box::new(base),
            overlays: vec![
                c::Placed {
                    content: row(format!("{key}/edge"), plain([0.; 4]), 0., edge),
                    left: 0.,
                    bottom: h - ch,
                },
                c::Placed {
                    content: corner("bl"),
                    left: 0.,
                    bottom: half - ch / 2.,
                },
                c::Placed {
                    content: corner("br"),
                    left: w - cw,
                    bottom: half - ch / 2.,
                },
            ],
        }
    }
    fn corner(&self, key: String, ink: ui::Color) -> c::Element {
        nowrap(
            key,
            "+",
            ui::Text {
                line_height: 1.,
                ..font(ui::TypeStep::Body, 400, true, ink)
            },
        )
    }
    /// The `+` corner's box; a frame insets its content by its width.
    fn corner_size(&self) -> [f32; 2] {
        size(
            &self.corner(String::new(), ui::Color::Muted),
            self.width,
            self.ctx,
            self.m,
        )
    }
    fn scroll_wide(&self, key: &str, e: c::Element, inner: f32) -> c::Element {
        let [w, h] = size(&e, inner, self.ctx, self.m);
        if w > inner + 0.01 {
            // Named by the block key: the retained pan offset is stored under it.
            named(
                key,
                c::Element::ScrollView(c::ScrollView {
                    viewport: [inner, h],
                    offset: [
                        self.scrolls.and_then(|s| s.get(key)).copied().unwrap_or(0.),
                        0.,
                    ],
                    content_width: Some(w),
                    content: Box::new(e),
                }),
            )
        } else {
            e
        }
    }
    fn code_text(
        &self,
        key: &str,
        value: &str,
        line_height: f32,
        spans: Option<&[crate::highlight::Span]>,
    ) -> c::Element {
        let value = value.strip_suffix('\n').unwrap_or(value);
        let f = ui::Text {
            line_height,
            ..font(ui::TypeStep::Caption, 400, true, ui::Color::Foreground)
        };
        let mut literal = c::Text::new(value, f);
        if let Some(spans) = spans {
            let mut remaining = value.len();
            literal.runs = spans
                .iter()
                .filter_map(|span| {
                    let n = remaining.min(span.text.len());
                    remaining -= n;
                    (n > 0).then(|| c::TextRun {
                        value: span.text[..n].into(),
                        style: ui::Text {
                            weight: if span.bold { 700 } else { 400 },
                            italic: span.italic,
                            paint: ui::Paint::solid(ui::Color::Rgba(span.color)),
                            ..f
                        },
                    })
                })
                .collect();
        }
        literal.wrap = false;
        literal.preserve_whitespace = true;
        named(format!("{key}/text"), c::Element::Text(literal))
    }
    fn code_spans(
        &self,
        key: &str,
        value: &str,
        line_height: f32,
        spans: Option<&[crate::highlight::Span]>,
        caption: Option<&str>,
    ) -> c::Element {
        let e = self.code_text(key, value, line_height, spans);
        let pad = [
            STYLE.spacing.s4 as f32,
            STYLE.spacing.s5 as f32,
            STYLE.spacing.s4 as f32,
            STYLE.spacing.s5 as f32,
        ];
        let inner = (self.width - pad[1] - pad[3] - 2.).max(0.);
        let [w, h] = size(&e, inner, self.ctx, self.m);
        let child = if w > inner + 0.01 {
            c::Element::ScrollView(c::ScrollView {
                viewport: [inner, h],
                offset: [
                    self.scrolls.and_then(|s| s.get(key)).copied().unwrap_or(0.),
                    0.,
                ],
                content_width: Some(w),
                content: Box::new(e),
            })
        } else {
            e
        };
        let mut children = Vec::new();
        if let Some(caption) = caption {
            children.push(
                nowrap(
                    format!("{key}/title"),
                    caption,
                    ui::Text {
                        line_height: 1.,
                        tracking_em: 0.05,
                        ..font(ui::TypeStep::Caption, 600, true, ui::Color::Muted)
                    },
                )
                .into(),
            );
        }
        children.push(child.into());
        column(
            key,
            border(
                style(ui::Color::Surface, 1., STYLE.radius.row as f32, pad),
                self.ctx,
                [true; 4],
            ),
            STYLE.spacing.s2 as f32,
            children,
        )
    }
    fn table(
        &self,
        key: &str,
        align: &[TableAlign],
        header: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        fit_words: bool,
    ) -> c::Element {
        let n = header
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        if n == 0 {
            return column(key, plain([0.; 4]), 0., vec![]);
        }
        let pad = STYLE.spacing.s4 as f32;
        let available = (self.width - 2.).max(0.);
        let content_limit = (available - 2. * pad - 2.).max(1.);
        let mut minima = vec![2. * pad + 2.; n];
        let mut hard_minima = minima.clone();
        let mut preferred = minima.clone();
        let mut cell_words = vec![];
        for (ri, cells) in std::iter::once(header)
            .chain(rows.iter().map(Vec::as_slice))
            .enumerate()
        {
            let f = font(
                ui::TypeStep::Body,
                if ri == 0 { 600 } else { 400 },
                false,
                ui::Color::Foreground,
            );
            let mut words = vec![];
            for (i, cell) in cells.iter().enumerate() {
                let [min, max, hard] = self.cell_widths(cell, f);
                words.push(min);
                hard_minima[i] = hard_minima[i].max(hard + 2. * pad + 2.);
                minima[i] = minima[i].max(min.min(content_limit) + 2. * pad + 2.);
                if fit_words {
                    minima[i] = minima[i].max(hard_minima[i]);
                }
                preferred[i] = preferred[i].max(max + 2. * pad + 2.);
            }
            cell_words.push(words);
        }
        // Text tokens may use rich()'s existing grapheme wrapping. Only atomic
        // chips, individual glyph clusters and cell padding are hard minima.
        // Proportionally shrink soft minima before the ordinary preferred solve.
        // Origin: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
        let minimum: f32 = minima.iter().sum();
        let hard_minimum: f32 = hard_minima.iter().sum();
        if fit_words && minimum > available && minimum > hard_minimum {
            let fraction = ((available - hard_minimum).max(0.) / (minimum - hard_minimum)).min(1.);
            for (min, hard) in minima.iter_mut().zip(&hard_minima) {
                *min = hard + (*min - hard) * fraction;
            }
        }
        let minimum: f32 = minima.iter().sum();
        let canvas = available.max(minimum);
        let extra = solve_box(
            &Box_ {
                axis: Axis::Row,
                pad: Insets::default(),
                gap: 0.,
                children: preferred
                    .iter()
                    .zip(&minima)
                    .map(|(want, min)| (Size::Flex((want - min).max(0.001)), Child::default()))
                    .collect(),
                align: bbt_ui_model::layout::Align::Start,
            },
            Rect::new(0., 0., (canvas - minimum).max(0.), 0.),
            self.m,
        );
        let widths: Vec<_> = extra
            .iter()
            .zip(&minima)
            .map(|(r, min)| min + r.w)
            .collect();
        let mut lines = vec![];
        // An empty header draws no row; data rows keep their indices from 1.
        for (ri, cells) in std::iter::once(header)
            .chain(rows.iter().map(Vec::as_slice))
            .enumerate()
            .skip(usize::from(header.is_empty()))
        {
            let mut items = vec![];
            for (i, width) in widths.iter().copied().enumerate() {
                let inner = (width - 2. * pad - 2.).max(0.);
                let render = Render {
                    width: inner,
                    fragment_words: fit_words
                        && cell_words[ri].get(i).is_some_and(|word| *word > inner),
                    ..*self
                };
                let f = font(
                    ui::TypeStep::Body,
                    if ri == 0 { 600 } else { 400 },
                    false,
                    ui::Color::Foreground,
                );
                let mut cell = render.rich(
                    &format!("{key}/row{ri}/cell{i}/text"),
                    cells.get(i).map_or(&[], Vec::as_slice),
                    f,
                );
                Self::align_cell(
                    &mut cell,
                    align.get(i).copied().unwrap_or(TableAlign::Start),
                );
                let s = border(
                    style(
                        if ri == 0 {
                            ui::Color::Surface
                        } else {
                            ui::Color::Transparent
                        },
                        if ri == 0 { 0.65 } else { 0. },
                        0.,
                        [4., pad, 4., pad],
                    ),
                    self.ctx,
                    [false, i + 1 < n, true, false],
                );
                items.push(fixed(
                    column(format!("{key}/row{ri}/cell{i}"), s, 0., vec![cell.into()]),
                    width,
                ));
            }
            let mut r = c::Box::new(plain([0.; 4]), items);
            r.gap = ui::Length::Px(0.);
            r.align = c::Alignment::Stretch;
            lines.push(c::Element::Box(r).into());
        }
        let content = column(format!("{key}/rows"), plain([0.; 4]), 0., lines);
        let h = size(&content, canvas, self.ctx, self.m)[1];
        let mut b = c::Box::new(
            border(
                style(ui::Color::Transparent, 0., STYLE.radius.row as f32, [0.; 4]),
                self.ctx,
                [true; 4],
            ),
            vec![
                c::Element::ScrollView(c::ScrollView {
                    viewport: [(self.width - 2.).max(0.), h],
                    offset: [
                        self.scrolls.and_then(|s| s.get(key)).copied().unwrap_or(0.),
                        0.,
                    ],
                    content_width: Some(canvas),
                    content: Box::new(content),
                })
                .into(),
            ],
        );
        b.clip = true;
        b.gap = ui::Length::Px(0.);
        named(key, c::Element::Box(b))
    }
    // Align complete retained lines, including wrapped rich fragments, rather
    // than each word/chip separately. Short cells retain the ordinary Text path.
    // Origin: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
    fn align_cell(cell: &mut c::Element, align: TableAlign) {
        match cell {
            c::Element::Named { content, .. } => Self::align_cell(content, align),
            c::Element::Text(t) => {
                t.align = match align {
                    TableAlign::Start => c::Alignment::Start,
                    TableAlign::Center => c::Alignment::Center,
                    TableAlign::End => c::Alignment::End,
                };
            }
            c::Element::Flow(flow) => {
                flow.justify = match align {
                    TableAlign::Start => c::Justify::Start,
                    TableAlign::Center => c::Justify::Center,
                    TableAlign::End => c::Justify::End,
                };
            }
            c::Element::Box(b) => {
                for child in &mut b.children {
                    Self::align_cell(&mut child.element, align);
                }
            }
            _ => {}
        }
    }
    fn cell_widths(&self, values: &[Inline], f: ui::Text) -> [f32; 3] {
        let mut pieces = vec![];
        Self::pieces(values, f, false, false, None, &mut pieces);
        let (mut minimum, mut preferred, mut word, mut line) = (0_f32, 0_f32, 0_f32, 0_f32);
        let mut hard = 0_f32;
        for piece in pieces {
            match piece {
                Piece::Code { value, font, .. } => {
                    let font = measure_style(code_font(font));
                    let padding = 2. * (STYLE.spacing.s2 + STYLE.material.hairline_px) as f32;
                    minimum = minimum.max(word);
                    word = 0.;
                    minimum = minimum.max(
                        value
                            .split_whitespace()
                            .map(|s| self.m.width(s, &font))
                            .fold(0., f32::max)
                            + padding,
                    );
                    hard = hard.max(
                        value
                            .graphemes(true)
                            .map(|s| self.m.width(s, &font))
                            .fold(0., f32::max)
                            + padding,
                    );
                    line += self.m.width(&value, &font) + padding;
                }
                Piece::Text { value, font, .. } => {
                    for cluster in value.graphemes(true) {
                        hard = hard.max(self.m.width(cluster, &measure_style(font)));
                    }
                    for part in value.split_inclusive(char::is_whitespace) {
                        let content = part.trim_end_matches(char::is_whitespace);
                        word += self.m.width(content, &measure_style(font));
                        line += self.m.width(part, &measure_style(font));
                        if part.chars().last().is_some_and(char::is_whitespace) {
                            minimum = minimum.max(word);
                            word = 0.;
                        }
                    }
                }
                Piece::Wiki {
                    target,
                    display,
                    relation,
                    weight,
                } => {
                    minimum = minimum.max(word);
                    word = 0.;
                    let chip = self.wiki(
                        "table-measure",
                        &target,
                        &display,
                        relation.as_deref(),
                        weight,
                        f,
                    );
                    let width = size(&chip, f32::INFINITY, self.ctx, self.m)[0];
                    minimum = minimum.max(width);
                    hard = hard.max(width);
                    line += width;
                }
                Piece::Pill(pill) => {
                    minimum = minimum.max(word);
                    word = 0.;
                    let width = size(
                        &pill_chip("table-measure", &pill, f),
                        f32::INFINITY,
                        self.ctx,
                        self.m,
                    )[0];
                    minimum = minimum.max(width);
                    hard = hard.max(width);
                    line += width;
                }
                Piece::Image(asset) => {
                    minimum = minimum.max(asset.width as f32);
                    hard = hard.max(asset.width as f32);
                    line += asset.width as f32;
                }
                Piece::Break => {
                    minimum = minimum.max(word);
                    preferred = preferred.max(line);
                    word = 0.;
                    line = 0.;
                }
            }
        }
        [minimum.max(word), preferred.max(line), hard]
    }
    fn metadata(&self, front: &Frontmatter, keys: &[String]) -> c::Element {
        // Display only: full nested evidence stays in Frontmatter and source.
        // Origin/credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
        let evidence = |key: &str| matches!(key, "provenance" | "authorship");
        let has_evidence = front
            .fields
            .keys()
            .any(|key| evidence(key) && (keys.is_empty() || keys.contains(key)));
        let mut rows = vec![];
        for (key, value) in front
            .fields
            .iter()
            .filter(|(k, _)| keys.is_empty() || keys.contains(k))
        {
            if evidence(key) {
                continue;
            }
            rows.push(vec![
                vec![Inline::Code(key.clone())],
                vec![Inline::Text(plain_value(value, 0))],
            ]);
        }
        let mut children = vec![];
        if let Some(error) = &front.error {
            children.push(
                text(
                    "metadata/error",
                    format!("frontmatter does not parse · {error} · shown as source"),
                    font(ui::TypeStep::Caption, 400, false, ui::Color::Muted),
                )
                .into(),
            );
            children.push(self.code("metadata/source", &front.source, 1.6).into());
        }
        if has_evidence {
            children.push(
                named(
                    "metadata/provenance/toggle",
                    text(
                        "metadata/provenance/label",
                        if self.provenance_expanded {
                            "⌄ Hide provenance details"
                        } else {
                            "› Provenance details"
                        },
                        font(ui::TypeStep::Caption, 500, false, ui::Color::Accent),
                    ),
                )
                .into(),
            );
            if self.provenance_expanded {
                let fields: std::collections::BTreeMap<_, _> = front
                    .fields
                    .iter()
                    .filter(|(key, _)| evidence(key) && (keys.is_empty() || keys.contains(key)))
                    .collect();
                let original = serde_yaml::to_value(&fields).unwrap_or_default();
                let details = serde_json::to_value(&fields)
                    .ok()
                    .filter(|value| {
                        serde_yaml::to_value(value).is_ok_and(|restored| restored == original)
                    })
                    .and_then(|value| serde_json::to_string_pretty(&value).ok())
                    .unwrap_or_else(|| serde_yaml::to_string(&fields).unwrap_or_default());
                children.push(
                    row(
                        "metadata/provenance/details-slot",
                        plain([0.; 4]),
                        0.,
                        vec![fixed(
                            self.code("metadata/provenance/details", &details, 1.6),
                            self.width,
                        )],
                    )
                    .into(),
                );
            }
        }
        if !rows.is_empty() {
            let wide = Render {
                width: self.table_width,
                ..*self
            };
            children.push(
                wide.table(
                    "metadata/grid",
                    &[TableAlign::Start; 2],
                    // A key/value grid needs no "Field | Value" header row.
                    &[],
                    &rows,
                    // Generated YAML/cryptographic metadata keeps its existing
                    // min-word horizontal viewport; fitting is for GFM tables.
                    // Origin: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
                    false,
                )
                .into(),
            );
        }
        column(
            "metadata",
            plain([0.; 4]),
            STYLE.spacing.s2 as f32,
            children,
        )
    }
}

// ---------- emphasis: pills, label symbols and marks (bbt_ui_model::emphasis) ----------
fn tone_color(tone: bbt_ui_model::emphasis::Tone) -> ui::Color {
    ui::Color::Rgba(bbt_ui_model::draw::Color::hex(tone.hex()).0)
}
/// Splits text into runs, giving ✓ ✗ → their tone and tree lines (`├──`,
/// `└──`) the muted colour; `None` keeps the parent paint.
fn marks(s: &str) -> Vec<(String, Option<ui::Color>)> {
    let mut out: Vec<(String, Option<ui::Color>)> = vec![];
    let mut push = |run: &str, paint: Option<ui::Color>| match out.last_mut() {
        Some((last, p)) if *p == paint => last.push_str(run),
        _ => out.push((run.to_owned(), paint)),
    };
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some(tree) = ["├──", "└──"].into_iter().find(|t| rest.starts_with(t)) {
            push(tree, Some(ui::Color::Muted));
            rest = &rest[tree.len()..];
            continue;
        }
        let run = &rest[..c.len_utf8()];
        push(run, bbt_ui_model::emphasis::mark(c).map(tone_color));
        rest = &rest[c.len_utf8()..];
    }
    out
}
fn tone_font(f: ui::Text, paint: Option<ui::Color>) -> ui::Text {
    match paint {
        Some(color) => ui::Text {
            paint: ui::Paint::solid(color),
            ..f
        },
        None => f,
    }
}
/// A bold action lead-in (`**Check:**`) opens with its symbol.
fn with_action(s: &[Inline]) -> Vec<Inline> {
    match bbt_ui_model::emphasis::action(&Inline::plain_text(s)) {
        Some(symbol) => std::iter::once(Inline::Text(format!("{symbol} ")))
            .chain(s.iter().cloned())
            .collect(),
        None => s.to_vec(),
    }
}
/// A rounded pill: the symbol and word in the tone colour on a tint of it, or
/// on-accent text on the solid tone for consequences and ownership.
fn pill_chip(key: &str, pill: &bbt_ui_model::emphasis::Pill, parent: ui::Text) -> c::Element {
    let tone = tone_color(pill.tone);
    let solid = pill.tone.solid();
    let size = parent.size.unwrap_or_else(|| parent.step.pixels()) * 0.86;
    let text = ui::Text {
        size: Some(size),
        weight: 650,
        italic: false,
        line_height: 1.35,
        tracking_em: 0.01,
        paint: ui::Paint::solid(if solid {
            ui::Color::Rgba(bbt_ui_model::draw::Color::hex(TOKENS.color.ui.on_accent).0)
        } else {
            tone
        }),
        ..parent
    };
    let label = nowrap(
        format!("{key}/text"),
        format!("{}\u{a0}{}", pill.symbol, pill.text.replace(' ', "\u{a0}")),
        text,
    );
    let mut s = style(
        tone,
        if solid { 0.92 } else { 0.16 },
        size,
        [1., 7., 1., 7.],
    );
    if !solid {
        s.overrides.border = Some(ui::Border {
            width: ui::Length::Px(STYLE.material.hairline_px as f32),
            paint: ui::Paint {
                color: tone,
                alpha: ui::Alpha::Value(0.35),
            },
            outside: false,
        });
    }
    row(key, s, 0., vec![label.into()])
}
