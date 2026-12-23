// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Native artifact pane controls and drawing. The live owner prepares images.
use super::*;
use bbt_proto::gui::SpawnPlace;
use bbt_ui::components::Paint;
use bbt_ui_model::{
    draw::{Color, DrawList, Prim, TextStyle},
    layout::Rect,
};

impl App {
    pub(super) fn open_artifact_pane(
        &mut self,
        artifact: bbt_mux::Ulid,
        revision: Option<u64>,
        place: SpawnPlace,
    ) -> Result<(), String> {
        let scope = self.workspace_scope().map_err(str::to_owned)?;
        let model = self
            .live_state
            .as_ref()
            .ok_or("artifact control is unavailable")?;
        let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
        let placement = match place {
            SpawnPlace::Tab => bbt_ui_model::Placement::Tab {
                swarm: bbt_ui_model::SwarmId::from_u128(scope.swarm.0),
                tab: bbt_ui_model::TabId::from_u128(bbt_mux::Ulid::new().0),
            },
            SpawnPlace::Right | SpawnPlace::Down => bbt_ui_model::Placement::Split {
                target: stage
                    .focused
                    .ok_or("select a pane before opening a split")?,
                side: if place == SpawnPlace::Right {
                    bbt_ui_model::Side::Right
                } else {
                    bbt_ui_model::Side::Bottom
                },
            },
            SpawnPlace::Space => return Err("artifact panes support tab, right, and down".into()),
        };
        let pane = SeatId::from_u128(bbt_mux::Ulid::new().0);
        if !self.try_queue(live::UiMsg::OpenArtifact {
            pane,
            source: bboxy450_term::artifact_pane::Source {
                artifact,
                revision,
                scope,
            },
            placement,
        }) {
            return Err("artifact pane control is busy".into());
        }
        if self.document.open {
            self.close_document();
        }
        self.local_tab = None;
        self.artifact_pending = Some(pane);
        if let Some(effects) = &mut self.ui_collect {
            effects.push(UiEffect::Artifact(pane));
        }
        Ok(())
    }

    pub(super) fn pane_rasters(&self) -> Vec<std::sync::Arc<bbt_render::chrome::icons::Image>> {
        let Some(model) = &self.live_state else {
            return Vec::new();
        };
        let mut images = std::collections::BTreeMap::new();
        for (pane, _) in &self.pane_bounds {
            if let Some(artifact) = model.artifact_panes.get(pane)
                && model.swarm_scope(bbt_ui_model::SwarmId::from_u128(artifact.source.scope.swarm.0)) == Ok(artifact.source.scope)
                && let Some(picture) = &artifact.view.picture
            {
                images.extend(picture.rasters.iter().map(|image| (image.name.clone(), image.clone())));
            }
        }
        images.into_values().collect()
    }

    pub(super) fn artifact_paints(&self) -> Vec<Paint> {
        let Some(model) = self.live_state.as_ref() else {
            return Vec::new();
        };
        let mut draw = DrawList::default();
        let palette = self.scene.ui_context().theme.palette();
        for (id, rect) in &self.pane_bounds {
            let Some(pane) = model.artifact_panes.get(id) else {
                continue;
            };
            let swarm = bbt_ui_model::SwarmId::from_u128(pane.source.scope.swarm.0);
            let current = model.swarm_scope(swarm) == Ok(pane.source.scope);
            let player = current.then(|| self.cartridges.get(id)).flatten();
            let running = player.and_then(|player| player.frame.as_ref()).is_some();
            if current && !running && let Some(picture) = &pane.view.picture {
                let [w, h] = picture.asset.size();
                let scale = (rect.w / w).min(rect.h / h);
                let (w, h) = (w * scale, h * scale);
                draw.push(Prim::Image {
                    rect: Rect::new(rect.x + (rect.w - w) / 2., rect.y + (rect.h - h) / 2., w, h),
                    image: picture.asset.source(),
                    radius: 0.,
                });
            }
            let notice = if !current {
                Some("Artifact workspace changed")
            } else if let Some(reason) = pane.view.error.as_deref().or_else(|| player.and_then(|player| player.error.as_deref())) {
                Some(reason)
            } else if pane.view.picture.is_none() {
                Some("Loading artifact…")
            } else {
                None
            };
            if let Some(notice) = notice {
                let label = Rect::new(rect.x + 8., rect.y + 8., (rect.w - 16.).max(0.), 22.);
                draw.rect(label, 4., Color::hex(palette.bg));
                draw.text(label, notice, TextStyle::default(), Color::hex(palette.fg));
            }
        }
        (!draw.primitives.is_empty())
            .then_some(Paint::Draw(draw))
            .into_iter()
            .collect()
    }

    pub(super) fn artifact_observation(
        &self,
    ) -> BTreeMap<bbt_mux::Ulid, bbt_proto::gui::UiArtifactView> {
        let Some(model) = self.live_state.as_ref() else {
            return BTreeMap::new();
        };
        self.pane_bounds
            .iter()
            .filter_map(|(id, rect)| {
                let pane = model.artifact_panes.get(id)?;
                let swarm = bbt_ui_model::SwarmId::from_u128(pane.source.scope.swarm.0);
                let current = model.swarm_scope(swarm) == Ok(pane.source.scope);
                Some((
                    bbt_mux::Ulid(id.0.0),
                    bbt_proto::gui::UiArtifactView {
                        id: pane.source.artifact,
                        revision: pane
                            .view
                            .picture
                            .as_ref()
                            .filter(|_| current)
                            .map(|picture| picture.revision),
                        pinned: pane.source.revision.is_some(),
                        rect: [rect.x, rect.y, rect.w, rect.h],
                        error: if current {
                            pane.view.error.clone()
                        } else {
                            Some("Artifact workspace changed".into())
                        },
                    },
                ))
            })
            .collect()
    }
}
