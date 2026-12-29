// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

use bbt_proto::gui::Movement;
use bbt_ui_model::{
    TOKENS, Theme,
    draw::{Color, DrawList, TextStyle, TypeScale},
    layout::Rect,
};

#[derive(Default)]
pub struct Page {
    pub rows: Option<Rows>,
    scroll: f32,
}

fn clock(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 3_600_000 % 24, ms / 60_000 % 60)
}

impl Page {
    pub fn scroll_by(&mut self, delta: f32, max: f32) -> bool {
        let old = self.scroll;
        self.scroll = (old + delta).clamp(0., max);
        self.scroll != old
    }

    pub fn draw(&self, r: Rect, theme: Theme, pointer: [f32; 2]) -> (DrawList, f32) {
        let p = theme.palette();
        let fg = Color::hex(p.fg);
        let dim = Color::hex(p.fg_dim);
        let bg = Color::hex(p.bg);
        let accent = Color::hex(p.accent);
        let mut d = DrawList::default();
        d.clip(r, [0.; 4]);
        d.rect(r, 0., bg);
        let label = |d: &mut DrawList, x: f32, y: f32, w: f32, text: String, color: Color| {
            d.text(
                Rect::new(r.x + x, r.y + y, w.max(1.), 18.),
                text,
                TextStyle {
                    scale: TypeScale::Caption,
                    mono: true,
                    ..Default::default()
                },
                color,
            );
        };
        label(&mut d, 12., 7., 90., "Sessions".into(), fg);
        d.rect(Rect::new(r.x + 12., r.y + 26., 60., 2.), 1., accent);
        let Some(Ok(data)) = &self.rows else {
            label(
                &mut d,
                12.,
                40.,
                r.w - 24.,
                if self.rows.is_none() {
                    "Loading"
                } else {
                    "Unavailable"
                }
                .into(),
                dim,
            );
            d.unclip();
            return (d, 0.);
        };
        label(&mut d, r.w - 190., 7., 94., "Tokens —".into(), dim);
        let now = data.now_ms;
        let mut calls = 0;
        let mut failed = 0;
        let mut waiting = 0;
        for b in data.sessions.iter().flat_map(|s| &s.bins) {
            calls += b.calls;
            failed += b.failed;
            waiting += b.questions;
        }
        label(
            &mut d,
            r.w - 88.,
            7.,
            86.,
            format!("{} UTC", clock(now)),
            dim,
        );
        label(
            &mut d,
            12.,
            35.,
            r.w - 20.,
            format!(
                "{} sessions   {calls} calls   {failed} failed   {waiting} waiting",
                data.sessions.len()
            ),
            fg,
        );
        let left = if r.w >= 650. { 156. } else { 88. };
        let right = r.w - 105.;
        let step = (right - left).max(1.) / 144.;
        let start = now.saturating_sub(86_400_000);
        label(&mut d, 12., 59., left - 14., "Session".into(), dim);
        for i in (0..144).step_by(if step >= 3. { 24 } else { 48 }) {
            label(
                &mut d,
                left + i as f32 * step,
                59.,
                48.,
                clock(start + i * 600_000),
                dim,
            );
        }
        label(&mut d, right + 8., 59., 48., "Calls".into(), dim);
        label(&mut d, right + 60., 59., 45., "Last".into(), dim);
        const ROW: f32 = 23.;
        let height = (r.h - 108.).max(1.);
        let max = (ROW * data.sessions.len() as f32 - height).max(0.);
        let mut status = String::new();
        d.clip(Rect::new(r.x, r.y + 80., r.w, height), [0.; 4]);
        for (i, s) in data.sessions.iter().enumerate() {
            let y = 80. + i as f32 * ROW - self.scroll.min(max);
            if y + ROW <= 80. || y >= 80. + height {
                continue;
            }
            let age = now.saturating_sub(s.last_ms) / 1000;
            if age < 60 {
                d.rect(
                    Rect::new(r.x + 3., r.y + y + 4., 4., 15.),
                    2.,
                    Color::hex(TOKENS.color.ui.ok),
                );
            }
            let id: String = s
                .session
                .chars()
                .take(if left > 100. { 17 } else { 9 })
                .collect();
            label(&mut d, 12., y + 4., left - 15., id, fg);
            let n: u32 = s.bins.iter().map(|b| b.calls).sum();
            label(&mut d, right + 8., y + 4., 50., n.to_string(), fg);
            label(
                &mut d,
                right + 60.,
                y + 4.,
                44.,
                match age {
                    0..60 => format!("{age}s"),
                    60..3600 => format!("{}m", age / 60),
                    _ => format!("{}h", age / 3600),
                },
                dim,
            );
            d.rect(
                Rect::new(r.x + left, r.y + y + 4., step * 144., 15.),
                1.,
                Color::hex(p.surface_2),
            );
            for b in &s.bins {
                let x = r.x + left + step * f32::from(b.index);
                let cell = |dy, h| Rect::new(x, r.y + y + dy, (step - 0.5).max(1.), h);
                if b.calls > 0 {
                    d.rect(
                        cell(4., 15.),
                        0.,
                        bg.mix(accent, (0.45 + 0.12 * (b.calls as f32).log2()).min(1.)),
                    );
                }
                if b.messages > 0 {
                    d.rect(cell(15., 4.), 0., Color::hex(p.accent_soft));
                }
                if b.failed > 0 {
                    d.rect(cell(4., 5.), 0., Color::hex(TOKENS.color.state.errored));
                }
                if b.questions > 0 {
                    d.rect(cell(9., 6.), 0., Color::hex(TOKENS.color.state.waiting));
                }
                if (x..x + step).contains(&pointer[0])
                    && (r.y + y..r.y + y + ROW).contains(&pointer[1])
                {
                    status = format!(
                        "{}   {} calls   {} messages   {} failed   {} questions",
                        clock(start + u64::from(b.index) * 600_000),
                        b.calls,
                        b.messages,
                        b.failed,
                        b.questions
                    );
                }
            }
        }
        d.unclip();
        label(&mut d, 12., r.h - 22., r.w - 24., status, fg);
        d.unclip();
        (d, max)
    }
}

