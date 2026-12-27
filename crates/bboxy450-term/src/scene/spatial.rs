// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Mission Control for Singularity. Each window is a real split tree, projected
//! with the normal pane layout. This view owns no sessions or terminal sizes.
use super::{Scene, Slot, SplitNode, c, pane_body, stage_split};
use crate::{
    App, ElementState, Key, KeyCode, MouseButton, MouseScrollDelta, NamedKey, PhysicalKey, Rect,
    SeatId, WindowEvent,
};
use bbt_ui_model::{
    SwarmId,
    draw::{Color, DrawList, TextStyle, TypeScale},
};
use std::time::Instant;
type Point = [f32; 2];

#[derive(Clone, Copy)]
enum Pick {
    Go(SeatId),
    Filter(Option<SwarmId>),
    Home,
    Close,
}

#[derive(Clone, Copy)]
struct Camera {
    origin: Point,
    scale: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: [0.; 2],
            scale: 1.,
        }
    }
}
impl Camera {
    fn zoom(&mut self, p: Point, factor: f32) {
        let next = (self.scale * factor).clamp(0.4, 4.);
        for (o, v) in self.origin.iter_mut().zip(p) {
            *o = v + (*o - v) * next / self.scale
        }
        self.scale = next;
    }
}

#[derive(Default)]
pub(crate) struct Composer {
    camera: Camera,
    only: Option<SwarmId>,
    drag: Option<(Point, Point)>,
    hits: Vec<(Rect, Pick)>,
    canvas: Vec<c::Paint>,
    strip: DrawList,
}
struct Window<'a> {
    swarm: SwarmId,
    name: String,
    tree: &'a SplitNode,
}

fn windows(scene: &Scene) -> Vec<Window<'_>> {
    if !scene.live
        && let Some(SplitNode::Split { a, b, .. }) = &scene.tree
        && let SplitNode::Split {
            a: top, b: bottom, ..
        } = b.as_ref()
        && let SplitNode::Split {
            a: left, b: right, ..
        } = bottom.as_ref()
    {
        // Expose the four existing subtrees of the renderer's fifteen-seat fixture.
        return [
            (1, "Control", a.as_ref()),
            (2, "Render", top.as_ref()),
            (3, "Shell", left.as_ref()),
            (3, "Workers", right.as_ref()),
        ]
        .into_iter()
        .map(|(id, name, tree)| Window {
            swarm: SwarmId::from_u128(id),
            name: name.into(),
            tree,
        })
        .collect();
    }
    scene
        .swarms
        .iter()
        .flat_map(|s| {
            s.tabs.iter().map(move |tab| Window {
                swarm: s.id,
                name: format!("{}  /  {}", s.name, tab.name),
                tree: &tab.tree,
            })
        })
        .collect()
}

fn caption(draw: &mut DrawList, rect: Rect, name: &str, selected: bool) {
    let size = 13.;
    let count = ((rect.w - 8.).max(0.) / 7.8) as usize;
    if count == 0 {
        return;
    }
    let mut text: String = name.chars().take(count).collect();
    if name.chars().count() > count {
        text.pop();
        text.push('…')
    }
    let x = rect.x + ((rect.w - text.chars().count() as f32 * 7.2) * 0.5).max(0.);
    draw.clip(rect, [0.; 4]);
    draw.text(
        Rect::new(x, rect.y + (rect.h - 17.) / 2., rect.right() - x, 17.),
        text,
        TextStyle {
            scale: TypeScale::Custom(size),
            weight: if selected { 650 } else { 500 },
            ..Default::default()
        },
        Color::hex(if selected { "#FFFFFF" } else { "#C5CDE3" }),
    );
    draw.unclip();
}

