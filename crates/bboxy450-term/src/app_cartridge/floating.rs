// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A secondary native window borrows its embed's player and the main GPU device.
use super::*;
use bbt_render::device::DeviceContext;
use winit::keyboard::ModifiersState;

pub(super) struct Floating {
    pub(super) window: Arc<Window>,
    pub(super) picture: Arc<Picture>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    context: Arc<DeviceContext>,
    renderer: bbt_mux::cartridge::render::Renderer,
    keyboard: keyboard::State,
    modifiers: ModifiersState,
    occluded: bool,
}

impl Floating {
    fn new(
        events: &ActiveEventLoop,
        gpu: &gpu::Gpu,
        title: &str,
        picture: Arc<Picture>,
    ) -> Result<Self, String> {
        let [width, height] = picture.asset.size();
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_title(title)
                        .with_inner_size(LogicalSize::new(width, height))
                        .with_window_level(winit::window::WindowLevel::AlwaysOnTop),
                )
                .map_err(|err| err.to_string())?,
        );
        let surface = gpu
            .instance
            .create_surface(window.clone())
            .map_err(|err| err.to_string())?;
        let context = gpu.shared_context();
        let mut config = gpu.config.clone();
        let size = window.inner_size();
        config.width = size.width.max(1);
        config.height = size.height.max(1);
        config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface.configure(&context.device, &config);
        let renderer = bbt_mux::cartridge::render::Renderer::new(
            context.device.clone(),
            context.queue.clone(),
            config.format,
        );
        Ok(Self {
            window,
            picture,
            surface,
            config,
            context,
            renderer,
            keyboard: Default::default(),
            modifiers: Default::default(),
            occluded: false,
        })
    }

    fn scale(&self) -> f32 {
        let size = self.picture.asset.size();
        (self.config.width as f32 / size[0]).min(self.config.height as f32 / size[1])
    }

    fn paint(&mut self, player: &mut Player) {
        if self.occluded {
            return;
        }
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if size.width != self.config.width || size.height != self.config.height {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.context.device, &self.config);
        }
        player.advance(self.picture.clone());
        let Some(frame) = &player.frame else { return };
        use wgpu::CurrentSurfaceTexture as T;
        let surface = match self.surface.get_current_texture() {
            T::Success(surface) | T::Suboptimal(surface) => surface,
            T::Lost | T::Outdated => {
                self.surface.configure(&self.context.device, &self.config);
                self.window.request_redraw();
                return;
            }
            _ => return,
        };
        let view = surface.texture.create_view(&Default::default());
        let mut encoder = self
            .context
            .device
            .create_command_encoder(&Default::default());
        let scale = self.scale();
        self.renderer.encode(
            &mut encoder,
            &view,
            [size.width, size.height],
            &frame.draws,
            scale,
        );
        self.context.queue.submit([encoder.finish()]);
        self.context.queue.present(surface);
    }
}

impl App {
    pub(crate) fn open_artifact_window(&mut self, events: &ActiveEventLoop) {
        let Some(site) = self.embeds.detach.take() else {
            return;
        };
        if !self.active_embed_host(&site.0) {
            return;
        }
        let title = match &site.0 {
            Host::Transcript(id) => self
                .live_state
                .as_ref()
                .and_then(|m| m.ui.seats.get(id))
                .map(|seat| {
                    bbt_ui::modules::seat_row::chrome_title(
                        &seat.harness.0,
                        if seat.title.is_empty() {
                            &seat.name
                        } else {
                            &seat.title
                        },
                    )
                }),
            Host::Document(_) => self
                .document
                .prepared
                .as_ref()
                .map(|doc| doc.reference.path.clone()),
        }
        .unwrap_or_else(|| "WASM artifact".to_string());
        let Some(embed) = self.embeds.sites.get_mut(&site) else {
            return;
        };
        let (Some(gpu), Some(picture)) = (&self.gpu, embed.owner.upgrade()) else {
            return;
        };
        match Floating::new(events, gpu, &title, picture) {
            Ok(window) => {
                embed.player.clear_input();
                window.window.request_redraw();
                embed.window = Some(window);
                self.embeds.zoom = None;
                self.embeds.blur();
                self.request_redraw();
            }
            Err(err) => self.logger.write(format!("open artifact window: {err}")),
        }
    }
}

impl Embeds {
    pub(crate) fn redraw_windows(&self) {
        for window in self.sites.values().filter_map(|e| e.window.as_ref()) {
            if !window.occluded {
                window.window.request_redraw();
            }
        }
    }
    fn window_embed(&mut self, id: WindowId) -> Option<&mut Embed> {
        self.sites.values_mut().find(|embed| {
            embed
                .window
                .as_ref()
                .is_some_and(|window| window.window.id() == id)
        })
    }

    pub(crate) fn window_key<'a>(
        &mut self,
        id: WindowId,
        adapt: impl FnOnce(&mut keyboard::State, ModifiersState) -> keyboard::Input<'a>,
    ) {
        let Some(embed) = self.window_embed(id) else {
            return;
        };
        let window = embed.window.as_mut().unwrap();
        if !window.modifiers.super_key() {
            embed
                .player
                .key(&adapt(&mut window.keyboard, window.modifiers));
        }
    }

    pub(crate) fn window_event(&mut self, id: WindowId, event: WindowEvent) {
        let Some(embed) = self.window_embed(id) else {
            return;
        };
        let window = embed.window.as_mut().unwrap();
        let player = &mut embed.player;
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                player.clear_input();
                embed.window = None;
            }
            WindowEvent::Focused(false) => {
                player.clear_input();
                window.modifiers = Default::default();
            }
            WindowEvent::Occluded(hidden) => {
                window.occluded = hidden;
                player.clear_input();
                if !hidden {
                    window.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => window.paint(player),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                window.window.request_redraw()
            }
            WindowEvent::CursorMoved { position, .. } => {
                player.input.x = position.x as f32 / window.scale();
                player.input.y = position.y as f32 / window.scale();
            }
            WindowEvent::CursorLeft { .. } => {
                player.input.x = -1.;
                player.input.y = -1.;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                player.input.down = state.is_pressed();
                player.input.tap |= state.is_pressed();
            }
            WindowEvent::ModifiersChanged(mods) => {
                window.keyboard.modifiers_changed(mods);
                window.modifiers = mods.state();
            }
            _ => {}
        }
    }
}
