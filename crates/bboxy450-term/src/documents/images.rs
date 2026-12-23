// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Bounded image snapshots for Markdown. `![[name]]` and `images/name` read the
//! workspace's one `.bboxy/images` folder; any other local path renders too:
//! `file:///abs`, `/abs`, `~/rel` or a path relative to the workspace root.
use bbt_doc::{Block, BlockKind, Inline, Markdown, markdown::ImageAsset};
use bbt_render::chrome::icons::Image;
use std::{path::Path, sync::Arc};

fn visit(values: &mut [Inline], load: &mut impl FnMut(&str) -> Option<ImageAsset>) {
    for value in values {
        match value {
            Inline::Image {
                target,
                asset,
                wiki,
                ..
            } => {
                let normalized = target.strip_prefix(".bboxy/").unwrap_or(target);
                let local = normalized.strip_prefix("images/");
                *asset = if local.is_some_and(|name| name.contains(['/', '\\'])) {
                    None // the folder form names one file in the folder
                } else if *wiki || local.is_some() || target.starts_with("artifact:") {
                    load(local.unwrap_or(normalized))
                } else if remote(target) {
                    None
                } else if target.contains('/') {
                    load(target)
                } else {
                    // A bare name is the images folder's form; this one is a file path.
                    load(&format!("./{target}"))
                };
            }
            Inline::Link { target, content, .. } if target.starts_with("artifact:") => {
                if let Some(asset) = load(target)
                    && asset.retained.as_ref().and_then(|p| p.payload::<InlineArtifact>()).is_some_and(|artifact| artifact.picture.wasm.is_some())
                {
                    let alt = content.iter().filter_map(|v| match v {
                        Inline::Text(t) | Inline::Code(t) => Some(t.as_str()),
                        _ => None,
                    }).collect::<String>();
                    *value = Inline::Image { target: target.clone(), alt, wiki: false, asset: Some(asset) };
                } else {
                    visit(content, load);
                }
            }
            Inline::Emphasis(v)
            | Inline::Strong(v)
            | Inline::Strike(v)
            | Inline::Link { content: v, .. } => visit(v, load),
            _ => {}
        }
    }
}
/// A URL whose bytes live off this machine: never fetched from a reply.
fn remote(target: &str) -> bool {
    let scheme = target.split_once(':').map_or("", |(scheme, _)| scheme);
    !scheme.is_empty()
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
        && !matches!(scheme, "file" | "artifact")
}

fn blocks(values: &mut [Block], load: &mut impl FnMut(&str) -> Option<ImageAsset>) {
    for block in values {
        match &mut block.kind {
            BlockKind::Paragraph(v) | BlockKind::Heading { content: v, .. } => visit(v,load),
            BlockKind::Quote(v) | BlockKind::Callout { blocks: v, .. } | BlockKind::Footnote { blocks: v, .. } => blocks(v,load),
            BlockKind::List { items, .. } => { for item in items { blocks(item,load); } }
            BlockKind::Table { header, rows, .. } => { for cell in header.iter_mut().chain(rows.iter_mut().flatten()) { visit(cell,load); } }
            _ => {}
        }
    }
}

pub(crate) fn load_targets(
    markdown: &mut Markdown,
    mut load: impl FnMut(&str) -> Option<ImageAsset>,
) {
    blocks(&mut markdown.blocks, &mut load);
}

pub fn clear(markdown: &mut Markdown) {
    blocks(&mut markdown.blocks, &mut |_| None);
}

#[derive(Clone)]
pub struct Binding {
    pub port: Arc<Port>,
    pub scope: bbt_proto::gui::SwarmScope,
    pub epoch: u64,
}
impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port) && self.stamp() == other.stamp()
    }
}
impl Binding {
    pub fn stamp(&self) -> (bbt_proto::gui::SwarmScope, u64) {
        (self.scope, self.epoch)
    }
}

