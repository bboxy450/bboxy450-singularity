// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A detached artifact keeps its embed and shares the main renderer.
use super::*;
use bbt_ui::floating_window::{Action, Frame as WindowFrame};
use bbt_ui_model::draw::{DrawList, Prim};
use winit::keyboard::ModifiersState;
use winit::window::{Fullscreen, ResizeDirection};

pub(super) struct Floating {
    pub(super) window: Arc<Window>,
    pub(super) picture: Arc<Picture>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    title: String,
    pointer: [f32; 2],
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
                        .with_inner_size(LogicalSize::new(
                            width + 2.,
                            height + WindowFrame::TITLE_HEIGHT + 2.,
                        ))
                        .with_min_inner_size(LogicalSize::new(150., 110.))
                        .with_decorations(false)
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
        Ok(Self {
            window,
            picture,
            surface,
            config,
            title: title.into(),
            pointer: [-1.; 2],
            keyboard: Default::default(),
            modifiers: Default::default(),
            occluded: false,
        })
    }

    fn chrome(&self) -> WindowFrame {
        let size = self
            .window
            .inner_size()
            .to_logical::<f32>(self.window.scale_factor());
        WindowFrame::new(size.width, size.height)
    }

    fn image_bounds(&self, chrome: &WindowFrame, size: [f32; 2]) -> Rect {
        fit_image(
            chrome.content,
            size,
            self.window.scale_factor() as f32,
        )
    }

    fn paint(
        &mut self,
        player: Option<&mut Player>,
        texture: &gpu::InlineTexture,
        gpu: &mut gpu::Gpu,
        theme: Theme,
    ) -> Result<(), String> {
        if self.occluded {
            return Ok(());
        }
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        if size.width != self.config.width || size.height != self.config.height {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface
                .configure(&gpu.shared_context().device, &self.config);
        }
        let mut asset = self.picture.asset.clone();
        let mut logical = asset.size();
        if let Some(player) = player {
            player.advance(self.picture.clone());
            if let Some(frame) = &player.frame {
                logical = frame.size;
                asset.retained = Some(texture.picture(frame.clone()));
            }
        }
        use wgpu::CurrentSurfaceTexture as T;
        let surface = match self.surface.get_current_texture() {
            T::Success(surface) | T::Suboptimal(surface) => surface,
            T::Lost | T::Outdated => {
                self.surface
                    .configure(&gpu.shared_context().device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let chrome = self.chrome();
        let mut draw = DrawList::default();
        chrome.paint(&mut draw, theme, &self.title, self.pointer);
        draw.push(Prim::Image {
            rect: self.image_bounds(&chrome, logical),
            image: asset.source(),
            radius: 0.,
        });
        let view = surface.texture.create_view(&Default::default());
        gpu.draw_floating(
            &draw,
            bbt_render::chrome::ChromeTarget {
                width: size.width,
                height: size.height,
                scale: self.window.scale_factor() as f32,
                view: &view,
                format: self.config.format,
            },
            surface,
        )
    }

    fn press(&self, action: Action) {
        match action {
            Action::Close => {}
            Action::Minimize => self.window.set_minimized(true),
            Action::Fullscreen => self.window.set_fullscreen(
                self.window
                    .fullscreen()
                    .is_none()
                    .then_some(Fullscreen::Borderless(None)),
            ),
            Action::Move => {
                let _ = self.window.drag_window();
            }
            Action::Resize { x, y } => {
                let direction = match (x, y) {
                    (-1, -1) => ResizeDirection::NorthWest,
                    (0, -1) => ResizeDirection::North,
                    (1, -1) => ResizeDirection::NorthEast,
                    (-1, 0) => ResizeDirection::West,
                    (1, 0) => ResizeDirection::East,
                    (-1, 1) => ResizeDirection::SouthWest,
                    (0, 1) => ResizeDirection::South,
                    (1, 1) => ResizeDirection::SouthEast,
                    _ => return,
                };
                let _ = self.window.drag_resize_window(direction);
            }
        }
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
                if let Some(player) = &mut embed.player {
                    player.clear_input();
                }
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
        if !window.modifiers.super_key()
            && let Some(player) = &mut embed.player
        {
            let input = adapt(&mut window.keyboard, window.modifiers);
            if player.key(&input) {
                window.window.request_redraw();
            }
        }
    }

    pub(crate) fn window_event(
        &mut self,
        id: WindowId,
        event: WindowEvent,
        gpu: Option<&mut gpu::Gpu>,
        theme: Theme,
        logger: &crate::log::Logger,
    ) -> bool {
        let Some(embed) = self.window_embed(id) else {
            return false;
        };
        let window = embed.window.as_mut().unwrap();
        let fullscreen = window.window.fullscreen().is_some();
        let action = window.chrome().hit(window.pointer, fullscreen);
        let close = matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed)
            || matches!(
                event,
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    state: ElementState::Pressed,
                    ..
                }
            ) && action == Some(Action::Close);
        if close {
            if let Some(player) = &mut embed.player {
                player.clear_input();
            }
            embed.window = None;
            return true;
        }
        let player = &mut embed.player;
        match event {
            WindowEvent::Focused(false) => {
                if let Some(player) = player {
                    player.clear_input();
                }
                window.modifiers = Default::default();
            }
            WindowEvent::Occluded(hidden) => {
                window.occluded = hidden;
                if let Some(player) = player {
                    player.clear_input();
                }
                if !hidden {
                    window.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(gpu) = gpu
                    && let Err(err) = window.paint(player.as_mut(), &embed.texture, gpu, theme)
                {
                    logger.write(format!("floating artifact frame: {err}"));
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                window.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let previous_action = action;
                let point = position.to_logical::<f32>(window.window.scale_factor());
                window.pointer = [point.x, point.y];
                let chrome = window.chrome();
                let action = chrome.hit(window.pointer, fullscreen);
                let cursor = match action {
                    Some(Action::Close | Action::Minimize | Action::Fullscreen) => {
                        winit::window::CursorIcon::Pointer
                    }
                    Some(Action::Resize { x: 0, .. }) => winit::window::CursorIcon::NsResize,
                    Some(Action::Resize { y: 0, .. }) => winit::window::CursorIcon::EwResize,
                    Some(Action::Resize { x, y }) if x == y => {
                        winit::window::CursorIcon::NwseResize
                    }
                    Some(Action::Resize { .. }) => winit::window::CursorIcon::NeswResize,
                    _ => winit::window::CursorIcon::Default,
                };
                window.window.set_cursor(cursor);
                if let Some(player) = player {
                    let size = player.size(&window.picture);
                    let bounds = window.image_bounds(&chrome, size);
                    [player.input.x, player.input.y] = if action.is_none() {
                        local_point(bounds, size, window.pointer)
                    } else {
                        [-1.; 2]
                    };
                }
                if action != previous_action {
                    window.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                window.pointer = [-1.; 2];
                if let Some(player) = player {
                    player.input.x = -1.;
                    player.input.y = -1.;
                }
                window.window.request_redraw();
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed()
                    && let Some(action) = action
                {
                    window.press(action);
                } else if let Some(player) = player {
                    if state.is_pressed() {
                        let size = player.size(&window.picture);
                        let bounds = window.image_bounds(&window.chrome(), size);
                        [player.input.x, player.input.y] = local_point(bounds, size, window.pointer);
                    }
                    player.input.down = state.is_pressed() && player.input.x >= 0.;
                    player.input.tap |= player.input.down;
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                window.keyboard.modifiers_changed(mods);
                window.modifiers = mods.state();
            }
            _ => {}
        }
        false
    }
}
