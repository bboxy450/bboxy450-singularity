// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Work belongs below the window, with the same status and verification as the sidebar.
use super::*;
impl Composer {
    pub(super) fn paint_assignments(
        &mut self,
        scene: &Scene,
        labels: &mut DrawList,
        tile: Rect,
        id: SeatId,
        work: &[(TaskRow, Option<i32>)],
        layout: (usize, f32, bool),
    ) -> Result<(), String> {
        let (lines, line, wrap) = layout;
        let ctx = scene.ui_context();
        let seat_name = &scene.seats[scene.seat_index[&id]].name;
        let mut label = Rect::new(tile.x, tile.y + tile.h + line * 0.12, tile.w, line);

        let mut title = seat_name.to_owned();
        if let Some(machine) = self.locations.get(&id) {
            title.push_str(&format!(" · {machine}"))
        }
        if work.len() > lines {
            let rejected = work.iter().filter(|(t, _)| t.state == "rejected").count();
            title.push_str(&format!("  ·  {} tasks", work.len()));
            if rejected > 0 {
                title.push_str(&format!("  ·  {rejected} rejected"))
            }
        }
        caption(labels, label, &title, true);
        for (i, (task, exit)) in work.iter().take(lines).enumerate() {
            label.y += line;
            let row_h = ctx.density.tokens().row_h as f32 - 4.;
            let scale = (line / row_h).min(1.);
            if label.w < 215. {
                caption(labels, label, &task.title, false);
                continue;
            }
            if i == 0 && wrap {
                let text = format!("{} · {}", task.state, task.title);
                let limit = ((label.w - 8.) / 7.8) as usize;
                let split = text
                    .char_indices()
                    .take(limit)
                    .filter(|(_, c)| c.is_whitespace())
                    .last()
                    .map_or(text.len(), |(i, _)| i);
                caption(labels, label, &text[..split], true);
                label.y += line;
                caption(labels, label, text[split..].trim_start(), true);
                continue;
            }
            let row = task
                .element_with_verify(ctx, *exit)
                .layout(
                    Rect::new(0., 0., label.w / scale, row_h),
                    ctx,
                    &scene.metrics,
                )
                .map_err(|e| e.to_string())?
                .scaled_at([label.x, label.y], scale)
                .ok_or("invalid task scale")?;
            self.canvas.extend(c::paint(&row, ctx));
        }

        Ok(())
    }
}