/// Bind the same resolver to a seat's admitted workspace.
pub(crate) fn transcript(
    root: std::path::PathBuf,
    artifacts: Option<Binding>,
) -> Arc<bboxy450_harness::frontends::gui::rich::ImagePreparation> {
    bboxy450_harness::frontends::gui::rich::ImagePreparation::new(move |markdown| {
        load_with_artifacts(
            markdown,
            &root,
            artifacts
                .as_ref()
                .map(|binding| (binding.port.as_ref(), binding.scope)),
        )
    })
}

pub fn load(markdown: &mut Markdown, root: &Path) -> Vec<Arc<Image>> {
    load_with_artifacts(markdown, root, None)
}

pub fn load_with_artifacts(
    markdown: &mut Markdown,
    root: &Path,
    artifacts: Option<(&Port, bbt_proto::gui::SwarmScope)>,
) -> Vec<Arc<Image>> {
    load_for_host(markdown, root, artifacts).0
}

/// Executable content admitted by the same scoped resolver in every Markdown host.
pub struct InlineArtifact {
    pub address: String,
    pub picture: Arc<crate::artifact_pane::Picture>,
}

pub(crate) fn load_for_host(
    markdown: &mut Markdown,
    root: &Path,
    artifacts: Option<(&Port, bbt_proto::gui::SwarmScope)>,
) -> (Vec<Arc<Image>>, bool) {
    use bbt_mux::artifact_images::{Images, Prepared};
    bbt_rt::assert_not_ui_thread();
    let mut images = Images::default();
    let mut follows_artifact = false;
    load_targets(markdown, |target| {
        if let Some(address) = target.strip_prefix("artifact:") {
            follows_artifact |= bbt_mux::artifact_images::artifact_address(address)
                .is_some_and(|(_, revision)| revision.is_none());
        }
        images.prepare(target, |remaining| {
            if target.starts_with("artifact:") {
                let (port, scope) = artifacts
                    .ok_or_else(|| bbt_mux::store::invalid("artifact host unavailable"))?;
                let found = port.resolve(target, scope)?;
                port.markdown_image(&found, scope, target, remaining)
            } else {
                decode(root, target, remaining)
                    .map(Prepared::raster)
                    .map_err(bbt_mux::store::invalid)
            }
        })
    });
    (images.into_rasters(), follows_artifact)
}

/// The document and rich transcript workers share one native read door and
/// a disposable geometry cache. They never derive a filesystem path from Markdown.
pub struct Port {
    runtime: std::path::PathBuf,
    sender: tokio::sync::mpsc::WeakSender<crate::cockpit::UiMsg>,
    geometry: bbt_mux::artifact_images::GeometryCache,
}