impl Composer {
    fn key(&mut self, logical_key: &Key, state: ElementState, pointer: Point) -> Option<Pick> {
        if !state.is_pressed() {
            return None;
        }
        match logical_key.as_ref() {
            Key::Named(NamedKey::Escape) => return Some(Pick::Close),
            Key::Character("0") => return Some(Pick::Home),
            Key::Character("+" | "=") => self.camera.zoom(pointer, 1.25),
            Key::Character("-") => self.camera.zoom(pointer, 0.8),
            _ => {}
        }
        None
    }
    fn pick(&self, [x, y]: Point) -> Option<Pick> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
            .map(|(_, p)| *p)
    }
    pub(crate) fn bar(&self) -> [c::Paint; 1] {
        [c::Paint::Draw(self.strip.clone())]
    }
    pub(crate) fn layout(
        &mut self,
        scene: &Scene,
        [width, height]: Point,
        now: Instant,
    ) -> Result<Vec<(SeatId, Rect)>, String> {
        let mut tabs = windows(scene);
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
        tabs.retain(|w| self.only.is_none_or(|id| id == w.swarm));
        self.hits.clear();
        self.canvas.clear();
        self.strip = DrawList::default();
        let per_row = ((width - 32.) / 116.).max(1.) as usize;
        let bar = 18. + 34. * swarms.len().div_ceil(per_row) as f32;
        self.strip
            .rect(Rect::new(0., 0., width, bar), 0., Color::hex("#161E36"));
        self.strip
            .line([0., bar], [width, bar], 1., Color::hex("#354368"));
        let mut buttons = vec![];
        for (j, row) in swarms.chunks(per_row).enumerate() {
            let step = ((width - 32.) / row.len() as f32).min(152.);
            let start = (width - step * row.len() as f32) * 0.5;
            for (i, (id, name)) in row.iter().enumerate() {
                let r = Rect::new(
                    start + step * i as f32 + 3.,
                    10. + 34. * j as f32,
                    step - 6.,
                    30.,
                );
                if *id == self.only {
                    self.strip.rect(r, 8., Color::hex("#345BA7"))
                }
                caption(&mut self.strip, r, name, *id == self.only);
                buttons.push((r, Pick::Filter(*id)));
            }
        }
        let mut bg = DrawList::default();
        bg.rect(Rect::new(0., 0., width, height), 0., Color::hex("#0B1020"));
        let n = tabs.len().max(1);
        let area = (height - bar - 18.).max(1.);
        // Pick the largest common desktop scale that fits every tab.
        let (cols, cell_w, cell_h) = (1..=n)
            .map(|cols| {
                let w = width / cols as f32;
                let h = area / n.div_ceil(cols) as f32;
                (cols, w, h)
            })
            .max_by(|a, b| a.1.min(a.2 * 1.55).total_cmp(&b.1.min(b.2 * 1.55)))
            .unwrap();
        let camera = self.camera;
        let mut bounds = vec![];
        let ctx = scene.ui_context();
        if tabs.is_empty() {
            caption(
                &mut bg,
                Rect::new(0., height / 2., width, 32.),
                "No open windows",
                false,
            )
        }
        for (i, window) in tabs.iter().enumerate() {
            let row = i / cols;
            let count = cols.min(n - row * cols);
            let center = (width - count as f32 * cell_w) * 0.5 + cell_w * ((i % cols) as f32 + 0.5);
            let cx = camera.origin[0] + center * camera.scale;
            let cy = camera.origin[1] + (bar + 9. + (row as f32 + 0.5) * cell_h) * camera.scale;
            let margin = (cell_w.min(cell_h) * 0.08).min(24.);
            let title = (cell_h * 0.15).min(36.);
            let w = (cell_w - 2. * margin).min((cell_h - title - margin) * 1.65) * camera.scale;
            let h = (cell_h - title - margin).min(w / camera.scale * 0.83) * camera.scale;
            let r = Rect::new(cx - w / 2., cy - (h + title * camera.scale) / 2., w, h);
            let active = scene.focused().is_some_and(|id| window.tree.contains(id));
            let zoom = (r.w / 850.).clamp(0.01, 1.);
            let world = Rect::new(0., 0., r.w / zoom, r.h / zoom);
            let gap = scene.rim.max((5. / zoom).min(16.));
            for (id, rect) in stage_split(window.tree, world, gap).panes {
                if !scene.seat_index.contains_key(&id) {
                    continue;
                }
                let at = [r.x + rect.x * zoom, r.y + rect.y * zoom];
                let layout = scene
                    .pane_layout(Slot::Seat(id), rect, &scene.seats, now, false)?
                    .scaled_at(at, zoom)
                    .ok_or("invalid overview scale")?;
                let tile = layout.rect;
                self.hits.push((tile, Pick::Go(id)));
                if tile.right() < 0. || tile.bottom() < bar || tile.x > width || tile.y > height {
                    continue;
                }
                if let Some(b) = pane_body(&layout)
                    && b.w > 0.
                    && b.h > 0.
                {
                    bounds.push((id, b))
                }
                self.canvas.extend(c::paint(&layout, ctx));
            }
            caption(
                &mut bg,
                Rect::new(r.x, r.bottom() + 3., r.w, title),
                &window.name,
                active,
            );
        }
        self.hits
            .push((Rect::new(0., 0., width, bar), Pick::Filter(self.only)));
        self.hits.extend(buttons);
        self.canvas.insert(0, c::Paint::Draw(bg));
        Ok(bounds)
    }
}

