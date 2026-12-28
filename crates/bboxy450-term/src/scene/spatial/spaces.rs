// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The Spaces strip uses the same split miniatures as the sidebar.
use super::*;
impl Composer {
    pub(super) fn spaces(
        &mut self,
        scene: &Scene,
        tabs: &[Window<'_>],
        [width, height]: Point,
        progress: f32,
    ) -> Result<f32, String> {
        let mut swarms: Vec<_> = scene
            .swarms
            .iter()
            .map(|s| (Some(s.id), s.name.clone()))
            .collect();
        if !scene.live {
            swarms = (1..=3)
                .zip(["Singularity", "Graphics", "Runtime"])
                .map(|(id, s)| (Some(SwarmId::from_u128(id)), s.to_string()))
                .collect();
        }
        if !swarms.iter().any(|(id, _)| *id == self.only) {
            self.only = None;
        }
        swarms.insert(0, (None, "All swarms".into()));

        self.hits.clear();
        self.miniatures.clear();
        self.strip = DrawList::default();
        let per_row = ((width - 32.) / 116.).max(1.) as usize;
        let rows = swarms.len().div_ceil(per_row) as f32;
        let step_y = (height * 0.19 / rows).clamp(30., 108.);
        let strip_h = 12. + step_y * rows;
        let host_cols = (width / 215.).max(1.) as usize;
        let bar = strip_h + 24. * self.hosts.len().div_ceil(host_cols) as f32;

        let offset = bar * (progress - 1.);
        self.strip
            .rect(Rect::new(0., offset, width, bar), 0., Color::hex("#141C36"));
        self.strip.line(
            [0., bar + offset],
            [width, bar + offset],
            1.,
            Color::hex("#354368"),
        );
        for (i, host) in self.hosts.iter().enumerate() {
            let step = width / host_cols.min(self.hosts.len()) as f32;
            caption(
                &mut self.strip,
                Rect::new(
                    (i % host_cols) as f32 * step,
                    strip_h + offset + (i / host_cols) as f32 * 24.,
                    step,
                    24.,
                ),
                host,
                false,
            );
        }
        let mut buttons = vec![];
        for (j, row) in swarms.chunks(per_row).enumerate() {
            let step = ((width - 32.) / row.len() as f32).min((width * 0.16).clamp(152., 208.));
            let start = (width - step * row.len() as f32) * 0.5;
            for (i, (id, name)) in row.iter().enumerate() {
                let r = Rect::new(
                    start + step * i as f32 + 3.,
                    offset + 6. + step_y * j as f32,
                    step - 6.,
                    step_y - 4.,
                );
                let selected = *id == self.only;
                if r.h > 36. {
                    let frame = Rect::new(r.x + 4., r.y + 2., r.w - 8., r.h - 28.);
                    surface(
                        &mut self.strip,
                        frame,
                        Color::hex("#0C1224"),
                        if selected {
                            Color::hex("#69B2FF")
                        } else {
                            Color::hex("#42516D")
                        },
                        selected,
                    );
                }
                let label = Rect::new(r.x, r.bottom() - 21., r.w, 20.);
                paint_text(
                    scene,
                    &mut self.miniatures,
                    label,
                    mc::space(name, selected),
                )?;
                let windows: Vec<_> = tabs
                    .iter()
                    .filter(|w| id.is_none_or(|s| s == w.swarm))
                    .collect();
                self.mosaic(scene, r, &windows)?;
                buttons.push((r, Pick::Filter(*id)));
            }
        }

        self.hits
            .push((Rect::new(0., 0., width, bar), Pick::Filter(self.only)));
        self.hits.extend(buttons);
        Ok(bar)
    }
    fn mosaic(&mut self, scene: &Scene, r: Rect, windows: &[&Window<'_>]) -> Result<(), String> {
        let ctx = scene.ui_context();
        let cols = (windows.len() as f32).sqrt().ceil().max(1.) as usize;
        let w = (r.w - 16.) / cols as f32;
        let h = (r.h - 32.) / windows.len().div_ceil(cols).max(1) as f32;
        if w < 6. || h < 6. {
            return Ok(());
        }
        for (i, window) in windows.iter().enumerate() {
            let tree = window.tree;
            if !tree
                .leaves()
                .iter()
                .all(|id| scene.seat_index.contains_key(id))
            {
                continue;
            }
            let rect = Rect::new(
                r.x + 9. + (i % cols) as f32 * w,
                r.y + 7. + (i / cols) as f32 * h,
                w - 2.,
                h - 2.,
            );
            let layout = MiniGrid {
                tree: scene.mini(tree),
                focused_key: scene
                    .focused()
                    .and_then(|id| scene.seat_index.get(&id))
                    .map(|i| scene.seats[*i].key.clone()),
                size: [rect.w, rect.h],
                big: false,
            }
            .element(ctx)
            .layout(rect, ctx, &scene.metrics)
            .map_err(|e| e.to_string())?;
            self.miniatures.extend(c::paint(&layout, ctx));
            let mut cells = Vec::new();
            miniature_cells(&layout, &mut cells);
            let mut detail = DrawList::default();
            for (cell, id) in cells.into_iter().zip(tree.leaves()) {
                if cell.w < 8. || cell.h < 9. {
                    continue;
                }
                let seat = &scene.seats[scene.seat_index[&id]];
                let accent = Color::hex(swarm_accent(scene, window.swarm));
                detail.clip(cell, [3.; 4]);
                detail.rect(cell, 3., Color::hex("#0A1022"));
                let band = (cell.h * 0.22).clamp(3., 12.);
                detail.rect(Rect::new(cell.x, cell.y, cell.w, band), 0., accent);
                if cell.w > 32. && cell.h > 24. {
                    let name = seat.name.strip_prefix("Seat ").unwrap_or(&seat.name);
                    let name = name.split_whitespace().next().unwrap_or(name);
                    detail.text(
                        Rect::new(cell.x + 3., cell.y, cell.w - 5., band),
                        name,
                        TextStyle {
                            scale: TypeScale::Custom((band * 0.76).min(9.)),
                            weight: 700,
                            ..Default::default()
                        },
                        Color::hex("#09132A"),
                    );
                    if let Some((task, _)) = self.assignments(scene, window.swarm, id).first() {
                        let label = Rect::new(
                            cell.x + 3.,
                            cell.y + band + 3.,
                            cell.w - 6.,
                            cell.h - band - 4.,
                        );
                        let text =
                            mc::miniature(&task.title, (label.h / 8.).floor().max(1.) as usize);
                        let content = text
                            .layout(label, ctx, &scene.metrics)
                            .map_err(|e| e.to_string())?;
                        detail.unclip();
                        self.miniatures
                            .push(c::Paint::Draw(std::mem::take(&mut detail)));
                        self.miniatures.extend(c::paint(&content, ctx));
                        continue;
                    }
                }
                detail.unclip();
            }
            self.miniatures.push(c::Paint::Draw(detail));
        }
        Ok(())
    }
}

// MiniGrid already solved the split ratios and gutters. Visit its leaves in split order.
fn miniature_cells(layout: &c::Layout, out: &mut Vec<Rect>) {
    if let c::LayoutKind::Named(name) = &layout.kind
        && name
            .rsplit('/')
            .next()
            .is_some_and(|n| n == "cell" || n == "cell1")
    {
        out.push(layout.rect);
        return;
    }
    for child in &layout.children {
        miniature_cells(child, out)
    }
}
