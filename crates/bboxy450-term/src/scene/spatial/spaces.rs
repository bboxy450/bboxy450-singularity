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
            .rect(Rect::new(0., offset, width, bar), 0., Color::hex("#161E36"));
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
            let step = ((width - 32.) / row.len() as f32).min(152.);
            let start = (width - step * row.len() as f32) * 0.5;
            for (i, (id, name)) in row.iter().enumerate() {
                let r = Rect::new(
                    start + step * i as f32 + 3.,
                    offset + 6. + step_y * j as f32,
                    step - 6.,
                    step_y - 4.,
                );
                if *id == self.only {
                    self.strip.rect(r, 8., Color::hex("#345BA7"))
                }
                let label = Rect::new(r.x, r.bottom() - 24., r.w, 24.);
                caption(&mut self.strip, label, name, *id == self.only);
                let trees: Vec<_> = tabs
                    .iter()
                    .filter(|w| id.is_none_or(|s| s == w.swarm))
                    .map(|w| w.tree)
                    .collect();
                self.mosaic(scene, r, &trees)?;
                buttons.push((r, Pick::Filter(*id)));
            }
        }

        self.hits
            .push((Rect::new(0., 0., width, bar), Pick::Filter(self.only)));
        self.hits.extend(buttons);
        Ok(bar)
    }
    fn mosaic(&mut self, scene: &Scene, r: Rect, trees: &[&SplitNode]) -> Result<(), String> {
        let ctx = scene.ui_context();
        let cols = (trees.len() as f32).sqrt().ceil().max(1.) as usize;
        let w = (r.w - 16.) / cols as f32;
        let h = (r.h - 32.) / trees.len().div_ceil(cols).max(1) as f32;
        if w < 6. || h < 6. {
            return Ok(());
        }
        for (i, tree) in trees.iter().enumerate() {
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
                big: true,
            }
            .element(ctx)
            .layout(rect, ctx, &scene.metrics)
            .map_err(|e| e.to_string())?;
            self.miniatures.extend(c::paint(&layout, ctx));
        }
        Ok(())
    }
}
