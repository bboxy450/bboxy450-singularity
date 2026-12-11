// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Artifact panes share the scoped image reader used by documents and canvases.
use crate::documents::images::Port;
use bbt_mux::artifact_images::Images;
use bbt_proto::gui::SwarmScope;
use bbt_render::chrome::icons::Image;
use bbt_ui_model::draw::ImageAsset;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub scope: SwarmScope,
    pub artifact: bbt_mux::Ulid,
    pub revision: Option<u64>,
}

impl Source {
    fn target(&self) -> String {
        match self.revision {
            Some(revision) => format!("artifact:{}:{revision}", self.artifact),
            None => format!("artifact:{}", self.artifact),
        }
    }
}

#[derive(Debug)]
pub struct Picture {
    pub revision: u64,
    pub wasm: Option<Arc<[u8]>>,
    pub asset: ImageAsset,
    pub rasters: Vec<Arc<Image>>,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    requested: u64,
    settled: Option<u64>,
    pending: Option<u64>,
    pub picture: Option<Arc<Picture>>,
    pub error: Option<String>,
}

impl View {
    /// Matches a committed event for this live artifact. Pinned views only load once.
    pub fn changed(&mut self, source: &Source, artifact: bbt_mux::Ulid) {
        if source.artifact == artifact && source.revision.is_none() {
            self.requested += 1;
        }
    }

    /// The view admits one worker at a time. Intermediate revisions coalesce.
    pub fn begin(&mut self) -> Option<u64> {
        if self.pending.is_some() || self.settled == Some(self.requested) {
            return None;
        }
        self.pending = Some(self.requested);
        self.pending
    }

    /// The owner checks the pane identity and current scope before applying the
    /// result. A read completed behind another publication never flashes on screen.
    pub fn complete(&mut self, ticket: u64, result: Result<Picture, String>) {
        if self.pending != Some(ticket) {
            return;
        }
        self.pending = None;
        if ticket != self.requested {
            return;
        }
        self.settled = Some(ticket);
        match result {
            Ok(picture) => {
                self.picture = Some(Arc::new(picture));
                self.error = None;
            }
            Err(reason) => self.error = Some(reason),
        }
    }
}

pub fn prepare(port: &Port, source: &Source) -> Result<Picture, String> {
    let target = source.target();
    let found = port
        .resolve(&target, source.scope)
        .map_err(|e| e.to_string())?;
    if found.id != source.artifact || source.revision.is_some_and(|rev| rev != found.revision) {
        return Err("artifact reader returned a different revision".into());
    }
    let mut images = Images::default();
    let mut error = None;
    let asset = images
        .prepare(&target, |remaining| {
            port.prepare(&found, remaining)
                .inspect_err(|reason| error = Some(reason.to_string()))
        })
        .ok_or_else(|| error.unwrap_or_else(|| "artifact image budget exhausted".into()))?;
    let wasm = (found.media_type == "application/wasm")
        .then(|| port.artifact_bytes(&found))
        .transpose()
        .map_err(|error| error.to_string())?
        .map(Arc::from);
    Ok(Picture {
        revision: found.revision,
        wasm,
        asset,
        rasters: images.into_rasters(),
    })
}

#[derive(Clone, Debug)]
pub struct Pane {
    pub source: Source,
    pub view: View,
}

impl Pane {
    pub fn presentation(&self, id: bbt_proto::SeatId) -> bbt_ui_model::Seat {
        let swarm = bbt_ui_model::SwarmId::from_u128(self.source.scope.swarm.0);
        let mut row = bbt_ui_model::Seat::new(id, swarm, [0; 32], "Artifact", "artifact");
        row.title = self.source.target();
        row.process_generation = 0;
        row
    }
}
