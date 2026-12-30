// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use std::cell::Cell;
pub type Drawable = std::convert::Infallible;
include!("display_link_shared.rs");

// Wayland's compositor schedules presentation through wgpu's FIFO surface.
pub struct DisplayLink(Cell<bool>);
pub fn maximum_hz(monitor: &winit::monitor::MonitorHandle) -> f64 {
    monitor
        .refresh_rate_millihertz()
        .filter(|v| *v > 0)
        .map_or(60., |v| v as f64 / 1000.)
}
impl DisplayLink {
    pub fn new(
        _: &wgpu::Surface<'static>,
        _: u32,
        _: f64,
        _: bbt_rt::DirtySource,
        mode: Mode,
    ) -> Result<Self, String> {
        if mode != Mode::Fifo {
            return Err("Linux requires FIFO pacing".into());
        }
        Ok(Self(Cell::new(false)))
    }
    pub fn name(&self) -> &'static str {
        "fifo"
    }
    pub fn is_fifo(&self) -> bool {
        true
    }
    pub fn is_metal(&self) -> bool {
        false
    }
    pub fn is_active(&self) -> bool {
        self.0.get()
    }
    pub fn request_frame(&self) {}
    pub fn callbacks(&self) -> u64 {
        0
    }
    pub fn clear(&self) {}
    pub fn take_tick(&self) -> Option<Tick> {
        None
    }
    pub fn set_active(&self, active: bool) -> Result<(), String> {
        self.0.set(active);
        Ok(())
    }
}