impl Port {
    pub fn new(
        runtime: std::path::PathBuf,
        sender: tokio::sync::mpsc::WeakSender<crate::cockpit::UiMsg>,
    ) -> Self {
        Self {
            runtime,
            sender,
            geometry: Default::default(),
        }
    }
    pub fn resolve(
        &self,
        target: &str,
        scope: bbt_proto::gui::SwarmScope,
    ) -> bbt_mux::store::Result<bbt_mux::artifact_images::Resolved> {
        use bbt_mux::store::invalid;
        bbt_rt::assert_not_ui_thread();
        let (id, revision) =
            bbt_mux::artifact_images::artifact_address(target.strip_prefix("artifact:").unwrap_or(target))
                .ok_or_else(|| invalid("invalid artifact address"))?;
        let sender = self
            .sender
            .upgrade()
            .ok_or_else(|| invalid("artifact reader detached"))?;
        use std::time::Duration;
        let (finish, done) = tokio::sync::oneshot::channel();
        bbt_rt::handle().spawn(async move {
            let read = async {
                loop {
                    let (reply, receive) = tokio::sync::oneshot::channel();
                    sender
                        .send(crate::cockpit::UiMsg::ArtifactImage {
                            id,
                            revision,
                            scope,
                            reply,
                        })
                        .await
                        .map_err(|_| invalid("artifact reader detached"))?;
                    match receive.await.map_err(|_| invalid("artifact reader detached"))? {
                        Ok(image) => return Ok(image),
                        Err(error) if matches!(error.code.as_str(), "provider_busy" | "workspace_pending") => {
                            let delay = error.retry_after_ms.unwrap_or(25).clamp(25, 100);
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                        }
                        Err(error) => return Err(invalid(error.to_string())),
                    }
                }
            };
            let result = tokio::time::timeout(Duration::from_secs(3), read)
                .await
                .unwrap_or_else(|_| Err(invalid("artifact read expired")));
            let _ = finish.send(result);
        });
        done.blocking_recv()
            .map_err(|_| invalid("artifact reader detached"))?
    }
    pub fn prepare(
        &self,
        found: &bbt_mux::artifact_images::Resolved,
        remaining: u64,
    ) -> bbt_mux::store::Result<bbt_mux::artifact_images::Prepared> {
        bbt_mux::artifact_images::Prepared::artifact(
            found,
            &self.runtime,
            &self.geometry,
            remaining,
        )
    }
    pub fn bytes(
        &self,
        found: &bbt_mux::artifact_images::Resolved,
    ) -> bbt_mux::store::Result<Vec<u8>> {
        found.bytes(&self.runtime)
    }
    pub fn markdown_image(
        &self,
        found: &bbt_mux::artifact_images::Resolved,
        scope: bbt_proto::gui::SwarmScope,
        target: &str,
        remaining: u64,
    ) -> bbt_mux::store::Result<bbt_mux::artifact_images::Prepared> {
        let (mut prepared, wasm) = if found.media_type == "application/wasm" {
            let wasm = self.bytes(found)?;
            let prepared = bbt_mux::artifact_images::Prepared::wasm_frame(found, &wasm, remaining, 1)?;
            (prepared, Some(Arc::from(wasm)))
        } else {
            (self.prepare(found, remaining)?, None)
        };
        let asset = prepared.asset_mut();
        let fit_width = wasm.is_some() || asset.retained.as_ref().is_some_and(|image| image.fits_width());
        let artifact = InlineArtifact {
            address: format!("{}/{:?}/{target}", found.root, scope),
            picture: Arc::new(crate::artifact_pane::Picture {
                revision: found.revision,
                wasm,
                asset: asset.clone(),
                rasters: Vec::new(),
            }),
        };
        let retained = bbt_ui_model::draw::RetainedImage::new(asset.size(), artifact);
        asset.retained = Some(if fit_width { retained.fitting_width() } else { retained });
        Ok(prepared)
    }
    pub fn image(
        &self,
        target: &str,
        scope: bbt_proto::gui::SwarmScope,
        remaining: u64,
    ) -> bbt_mux::store::Result<bbt_mux::artifact_images::Prepared> {
        let found = self.resolve(target, scope)?;
        self.prepare(&found, remaining)
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "bounded image IO on the preparation worker; load asserts not UI"
)]
fn decode(root: &Path, name: &str, remaining_pixels: u64) -> Result<Image, String> {
    if let Some(path) = local_path(root, name) {
        // The operator's own files: follow links, then read the real file.
        return read(&path.canonicalize().map_err(|e| e.to_string())?, remaining_pixels);
    }
    if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err("image must name a file in .bboxy/images".into());
    }
    let base = root.join(".bboxy/images");
    if base.canonicalize().map_err(|e|e.to_string())? != base {
        return Err("image folder must remain in the captured workspace".into());
    }
    let path = base.join(name);
    let metadata = path.symlink_metadata().map_err(|e|e.to_string())?;
    if !metadata.is_file() || metadata.len()>16*1024*1024 || path.canonicalize().map_err(|e|e.to_string())?.parent()!=Some(base.as_path()) {
        return Err("image must be a bounded regular local file".into());
    }
    read(&path, remaining_pixels)
}

