// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Keep history in the workspace. At overview scale reserve one caption per seat.
use super::*;
pub(super) fn paint_text(
    scene: &Scene,
    out: &mut Vec<c::Paint>,
    rect: Rect,
    element: c::Element,
) -> Result<(), String> {
    let ctx = scene.ui_context();
    let layout = element
        .layout(rect, ctx, &scene.metrics)
        .map_err(|e| e.to_string())?;
    out.extend(c::paint(&layout, ctx));
    Ok(())
}

impl Composer {
    pub(super) fn paint_assignments(
        &mut self,
        scene: &Scene,
        tile: Rect,
        id: SeatId,
        work: &[usize],
        height: f32,
    ) -> Result<(), String> {
        let name = &scene.seats[scene.seat_index[&id]].name;
        let title = self
            .locations
            .get(&id)
            .map_or_else(|| name.clone(), |host| format!("{name} · {host}"));
        let states = work
            .iter()
            .map(|&i| self.deck.clips[i].row.state.as_str())
            .collect::<Vec<_>>();
        let compact = tile.w < 400. || height < 72.;
        let label_h = if compact { 18. } else { 21. };
        let gap = if height < 48. { 1. } else { 6. };
        let label = Rect::new(tile.x, tile.bottom() + gap, tile.w, label_h);
        paint_text(
            scene,
            &mut self.canvas,
            label,
            mc::seat(&title, &states, compact),
        )?;
        if let Some(&index) = work
            .iter()
            .find(|&&i| Some(&self.deck.clips[i].id) == self.deck.selected.as_ref())
            .or(work.first())
        {
            let task = &self.deck.clips[index].row;
            let h = height - gap - label_h - 4.;
            let lines = (h / if compact { 16. } else { 19. }).floor().clamp(0., 2.) as usize;
            if lines > 0 {
                paint_text(
                    scene,
                    &mut self.canvas,
                    Rect::new(tile.x, label.bottom() + 1., tile.w, h),
                    mc::assignment(&task.title, compact, lines),
                )?;
            }
        }
        Ok(())
    }
}