impl App {
    pub(crate) fn paint_workspace(
        &mut self,
        layouts: &[c::Layout],
        size: Point,
    ) -> (Vec<c::Paint>, Vec<c::Paint>) {
        c::split_rims(match &mut self.spatial {
            Some(view) => std::mem::take(&mut view.canvas),
            None => self.scene.paint(layouts, size, None, None),
        })
    }
    pub(crate) fn spatial_event(&mut self, event: &WindowEvent) -> bool {
        let Some(view) = &mut self.spatial else {
            return false;
        };
        let mut action = None;
        match event {
            WindowEvent::KeyboardInput { event: key, .. } => {
                if self.modifiers.super_key()
                    && matches!(
                        key.physical_key,
                        PhysicalKey::Code(KeyCode::KeyQ | KeyCode::KeyW)
                    )
                {
                    return false;
                }
                action = view.key(&key.logical_key, key.state, self.pointer);
                self.keyboard.consumed(key.physical_key, key.state);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.as_ref().map_or(1., |w| w.scale_factor() as f32);
                self.pointer = [position.x as f32 / scale, position.y as f32 / scale];
                if let Some((start, origin)) = view.drag {
                    view.camera.origin =
                        std::array::from_fn(|i| origin[i] + self.pointer[i] - start[i]);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y * 0.14,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.003,
                };
                view.camera.zoom(self.pointer, dy.clamp(-1., 1.).exp());
            }
            WindowEvent::PinchGesture { delta, .. } => {
                view.camera.zoom(self.pointer, (*delta as f32).exp());
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() {
                    view.drag = Some((self.pointer, view.camera.origin))
                } else if let Some(([x, y], _)) = view.drag.take()
                    && (x - self.pointer[0]).hypot(y - self.pointer[1]) < 4.
                {
                    let [x, y] = self.pointer;
                    action = view.pick([x, y]);
                }
            }
            WindowEvent::Focused(false) => {
                view.drag = None;
                return false;
            }
            WindowEvent::MouseInput { .. } | WindowEvent::Ime(_) => return true,
            _ => return false,
        }
        self.spatial_action(action);
        true
    }

    fn spatial_action(&mut self, action: Option<Pick>) {
        let Some(view) = &mut self.spatial else {
            return;
        };
        match action {
            Some(Pick::Home) => {
                view.only = None;
                view.camera = Camera::default();
            }
            Some(Pick::Close) => self.spatial = None,
            Some(Pick::Filter(swarm)) => {
                view.only = swarm;
                view.camera = Camera::default();
            }
            Some(Pick::Go(id)) => {
                self.spatial = None;
                if !self.fake {
                    self.navigate_to(&format!("seat:{id}"))
                }
            }
            None => {}
        }
        self.request_redraw();
    }