/// A path-shaped target: `file://` URL, absolute, home-relative or
/// workspace-relative. A bare name is the images folder's and returns None.
fn local_path(root: &Path, target: &str) -> Option<std::path::PathBuf> {
    if let Some(url) = target.strip_prefix("file://") {
        let path = url.strip_prefix("localhost").unwrap_or(url);
        return path.starts_with('/').then(|| unescape(path).into());
    }
    if let Some(rest) = target.strip_prefix("~/") {
        return std::env::var_os("HOME").map(|home| Path::new(&home).join(rest));
    }
    if target.starts_with('/') {
        return Some(target.into());
    }
    target.contains('/').then(|| root.join(target))
}

/// Percent-decoding for `file://` URLs (`%20` and friends).
fn unescape(path: &str) -> String {
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let pair = bytes.clone().take(2).collect::<Vec<_>>();
            if let Some(v) = std::str::from_utf8(&pair).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).filter(|_| pair.len() == 2) {
                out.push(v);
                bytes.nth(1);
                continue;
            }
        }
        out.push(b);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One bounded read of a regular file, decoded by whatever the platform reads.
#[allow(
    clippy::disallowed_methods,
    reason = "bounded image IO on the preparation worker; load asserts not UI"
)]
fn read(path: &Path, remaining_pixels: u64) -> Result<Image, String> {
    const MAX: usize = bbt_render::image::MAX_IMAGE_BYTES;
    let mut options=std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX as u64 {
        return Err("image must be a bounded regular file".into());
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX {
        return Err("image grew past its read bound".into());
    }
    let image =
        bbt_render::image::decode_image(&bytes, remaining_pixels).map_err(|e| e.to_string())?;
    use sha2::Digest;
    Ok(Image {
        name: format!("document/{:x}", sha2::Sha256::digest(&bytes)),
        width: image.width,
        height: image.height,
        rgba: image.rgba,
    })
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "private filesystem fixture runs outside the UI thread"
)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    fn png(path: &Path, width: u32, height: u32) {
        let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&vec![71; (width * height) as usize])
            .unwrap();
    }

    fn populated(doc: &Markdown) -> usize {
        let mut count = 0;
        for block in &doc.blocks {
            if let BlockKind::Paragraph(inlines) = &block.kind {
                count += inlines
                    .iter()
                    .filter(|inline| matches!(inline, Inline::Image { asset: Some(_), .. }))
                    .count();
            }
        }
        count
    }

    #[test]
    fn artifact_image_port_retries_capacity_without_rebinding() {
        use bbt_mux::{Ulid, artifact_images::Resolved, knowledge::data_source::CommandError};
        let (sender, mut inbox) = tokio::sync::mpsc::channel(1);
        let fixture = tempfile::tempdir().unwrap();
        let port = Port::new(fixture.path().to_owned(), sender.downgrade());
        let id = Ulid::new();
        let scope = bbt_proto::gui::SwarmScope {
            swarm: Ulid::new(),
            revision: 7,
        };
        let image = Resolved {
            root: "private test root".into(),
            id,
            revision: 1,
            digest: "private test digest".into(),
            media_type: "image/svg+xml".into(),
            bytes: 0,
        };
        let worker = std::thread::spawn(move || {
            for result in [
                Err(CommandError::new("provider_busy", "occupied")),
                Ok(image),
                Err(CommandError::new("swarm_root_changed", "retargeted")),
            ] {
                let Some(crate::cockpit::UiMsg::ArtifactImage {
                    id: requested,
                    revision,
                    scope: binding,
                    reply,
                }) = inbox.blocking_recv()
                else {
                    panic!("expected an artifact read")
                };
                assert_eq!((requested, revision, binding), (id, Some(1), scope));
                reply.send(result).unwrap();
            }
        });
        let target = format!("artifact:{id}:1");
        assert_eq!(port.resolve(&target, scope).unwrap().reference(), target);
        assert!(port.resolve(&target, scope).unwrap_err().to_string().contains("swarm_root_changed"));
        worker.join().unwrap();
    }

    #[test]
    fn any_local_image_path_renders_and_remote_urls_do_not() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("media/with space")).unwrap();
        png(&root.join("media/hero.png"), 3, 2);
        png(&root.join("media/with space/shot.png"), 4, 2);
        png(&root.join("top.png"), 5, 2);
        symlink(root.join("top.png"), root.join("media/link.png")).unwrap();
        png(&root.join("huge.png"), 2048, 1);
        let absolute = root.join("media/hero.png");
        let source = [
            format!("![abs]({})", absolute.display()),
            format!("![url](file://{})", root.join("media/with%20space/shot.png").display()),
            "![relative](media/hero.png)".into(),
            "![bare](top.png)".into(),
            "![symlink](media/link.png)".into(),
            "![wide](huge.png)".into(),
            "![remote](https://example.com/hero.png)".into(),
            "![missing](media/nope.png)".into(),
        ]
        .join("\n\n");
        let mut markdown = bbt_doc::parse(&source);
        let widths: std::collections::BTreeSet<u32> =
            load(&mut markdown, &root).iter().map(|image| image.width).collect();
        assert_eq!(populated(&markdown), 6, "{source}");
        #[cfg(target_vendor = "apple")]
        assert_eq!(widths, [3, 4, 5, 2047].into());
        #[cfg(not(target_vendor = "apple"))]
        assert_eq!(widths, [3, 4, 5].into());
        assert_eq!(unescape("/a%20b/%zz%2"), "/a b/%zz%2");
    }

    #[test]
    fn images_resolve_a_message_with_refusals_and_whole_message_limits() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let base = root.join(".bboxy/images");
        fs::create_dir_all(&base).unwrap();
        png(&base.join("ok.png"), 2047, 1);
        png(&base.join("side.png"), 2048, 1);
        fs::File::create(base.join("oversize.png"))
            .unwrap()
            .set_len(16_777_217)
            .unwrap();
        png(&base.join("large.png"), 2000, 2000);
        png(&root.join("outside.png"), 2, 2);
        symlink(root.join("outside.png"), base.join("linked.png")).unwrap();
        let source = [
            "first ![ok](images/ok.png) last",
            "![again](images/ok.png)",
            "![absent](images/absent.png)",
            "![oversize](images/oversize.png)",
            "![side](images/side.png)",
            "![link](images/linked.png)",
            "![escape](images/../outside.png)",
            "![pixel budget](images/large.png)",
        ]
        .join(
            "

",
        );
        let mut markdown = bbt_doc::parse(&source);
        let assets = load(&mut markdown, &root);
        // On macOS the 2048-wide side.png is scaled to the atlas instead of refused.
        let side = usize::from(cfg!(target_vendor = "apple"));
        assert_eq!(assets.len(), 1 + side);
        assert!(assets.iter().all(|image| image.width == 2047));
        assert_eq!(populated(&markdown), 2 + side);
        assert!(markdown.source.contains("first ") && markdown.source.contains(" last"));

        let mut sixteen = (0..16)
            .map(|n| format!("![missing](images/missing-{n}.png)"))
            .collect::<Vec<_>>();
        sixteen.insert(1, sixteen[0].clone());
        sixteen.push("![refused](images/ok.png)".into());
        let mut markdown = bbt_doc::parse(&sixteen.join(
            "

",
        ));
        assert!(load(&mut markdown, &root).is_empty());
        sixteen.remove(2);
        let mut markdown = bbt_doc::parse(&sixteen.join(
            "

",
        ));
        assert_eq!(load(&mut markdown, &root).len(), 1);
    }
}