use crate::gpu::Gpu;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

type Rows = Result<Movement, String>;

// This entry runs before desktop bootstrap. No supervisor, socket, journal
// or account is opened. The mux reader runs in-process on an IO worker.
pub fn preview(check: bool) -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoop::<Rows>::with_user_event().build()?;
    let mut app = Preview {
        check,
        proxy: events.create_proxy(),
        view: None,
        page: Page::default(),
        pointer: [0.; 2],
        max: 0.,
        next: Some(Instant::now()),
        error: None,
    };
    events.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error.into());
    }
    Ok(())
}

struct Preview {
    check: bool,
    proxy: EventLoopProxy<Rows>,
    view: Option<(Arc<Window>, Gpu)>,
    page: Page,
    pointer: [f32; 2],
    max: f32,
    next: Option<Instant>,
    error: Option<String>,
}

fn create(
    events: &ActiveEventLoop,
    check: bool,
) -> Result<(Arc<Window>, Gpu), Box<dyn std::error::Error>> {
    let window = Arc::new(
        events.create_window(
            Window::default_attributes()
                .with_visible(!check)
                .with_title("Movement")
                .with_inner_size(winit::dpi::LogicalSize::new(1140., 820.)),
        )?,
    );
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = instance.create_surface(window.clone())?;
    let size = window.inner_size();
    let mut gpu =
        bbt_rt::handle().block_on(Gpu::new(instance, surface, [size.width, size.height]))?;
    // Gpu::new leaves the surface unconfigured; the first redraw can arrive before any Resized.
    gpu.configure();
    Ok((window, gpu))
}