    pub(crate) fn spatial_input(
        &mut self,
        input: &bbt_proto::gui::UiInput,
    ) -> Result<bool, String> {
        use bbt_proto::gui::UiInput;
        let Some(view) = &mut self.spatial else {
            return Ok(false);
        };
        let action = match input {
            UiInput::Key { .. } => {
                let key = self.keyboard.structured(input)?;
                let action = view.key(&key.logical_key, key.state, self.pointer);
                self.keyboard.consumed(key.physical_key, key.state);
                action
            }
            UiInput::Click { x, y, .. } => view.pick([*x as f32, *y as f32]),
            UiInput::Wheel { x, y, dy } => {
                view.camera.zoom(
                    [*x as f32, *y as f32],
                    (*dy as f32 * 0.003).clamp(-1., 1.).exp(),
                );
                None
            }
            _ => None,
        };
        self.spatial_action(action);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bbt_ui_model::{Swarm, Tab, TabId};
    #[test]
    fn swarm_strip_filters_and_escape_restores_the_original_view() {
        if crate::lazy_projection_tests::isolated_ui_case(
            "scene::spatial::tests::swarm_strip_filters_and_escape_restores_the_original_view",
        ) {
            return;
        }
        let (mut app, _) = crate::lazy_projection_tests::fixture();
        app.scene = Scene::new();
        let original = app.scene.focused();
        app.spatial = Some(Composer::default());
        let view = app.spatial.as_mut().unwrap();
        view.layout(&app.scene, [960., 720.], Instant::now())
            .unwrap();
        let pick = view.pick([710., 22.]);
        assert!(matches!(pick,Some(Pick::Filter(Some(id))) if id==SwarmId::from_u128(3)));
        app.spatial_action(pick);
        let view = app.spatial.as_mut().unwrap();
        assert_eq!(
            view.layout(&app.scene, [960., 720.], Instant::now())
                .unwrap()
                .len(),
            8
        );
        let close = view.key(
            &Key::Named(NamedKey::Escape),
            ElementState::Pressed,
            [0.; 2],
        );
        app.spatial_action(close);
        assert!(app.spatial.is_none());
        assert_eq!(original, app.scene.focused());
    }
    #[test]
    fn every_native_window_is_visible_and_selectable() {
        let mut scene = Scene::new();
        let mut view = Composer::default();
        for size in [[960., 720.], [1728., 1117.], [800., 600.]] {
            let bounds = view.layout(&scene, size, Instant::now()).unwrap();
            assert_eq!(bounds.len(), 15);
            for (id, r) in &bounds {
                assert!(r.x >= 0. && r.y >= 52. && r.right() <= size[0] && r.bottom() <= size[1]);
                assert!(
                    matches!(view.pick([r.x+r.w/2.,r.y+r.h/2.]),Some(Pick::Go(hit)) if hit==*id)
                );
            }
        }
        view.only = Some(SwarmId::from_u128(3));
        assert_eq!(
            view.layout(&scene, [960., 720.], Instant::now())
                .unwrap()
                .len(),
            8
        );
        scene.live = true;
        scene.swarms = vec![];
        assert!(
            view.layout(&scene, [960., 720.], Instant::now())
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn inactive_tabs_and_collapsed_swarms_are_included_without_changing_focus() {
        let mut scene = Scene::new();
        scene.live = true;
        let tab = |n| {
            Tab::new(
                TabId::from_u128(n),
                "window",
                SplitNode::Leaf(SeatId::from_u128(n)),
            )
        };
        scene.swarms = vec![
            Swarm::new(SwarmId::from_u128(1), "one", vec![tab(0), tab(1)]),
            Swarm::new(SwarmId::from_u128(2), "two", vec![tab(2)]),
        ];
        scene.tree = Some(scene.swarms[0].tabs[0].tree.clone());
        let mut view = Composer::default();
        let ids = |v: &mut Composer| {
            v.layout(&scene, [1300., 800.], Instant::now())
                .unwrap()
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&mut view),
            (0..3).map(SeatId::from_u128).collect::<Vec<_>>()
        );
        view.only = Some(SwarmId::from_u128(2));
        assert_eq!(ids(&mut view), vec![SeatId::from_u128(2)]);
        assert_eq!(scene.focused(), Some(SeatId::from_u128(0)));
        assert!(scene.open_swarms.is_empty());
    }
    #[test]
    fn zoom_and_reset_preserve_the_point_under_the_cursor() {
        let mut view = Composer::default();
        view.layout(&Scene::new(), [960., 720.], Instant::now())
            .unwrap();
        let point = [120., 300.];
        view.key(&Key::Character("-".into()), ElementState::Pressed, point);
        let cam = view.camera;
        for (i, v) in point.iter().enumerate() {
            assert!((cam.origin[i] + cam.scale * v - v).abs() < 0.01);
        }
        assert!(matches!(
            view.key(&Key::Character("0".into()), ElementState::Pressed, point),
            Some(Pick::Home)
        ));
    }
}