impl ApplicationHandler<Rows> for Preview {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_none() {
            match create(events, self.check) {
                // Exercise the real surface before winit can deliver a resize.
                Ok((_window, mut gpu)) if self.check => {
                    self.error = gpu
                        .acquire(None)
                        .and_then(|frame| frame.ok_or_else(|| "No first Movement frame".to_owned()))
                        .err();
                    events.exit();
                }
                Ok(view) => self.view = Some(view),
                Err(error) => {
                    self.error = Some(error.to_string());
                    events.exit();
                }
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Some(next) = self.next {
            if next > Instant::now() {
                events.set_control_flow(ControlFlow::WaitUntil(next));
                return;
            }
            self.next = None;
            let proxy = self.proxy.clone();
            bbt_rt::handle().spawn_blocking(move || {
                let _ = proxy.send_event(bbt_mux::movement::snapshot());
            });
        }
        events.set_control_flow(ControlFlow::Wait);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, rows: Rows) {
        self.next = Some(Instant::now() + Duration::from_secs(1));
        self.page.rows = Some(rows);
        if let Some((window, _)) = &self.view {
            window.request_redraw();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, gpu)) = &mut self.view else {
            return;
        };
        let scale = window.scale_factor() as f32;
        match event {
            WindowEvent::CloseRequested => {
                events.exit();
                return;
            }
            WindowEvent::Resized(size) => gpu.resize(size.width, size.height),
            WindowEvent::ThemeChanged(_) => {}
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = [position.x as f32 / scale, position.y as f32 / scale]
            }
            WindowEvent::CursorLeft { .. } => self.pointer = [0.; 2],
            WindowEvent::MouseWheel { delta, .. } => {
                self.page.scroll_by(
                    match delta {
                        MouseScrollDelta::LineDelta(_, y) => -y * 23.,
                        MouseScrollDelta::PixelDelta(pos) => -pos.y as f32 / scale,
                    },
                    self.max,
                );
            }
            WindowEvent::RedrawRequested => {
                let size = window.inner_size().to_logical::<f32>(window.scale_factor());
                if size.width < 1. || size.height < 1. {
                    return;
                }
                let theme = if window.theme() == Some(winit::window::Theme::Light) {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                let (draw, max) = self.page.draw(
                    Rect::new(0., 0., size.width, size.height),
                    theme,
                    self.pointer,
                );
                self.max = max;
                let result = gpu.acquire(None).and_then(|frame| {
                    if let Some(frame) = frame {
                        gpu.draw(
                            vec![bbt_ui::components::Paint::Draw(draw)],
                            scale,
                            0.,
                            frame,
                            0,
                            None,
                        )?;
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    self.error = Some(error);
                    events.exit();
                }
                return;
            }
            _ => return,
        }
        window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bbt_proto::gui::{MovementBin, MovementSession};
    #[test]
    fn movement_native_capture() {
        let root = std::env::var_os("MOVEMENT_CAPTURE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/movement")
            });
        std::fs::create_dir_all(&root).unwrap();
        let mut renderer =
            bbt_render::chrome::ChromeRenderer::new(crate::assets::images().unwrap()).unwrap();
        let now_ms = 95_000_000;
        let sessions = (0..32u8)
            .map(|i| MovementSession {
                session: format!("01MAZH{i:03}"),
                last_ms: now_ms - u64::from(i) * 1_200_000,
                bins: (0..=143 - 2 * i)
                    .filter(|j| (*j / 8 + i) % 4 == 0)
                    .map(|index| MovementBin {
                        index,
                        calls: u32::from(index % 9),
                        failed: u32::from(index % 17 == 0),
                        messages: u32::from(index % 3 == 0),
                        questions: u32::from(index % 19 == 0),
                    })
                    .collect(),
            })
            .collect();
        let page = Page {
            rows: Some(Ok(Movement { now_ms, sessions })),
            scroll: 0.,
        };
        for (width, height) in [(1140, 820), (700, 820), (560, 400)] {
            for theme in [Theme::Light, Theme::Dark] {
                let (draw, _) = page.draw(
                    Rect::new(0., 0., width as f32, height as f32),
                    theme,
                    [if width == 560 { 89. } else { 157. }, 90.],
                );
                draw.validate().unwrap();
                let pixels = renderer.render_to_rgba(&draw, width, height, 1.).unwrap();
                assert!(
                    pixels
                        .chunks_exact(4)
                        .filter(|p| p[2].saturating_sub(p[0]) > 90)
                        .count()
                        > 500
                );
                let file =
                    std::fs::File::create(root.join(format!("sessions-{theme:?}-{width}.png")))
                        .unwrap();
                let mut png = png::Encoder::new(file, width, height);
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                png.write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
            }
        }
    }
}
