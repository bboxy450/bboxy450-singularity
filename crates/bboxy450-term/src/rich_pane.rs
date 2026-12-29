// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Disposable native face. IO, Markdown and HarnessView projection stay on workers.
//! UI drain allocation: 0.3ms aggregate. UI projection/composition: 0.6ms aggregate.
//! Transcript/cache allocation: 32MiB per view, not a measured heap bound.
mod voice;
use bboxy450_harness::frontends::gui::{
    bridge::Bridge,
    rich::ImagePreparation,
    view::{Action, Frame, HarnessView},
};
use bbt_ui::{self as ui, components as c};
use bbt_ui_model::{
    draw::{DrawList, Prim},
    layout::Rect,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc};
#[derive(Debug)]
pub enum Input {
    Edit(ui::text_edit::Command),
    Attach(bboxy450_harness::frontends::gui::attachments::Intake),
    Enter,
    Queue,
    QueueResult(bbt_mux::Ulid, Result<(), String>),
    FeedDocument(String),
    Tab,
    Cancel,
    Click([f32; 2]),
    Wheel([f32; 2], f32),
    Wheel2D([f32; 2], [f32; 2]),
    Focus(bool),
    Size(Rect),
}
impl Input {
    /// Native paste and private fixtures enter the same identity-fenced worker queue.
    pub fn clipboard(content: bboxy450_term_desktop::ClipboardContent) -> Self {
        use bboxy450_harness::frontends::gui::attachments::Intake;
        use bboxy450_term_desktop::{ClipboardContent, ClipboardImageFormat};
        match content {
            ClipboardContent::Text(text) => Self::Edit(ui::text_edit::Command::Insert(text)),
            ClipboardContent::Image { bytes, format } => Self::Attach(match format {
                ClipboardImageFormat::Png => Intake::Png(bytes),
                ClipboardImageFormat::Tiff => Intake::EncodedImage {
                    bytes,
                    png: |bytes| {
                        bboxy450_term_desktop::clipboard_image_png(
                            bytes,
                            ClipboardImageFormat::Tiff,
                        )
                        .map_err(|e| e.to_string())
                    },
                },
            }),
        }
    }
}
/// One draft survives frame replacement and tab switches until the host acknowledges it.
pub struct QueuedDraft {
    pub op: bbt_mux::Ulid,
    pub text: String,
    pub generation: u64,
    pub sent: AtomicBool,
}
impl QueuedDraft {
    fn capture(view: &HarnessView, generation: u64) -> Result<Arc<Self>, String> {
        let text = &view.composer.view.text;
        if view.composer.composing()
            || view.attachment_count() + view.pending_attachment_count() != 0
        {
            return Err("Finish composing and remove attachments to queue a text task".into());
        }
        if text.trim().is_empty() || text.len() > 65536 {
            return Err("Enter a task of up to 64 KiB".into());
        }
        Ok(Arc::new(Self {
            op: bbt_mux::Ulid::new(),
            text: text.clone(),
            generation,
            sent: AtomicBool::new(false),
        }))
    }
    fn complete(&self, view: &mut HarnessView, result: Result<(), String>) {
        view.notice = Some(match result {
            Ok(()) => {
                if view.composer.view.text == self.text && !view.composer.composing() {
                    view.edit(ui::text_edit::Command::SelectAll);
                    view.edit(ui::text_edit::Command::Delete { backwards: true });
                }
                "Queued by user · Added to attention".into()
            }
            Err(reason) => format!("Check Tasks before retrying · {reason}"),
        });
        view.invalidate();
    }
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub queued: Option<Arc<QueuedDraft>>,
    pub theme: ui::Theme,
    pub appearance_revision: u64,
    artifact_stamp: Option<(bbt_proto::gui::SwarmScope, u64)>,
    pub paints: Arc<Vec<c::Paint>>,
    pub text_runs: Arc<Vec<ui::text_selection::Run>>,
    pub controls: Arc<Vec<(Rect, ui::cursor::Cursor)>>,
    pub links: Arc<ui::modules::document_modal::controller::Regions>,
    pub ready: bool,
    pub image_intake: bool,
    pub images: Vec<Arc<bbt_render::chrome::icons::Image>>,
    pub attachment_count: usize,
    pub pending_attachment_count: usize,
    pub revision: u64,
    pub generation: u64,
    /// Worker completion receipt, including rejected captured input.
    pub completed_inputs: u64,
    pub notice: Option<String>,
    pub rect: Option<Rect>,
    pub projection: Duration,
    pub retained_items: usize,
    pub order_len: usize,
    pub duplicate_durable: u64,
    pub send_rect: Option<Rect>,
    pub ime_caret: Option<Rect>,
    pub focused: bool,
    pub composer_len: usize,
    pub scroll: [f32; 2],
    pub approval_choices: Vec<[f32; 4]>,
    pub error: Option<String>,
    pub cursor: Option<(
        bboxy450_harness::protocol::SessionId,
        bboxy450_harness::protocol::Epoch,
        bboxy450_harness::protocol::Seq,
    )>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    session: bboxy450_harness::protocol::SessionId,
    epoch: bboxy450_harness::protocol::Epoch,
    generation: u64,
}
struct Request {
    input: Input,
    identity: Option<Identity>,
}
impl Request {
    fn remote_allowed(&self, current: Option<Identity>, ready: bool, retired: bool) -> bool {
        let remote = matches!(
            &self.input,
            Input::Enter
                | Input::Queue
                | Input::FeedDocument(_)
                | Input::Click(_)
                | Input::Cancel
                | Input::Attach(_)
                | Input::Tab
        );
        !remote || (ready && !retired && self.identity.is_some() && self.identity == current)
    }
}
struct Signal(Arc<Notify>);
impl bbt_rt::Waker for Signal {
    fn wake(&self) {
        self.0.notify_one();
    }
}
/// What a pane leaves when it goes off screen: its whole view (draft, scroll,
/// folds), the transcript and solved rows it showed, and its clock origin.
/// Parked costs memory only; coming back shows it at once and streams the rest.
pub struct Parked {
    queued: Option<Arc<QueuedDraft>>,
    view: HarnessView,
    retained: bboxy450_harness::frontends::gui::bridge::Retained,
    image_root: Option<PathBuf>,
    image_preparation: Option<Arc<ImagePreparation>>,
    artifacts: Option<crate::documents::images::Binding>,
    started: Instant,
}
/// The UI exclusively reserves each seat's next draft position before workers
/// are scheduled. Hidden views park without a transcript or layout worker.
pub type Draft = Option<tokio::sync::oneshot::Receiver<Parked>>;
struct DraftReservation {
    previous: Draft,
    save: tokio::sync::oneshot::Sender<Parked>,
    #[cfg(test)]
    control: DraftControl,
}
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum DraftControl {
    Keep,
    EarlyRestore,
    DropAcceptedTail,
}
fn reserve_draft(draft: &mut Draft) -> DraftReservation {
    let (save, next) = tokio::sync::oneshot::channel();
    DraftReservation {
        previous: draft.replace(next),
        save,
        #[cfg(test)]
        control: DraftControl::Keep,
    }
}
pub struct Pane {
    appearance: Arc<AtomicU64>,
    appearance_wake: Arc<Notify>,
    artifacts: tokio::sync::watch::Sender<Option<crate::documents::images::Binding>>,
    pub generation: u64,
    pub path: PathBuf,
    pub image_root: Option<PathBuf>,
    pub rect: Rect,
    pub snapshot: Snapshot,
    pub dirty: bbt_rt::DirtySet,
    latest: Arc<bbt_rt::Latest<Snapshot>>,
    commands: mpsc::Sender<Request>,
    _task: tokio::task::JoinHandle<()>,
    retired: Arc<AtomicBool>,
    published_inputs: Arc<AtomicU64>,
}
impl Drop for Pane {
    fn drop(&mut self) {
        self.retired.store(true, Ordering::Release);
        // Dropping the sender closes the queue after accepted local edits drain.
    }
}
impl Pane {
    pub fn connect(
        path: PathBuf,
        generation: u64,
        rect: Rect,
        after: Option<(
            bboxy450_harness::protocol::Epoch,
            bboxy450_harness::protocol::Seq,
        )>,
        waker: Arc<dyn bbt_rt::Waker>,
    ) -> Self {
        let mut draft = Draft::default();
        Self::connect_retained(path, generation, rect, after, waker, &mut draft)
    }
    pub fn connect_retained(
        path: PathBuf,
        generation: u64,
        rect: Rect,
        after: Option<(
            bboxy450_harness::protocol::Epoch,
            bboxy450_harness::protocol::Seq,
        )>,
        waker: Arc<dyn bbt_rt::Waker>,
        draft: &mut Draft,
    ) -> Self {
        Self::connect_scoped(path, generation, rect, after, waker, draft, None)
    }

    pub fn connect_scoped(
        path: PathBuf,
        generation: u64,
        rect: Rect,
        after: Option<(
            bboxy450_harness::protocol::Epoch,
            bboxy450_harness::protocol::Seq,
        )>,
        waker: Arc<dyn bbt_rt::Waker>,
        draft: &mut Draft,
        image_root: Option<PathBuf>,
    ) -> Self {
        // The worker owns the predecessor receiver and new sender.
        let reservation = reserve_draft(draft);
        Self::connect_handoff(
            path,
            generation,
            rect,
            after,
            waker,
            std::future::ready(Some(reservation)),
            image_root,
        )
    }
    fn connect_handoff(
        path: PathBuf,
        generation: u64,
        rect: Rect,
        after: Option<(
            bboxy450_harness::protocol::Epoch,
            bboxy450_harness::protocol::Seq,
        )>,
        waker: Arc<dyn bbt_rt::Waker>,
        handoff: impl std::future::Future<Output = Option<DraftReservation>> + Send + 'static,
        image_root: Option<PathBuf>,
    ) -> Self {
        let dirty = bbt_rt::DirtySet::new(1, waker);
        let latest = Arc::new(bbt_rt::Latest::new(dirty.paint_source(0)));
        let (commands, mut input) = mpsc::channel(64);
        let (artifacts, mut image_bindings) =
            tokio::sync::watch::channel(None::<crate::documents::images::Binding>);
        let appearance = Arc::new(AtomicU64::new(0));
        let appearance_wake = Arc::new(Notify::new());
        let worker_appearance = appearance.clone();
        let worker_appearance_wake = appearance_wake.clone();
        let mut out = latest.clone();
        let socket = path.clone();
        let worker_image_root = image_root.clone();
        let retired = Arc::new(AtomicBool::new(false));
        let worker_retired = retired.clone();
        let published_inputs = Arc::new(AtomicU64::new(0));
        let worker_published = published_inputs.clone();
        let task=bbt_rt::handle().spawn(async move {
            let Some(reservation)=handoff.await else{return;};
            let DraftReservation {previous:previous_draft,save:save_draft,#[cfg(test)]control}=reservation;
            #[cfg(test)]
            let previous_draft=if control==DraftControl::EarlyRestore {drop(previous_draft);None} else {previous_draft};
            let saved = match previous_draft { Some(previous) => previous.await.ok(), None => None };
            let notify=Arc::new(Notify::new());
            let mut bridge=Bridge::new(Arc::new(Signal(notify.clone())));
            let mut images = image_bindings.borrow_and_update().clone();
            let mut image_preparation = saved.as_ref()
                .filter(|parked| parked.image_root == worker_image_root && parked.artifacts == images)
                .and_then(|parked| parked.image_preparation.clone())
                .or_else(|| worker_image_root.clone().map(|root| crate::documents::images::transcript(root,images.clone())));
            bridge.set_image_preparation(image_preparation.clone());
            let mut queued = saved.as_ref().and_then(|p| p.queued.clone());
            let (mut view, started) = match saved {
                // Same view, same clock: what was on screen, then only newer events.
                Some(Parked{view,retained,started,..}) => {
                    let zoom=view.zoom();
                    bridge.set_zoom(zoom.percent());
                    bridge.reattach(socket,retained);
                    (view, started)
                }
                None => {
                    let mut view=HarnessView::default();
                    view.anim=bboxy450_harness::frontends::gui::anim::Clock::live(bboxy450_harness::frontends::gui::anim::Clock::reduced_motion_preferred());
                    // Embedded text is one zoom step smaller; standalone keeps its own size.
                    view.restore_zoom(view.zoom().step(-1),&bridge);
                    bridge.connect(socket,after);
                    (view, Instant::now())
                }
            };
            view.invalidate();
            let mut rect=rect;
            let mut completed_inputs=0_u64;
            let mut voice=voice::Voice::default();
            loop {
                #[cfg(test)]
                if control==DraftControl::DropAcceptedTail && worker_retired.load(Ordering::Acquire) {break;}
                let mut batch=Vec::new();
                let animation=if voice.active(){Some(40.)}else{view.anim.next_frame()};
                tokio::select!{biased;cmd=input.recv()=>{let Some(cmd)=cmd else{break;};batch.push(cmd);},_=notify.notified()=>{},_=worker_appearance_wake.notified()=>{},changed=image_bindings.changed()=>{if changed.is_err(){break;}},_=async { match animation { Some(ms)=>tokio::time::sleep(Duration::from_secs_f32((ms/1000.).max(1./60.))).await,None=>std::future::pending::<()>().await }}=>{}}
                while batch.len()<64 {match input.try_recv(){Ok(cmd)=>batch.push(cmd),Err(_)=>break}}
                let binding=image_bindings.borrow_and_update().clone();
                if binding != images {
                    images=binding;
                    image_preparation=worker_image_root.clone().map(|root|crate::documents::images::transcript(root,images.clone()));
                    bridge.set_image_preparation(image_preparation.clone());
                }
                let artifact_stamp=images.as_ref().map(crate::documents::images::Binding::stamp);
                let appearance=worker_appearance.clone();
                let retired=worker_retired.clone();
                let published=worker_published.clone();
                let prepared=bboxy450_harness::runtime::blocking(move || {
                    view.anim.tick(started.elapsed().as_secs_f32()*1000.);
                    let appearance_revision=appearance.load(Ordering::Acquire);
                    let theme=if appearance_revision & 1 == 1 { ui::Theme::Light } else { ui::Theme::Dark };
                    view.set_theme(theme); bridge.set_appearance(theme, view.theme_revision());
                    bridge.drain(Duration::from_micros(300));
                    view.update_inputs(&bridge);
                    voice.update(&mut view,bridge.state.transcript.session.map(|session|Identity{session,epoch:bridge.state.transcript.epoch,generation}));
                    for request in batch {
                        let request:Request=request;
                        completed_inputs+=1;
                        let current=bridge.state.transcript.session.map(|session|Identity{session,epoch:bridge.state.transcript.epoch,generation});
                        let same=request.identity==current;
                        if !request.remote_allowed(current,bridge.state.ready,retired.load(Ordering::Acquire)) {
                            view.notice=Some("Session changed or unavailable; wait for its frame before submitting".into());view.invalidate();continue;
                        }
                        if !same && request.identity.is_some() && matches!(request.input,Input::Edit(_)){continue;}
                        match request.input {
                        Input::Size(r)=>rect=r,
                        Input::Attach(source)=>view.intake(source,&bridge),
                        Input::Focus(f)=>{view.focused=f;view.invalidate();},
                        Input::Edit(cmd)=>{
                            let key=match &cmd{ui::text_edit::Command::Move{motion:ui::text_edit::Motion::Up,..}=>Some(ui::modules::approval::Key::Up),ui::text_edit::Command::Move{motion:ui::text_edit::Motion::Down,..}=>Some(ui::modules::approval::Key::Down),_=>None};
                            if !key.is_some_and(|key|view.approval_key(key,&bridge)||view.complete(key)){view.edit(cmd);}
                        },
                        Input::Tab=>{view.run_completion(&bridge);},
                        Input::Queue=>{
                            if queued.is_none() {
                                view.notice=Some(match QueuedDraft::capture(&view,generation) {
                                    Ok(draft)=>{queued=Some(draft);"Adding to attention…".into()},
                                    Err(reason)=>reason,
                                });
                                view.invalidate();
                            }
                        },
                        Input::QueueResult(op,result)=>{
                            if let Some(draft)=queued.take_if(|q|q.op==op) {
                                draft.complete(&mut view,result);
                            }
                        },
                        Input::Enter if queued.is_some()=>{},
                        Input::Enter=>{if !view.approval_key(ui::modules::approval::Key::Enter,&bridge)&&!view.run_completion(&bridge){send_draft(&mut view,&bridge);}},
                        Input::FeedDocument(text) => {
                            use bboxy450_harness::protocol::{InputBlock, Op, TurnMode};
                            let op = Op::UserTurn {
                                blocks: vec![InputBlock::Text { text }],
                                mode: TurnMode::Queue,
                            };
                            view.notice = match bridge.send(op) {
                                Ok(_) => {
                                    view.follow_latest();
                                    None
                                }
                                Err(error) => Some(format!(
                                    "Document not submitted: {}",
                                    bboxy450_harness::frontends::gui::bridge::refusal_text(&error)
                                )),
                            };
                            view.invalidate();
                        },
                        Input::Cancel=>{view.cancel_prompt(&bridge);},
                        // Adapted from bboxy450-harness gui/window.rs pointer routing.
                        // https://github.com/bboxy450/bboxy450-harness/blob/main/ATTRIBUTION.md
                        Input::Click(at)=>{
                            if same && voice.click(&mut view,at,current){continue;}
                            if let Some((_,action))=view.frame.actions.iter().find(|(r,_)|hit(*r,at)).cloned(){
                                if matches!(action,Action::Stop|Action::StopAt(_)){
                                    if matches!(action,Action::StopAt(epoch) if epoch!=bridge.state.transcript.epoch){view.notice=Some("Session replaced".into());view.invalidate();}else{let _=bridge.send(bboxy450_harness::protocol::Op::Interrupt{turn:None});}
                                }else{view.activate(action,&bridge);}
                            } else if let Some(layout)=&view.frame.layout && let Ok(regions)=ui::modules::composer::Regions::new(layout) {
                                match regions.hit(at) {
                                    Some(ui::modules::composer::Hit::Send) if queued.is_none()=>{if view.send_stops(&bridge.state){view.activate(Action::Interrupt,&bridge);}else{send_draft(&mut view,&bridge);}},
                                    Some(ui::modules::composer::Hit::Body)=>{view.composer.handle(ui::modules::composer::Command::Focus(ui::modules::composer::Field::Body));view.invalidate();},
                                    _=>{},
                                }
                            }
                        },
                        Input::Wheel(at,dy)=>{view.wheel(at,dy);},
                        Input::Wheel2D(at,delta)=>{view.wheel_delta(at,delta);},
                    }}
                    bridge.set_width(rect.w);
                    let at=Instant::now();
                    let (paints,error,send_rect)=match view.render(&bridge.state,[rect.w,rect.h]) {
                        Ok(frame)=>(Arc::new(voice.paint(frame,rect)),bridge.state.error.clone(),frame.layout.as_ref().and_then(|l|bboxy450_harness::frontends::gui::view::find(l,"composer/send")).map(|n|n.rect)),Err(error)=>(Arc::default(),Some(error),None)
                    };
                    view.request_visible_rows(&bridge);
                    let text_runs=Arc::new(selection_runs(&view.frame,rect));
                    let controls=Arc::new(view.frame.actions.iter().map(|(rect,action)| (*rect, if matches!(action, Action::Menu(_)) {ui::cursor::Cursor::Default} else {ui::cursor::Cursor::Pointer})).collect());
                    let approval_choices=view.frame.actions.iter().filter_map(|(r,a)|matches!(a,Action::Approval(..)).then_some([r.x,r.y,r.w,r.h])).take(16).collect();
                    view.anim.frame_cost(at.elapsed().as_secs_f32()*1000.);
                    let ime_caret=view.frame.layout.as_ref().and_then(|l|ui::modules::composer::Regions::new(l).ok()).and_then(|r|r.caret);
                    let mut images = view.attachment_images();
                    images.extend(view.transcript_images());
                    let snapshot=Snapshot{queued:queued.clone(),theme,appearance_revision,artifact_stamp,text_runs,controls,links:view.frame.links.clone(),image_intake:bridge.image_intake_available(),images,attachment_count:view.attachment_count(),pending_attachment_count:view.pending_attachment_count(),generation,completed_inputs,notice:view.notice.clone(),retained_items:bridge.state.transcript.items.len(),order_len:bridge.state.transcript.order.len(),duplicate_durable:bridge.state.transcript.duplicate_durable,send_rect,ime_caret,focused:view.focused,composer_len:view.composer.view.text.len(),scroll:[view.frame.scroll,view.frame.max_scroll],approval_choices,paints,ready:bridge.state.ready,revision:bridge.state.revision,rect:Some(rect),projection:at.elapsed(),cursor:bridge.state.transcript.session.map(|session|(session,bridge.state.transcript.epoch,bridge.state.transcript.cursor)),error};
                    out.publish(snapshot);
                    published.store(completed_inputs, Ordering::Release);
                    (bridge,view,rect,out,completed_inputs,voice,queued)
                }).await;
                let (b,v,r,o,c,d,q)=prepared;queued=q;voice=d;bridge=b;view=v;rect=r;out=o;completed_inputs=c;
            }
            let retained=bridge.retained();
            let _ = save_draft.send(Parked{queued,view,retained,image_root:worker_image_root,image_preparation,artifacts:images,started});
        });
        Self {
            appearance,
            appearance_wake,
            artifacts,
            generation,
            path,
            image_root,
            rect,
            snapshot: Snapshot::default(),
            dirty,
            latest,
            commands,
            _task: task,
            retired,
            published_inputs,
        }
    }
    /// Latest local appearance bypasses the bounded input queue. No agent op,
    /// identity grant or OS lookup is involved; obsolete completed paint is fenced.
    pub fn set_artifacts(&self, binding: Option<crate::documents::images::Binding>) {
        self.artifacts.send_if_modified(|current| {
            if *current == binding {
                return false;
            }
            *current = binding;
            true
        });
    }

    pub fn set_theme(&self, theme: ui::Theme) -> bool {
        let light = u64::from(theme == ui::Theme::Light);
        let changed = self
            .appearance
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                ((old & 1) != light).then(|| ((old >> 1).wrapping_add(1) << 1) | light)
            })
            .is_ok();
        if changed {
            self.appearance_wake.notify_one();
        }
        changed
    }
    pub fn send(&self, input: Input) -> bool {
        self.commands
            .try_send(Request {
                input,
                identity: self.snapshot.cursor.map(|(session, epoch, _)| Identity {
                    session,
                    epoch,
                    generation: self.snapshot.generation,
                }),
            })
            .is_ok()
    }
    /// Observe completed command publication without consuming the Latest slot.
    /// Used by unattended diagnostics to coordinate a pending-frame witness.
    pub fn published_inputs(&self) -> u64 {
        self.published_inputs.load(Ordering::Acquire)
    }
    pub fn resize(&mut self, rect: Rect) {
        if self.rect != rect && self.send(Input::Size(rect)) {
            self.rect = rect;
        }
    }
    /// Constant-work Latest exchange; callers share one aggregate deadline.
    pub fn drain(&mut self) -> bool {
        self.dirty.drain();
        let expected = self
            .artifacts
            .borrow()
            .as_ref()
            .map(crate::documents::images::Binding::stamp);
        let changed = if let Some(next) = self
            .latest
            .take()
            .filter(|next| next.artifact_stamp == expected)
        {
            self.snapshot = next;
            true
        } else {
            false
        };
        self.latest.complete_drain();
        changed
    }
    pub fn painted(&self) -> &[c::Paint] {
        if self.snapshot.rect == Some(self.rect)
            && self.snapshot.appearance_revision == self.appearance.load(Ordering::Acquire)
        {
            &self.snapshot.paints
        } else {
            &[]
        }
    }
}
fn send_draft(view: &mut HarnessView, bridge: &Bridge) {
    if view.composer.view.text.trim() == "/stop" {
        view.edit(ui::text_edit::Command::SelectAll);
        view.edit(ui::text_edit::Command::Insert("/interrupt".into()));
    }
    view.activate(Action::Send, bridge);
}
fn shift_rect(r: &mut Rect, at: [f32; 2]) {
    r.x += at[0];
    r.y += at[1];
}
fn shift_list(mut list: DrawList, at: [f32; 2]) -> DrawList {
    fn shift(p: &mut Prim, at: [f32; 2]) {
        match p {
            Prim::Path { origin, .. } | Prim::PathShadow { origin, .. } => {
                origin[0] += at[0];
                origin[1] += at[1];
            }
            Prim::Text {
                origin, baseline, ..
            }
            | Prim::TextShadow {
                origin, baseline, ..
            } => {
                origin[0] += at[0];
                origin[1] += at[1];
                if let Some(y) = baseline {
                    *y += at[1];
                }
            }
            Prim::Rect { rect, .. }
            | Prim::Gloss { rect, .. }
            | Prim::Icon { rect, .. }
            | Prim::Image { rect, .. }
            | Prim::Clip { rect, .. } => shift_rect(rect, at),
            Prim::Hairline { from, to, .. } => {
                for p in [from, to] {
                    p[0] += at[0];
                    p[1] += at[1];
                }
            }
            Prim::Group {
                primitives, mask, ..
            } => {
                for p in primitives {
                    shift(p, at);
                }
                if let Some(mask) = mask {
                    *mask = mask.translated(at);
                }
            }
            Prim::Unclip => {}
        }
    }
    for p in &mut list.primitives {
        fn names(p: &mut Prim) {
            match p {
                Prim::Icon { icon, .. } => *icon = format!("harness-rich/{icon}").into(),
                Prim::Image { image, .. } if image.as_ref() == "bboxy-mark" => {
                    *image = "harness-rich/bboxy-mark".into()
                }
                Prim::Group { primitives, .. } => {
                    for p in primitives {
                        names(p)
                    }
                }
                _ => {}
            }
        }
        names(p);
        shift(p, at);
    }
    list
}
/// Compose the shared native Frame with the existing term renderer, preserving rim order.
/// No alternate transcript renderer or PTY parsing is involved.
fn selection_runs(frame: &Frame, rect: Rect) -> Vec<ui::text_selection::Run> {
    fn selectable(node: &mut c::Layout) {
        if let c::LayoutKind::Named(name) = &node.kind
            && (name.starts_with("toolhead/")
                || name.starts_with("more/")
                || name.starts_with("approval/")
                || name.starts_with("codeleft/")
                || name.starts_with("coderight/")
                || name.ends_with("/toggle"))
        {
            node.children.clear();
            return;
        }
        if let c::LayoutKind::Text { selectable, .. } = &mut node.kind {
            *selectable = true;
        }
        for child in &mut node.children {
            selectable(child);
        }
    }
    let mut runs = Vec::new();
    if let Some(layout) = frame
        .layout
        .as_ref()
        .and_then(|layout| bboxy450_harness::frontends::gui::view::find(layout, "transcript"))
    {
        let mut layout = layout.clone();
        selectable(&mut layout);
        bboxy450_harness::frontends::gui::view::translate(&mut layout, rect.x, rect.y);
        ui::text_selection::collect(&layout, rect, &mut runs);
    }
    runs
}

pub fn paints(frame: &Frame, rect: Rect) -> Vec<c::Paint> {
    use bbt_render::chrome::materials as m;
    let mut first = DrawList::default();
    first.clip(rect, [0.; 4]);
    first
        .primitives
        .extend(shift_list(frame.list.clone(), [rect.x, rect.y]).primitives);
    first.unclip();
    let mut result = vec![c::Paint::Draw(first)];
    // Adapted from bboxy450-term src/gpu.rs::rim_material, in reverse, so the
    // shared Frame uses the existing ordered material pass without a renderer fork.
    // https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
    for surface in &frame.rims {
        if let m::Material::Rim(r) = surface.material {
            let mut bounds = surface.rect;
            shift_rect(&mut bounds, [rect.x, rect.y]);
            result.push(c::Paint::Material {
                rect: bounds,
                radii: surface.radii,
                kind: ui::Material::Rim,
                color: r.color,
                blur: None,
                rim: Some(ui::Rim {
                    activity: match r.activity {
                        m::Activity::Idle => ui::GlowActivity::Idle,
                        m::Activity::Active => ui::GlowActivity::Active,
                        m::Activity::Waiting => ui::GlowActivity::Waiting,
                        m::Activity::Errored => ui::GlowActivity::Errored,
                    },
                    inferred_multiplier: 1.,
                    focused: r.focus > 0.,
                    seed: r.phase_ms as u32,
                    tint: Some(r.color.0),
                    depth: Some(r.depth),
                    size: Some(r.size),
                    outer: Some(r.outer),
                    rim_alpha: Some(r.alpha),
                    swell: r.swell,
                    attention: r.attention,
                    ..Default::default()
                }),
                clips: std::iter::once(c::Clip {
                    rect,
                    radii: [0.; 4],
                })
                .chain(surface.clips.iter().map(|clip| {
                    let mut bounds = clip.rect;
                    shift_rect(&mut bounds, [rect.x, rect.y]);
                    c::Clip {
                        rect: bounds,
                        radii: clip.radii,
                    }
                }))
                .collect(),
            });
        }
    }
    let mut over = DrawList::default();
    over.clip(rect, [0.; 4]);
    over.primitives
        .extend(shift_list(frame.over.clone(), [rect.x, rect.y]).primitives);
    over.unclip();
    result.push(c::Paint::Draw(over));
    result
}

fn hit(r: Rect, at: [f32; 2]) -> bool {
    at[0] >= r.x && at[0] < r.right() && at[1] >= r.y && at[1] < r.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft_rect() -> Rect {
        Rect {
            x: 0.,
            y: 0.,
            w: 800.,
            h: 650.,
        }
    }
    fn draft_wake() -> Arc<dyn bbt_rt::Waker> {
        Arc::new(Signal(Arc::new(Notify::new())))
    }
    fn parked_draft(view: HarnessView) -> Parked {
        let bridge = Bridge::new(draft_wake());
        Parked {
            queued: None,
            view,
            retained: bridge.retained(),
            image_root: None,
            image_preparation: None,
            artifacts: None,
            started: Instant::now(),
        }
    }
    async fn saved_draft(draft: &mut Draft) -> HarnessView {
        let received = draft.take().expect("reserved terminal draft receiver");
        let saved = tokio::time::timeout(Duration::from_secs(10), received)
            .await
            .unwrap()
            .unwrap();
        saved.view
    }
    #[tokio::test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the private test macro owns a runtime; production UI draft reservation never blocks"
    )]
    async fn draft_handoff_drains_last_edit_before_reopening_and_isolates_panels() {
        let temp = tempfile::tempdir().unwrap();
        let mut a = Draft::default();
        let mut b = Draft::default();
        let path = temp.path().join("missing.sock");
        let mut expected_a = String::new();
        let mut expected_b = String::new();
        for incarnation in 0..12 {
            for (draft, expected, text) in [
                (&mut a, &mut expected_a, format!("a{incarnation};")),
                (&mut b, &mut expected_b, format!("b{incarnation};")),
            ] {
                let pane = Pane::connect_retained(
                    path.clone(),
                    incarnation + 1,
                    draft_rect(),
                    None,
                    draft_wake(),
                    draft,
                );
                assert!(
                    draft.is_some(),
                    "next receiver must be reserved before connect returns"
                );
                assert!(pane.send(Input::Edit(ui::text_edit::Command::Insert(text.clone()))));
                expected.push_str(&text);
                drop(pane); // Every last edit remains queued at immediate detach/reopen.
            }
        }
        assert_eq!(saved_draft(&mut a).await.composer.view.text, expected_a);
        assert_eq!(saved_draft(&mut b).await.composer.view.text, expected_b);
    }
    #[tokio::test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the private test macro owns a runtime; production UI draft reservation never blocks"
    )]
    async fn draft_handoff_waits_for_predecessor_preserves_full_editor_and_other_panel_progress() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("missing.sock");
        let (release, previous) = tokio::sync::oneshot::channel();
        let mut a = Some(previous);
        let mut b = Draft::default();
        let mut seed = HarnessView::default();
        seed.edit(ui::text_edit::Command::Insert("original".into()));
        seed.edit(ui::text_edit::Command::SelectAll);
        seed.edit(ui::text_edit::Command::Preedit {
            text: "日本".into(),
            caret: Some(1),
        });
        seed.composer.view.priority = 2;
        seed.composer.view.kind = "decision".into();
        for command in [
            ui::text_edit::Command::Commit("日本語".into()),
            ui::text_edit::Command::Insert(" retained".into()),
        ] {
            let pane =
                Pane::connect_retained(path.clone(), 1, draft_rect(), None, draft_wake(), &mut a);
            assert!(pane.send(Input::Edit(command)));
            drop(pane);
        }
        assert!(
            matches!(
                a.as_mut().unwrap().try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ),
            "later restoration ran before its held predecessor completed"
        );
        let independent = Pane::connect_retained(path, 1, draft_rect(), None, draft_wake(), &mut b);
        assert!(independent.send(Input::Edit(ui::text_edit::Command::Insert(
            "other panel".into()
        ))));
        drop(independent);
        assert_eq!(
            saved_draft(&mut b).await.composer.view.text,
            "other panel",
            "a held draft chain blocked a different panel"
        );
        assert!(release.send(parked_draft(seed)).is_ok());
        let mut restored = saved_draft(&mut a).await;
        assert_eq!(restored.composer.view.text, "日本語 retained");
        assert_eq!(restored.composer.view.priority, 2);
        assert_eq!(restored.composer.view.kind, "decision");
        assert!(!restored.composer.composing());
        restored.edit(ui::text_edit::Command::Undo);
        assert_eq!(restored.composer.view.text, "日本語");
        restored.edit(ui::text_edit::Command::Undo);
        assert_eq!(
            restored.composer.view.text, "original",
            "restoring only text lost the predecessor editor/IME/undo state"
        );
    }
    // These controls use reserve_draft and the actual pane worker/edit/drain
    // path. Only their private handoff scheduling/guards differ from production.
    fn off_owner_draft_pane(
        path: PathBuf,
    ) -> (
        Pane,
        tokio::sync::oneshot::Sender<Draft>,
        tokio::sync::oneshot::Receiver<Draft>,
    ) {
        let (schedule, scheduled) = tokio::sync::oneshot::channel::<Draft>();
        let (returned_slot, slot) = tokio::sync::oneshot::channel();
        let pane = Pane::connect_handoff(
            path,
            1,
            draft_rect(),
            None,
            draft_wake(),
            async move {
                let mut draft = scheduled.await.ok()?;
                // Deliberately faulty: reserve only when this worker is scheduled,
                // after callers have already ordered their accepted local inputs.
                let reservation = reserve_draft(&mut draft);
                if returned_slot.send(draft).is_err() {
                    return None;
                }
                Some(reservation)
            },
            None,
        );
        (pane, schedule, slot)
    }
    async fn faulty_draft_guard(path: PathBuf, control: DraftControl) -> (String, u64, bool) {
        let (release, previous) = tokio::sync::oneshot::channel();
        let mut draft = Some(previous);
        let mut reservation = reserve_draft(&mut draft);
        reservation.control = control;
        let pane = Pane::connect_handoff(
            path,
            1,
            draft_rect(),
            None,
            draft_wake(),
            std::future::ready(Some(reservation)),
            None,
        );
        let published = pane.published_inputs.clone();
        assert!(pane.send(Input::Edit(ui::text_edit::Command::Insert(
            " suffix".into()
        ))));
        drop(pane);
        let mut seed = HarnessView::default();
        seed.edit(ui::text_edit::Command::Insert("base".into()));
        // The early-restore mutant must complete while the predecessor remains
        // held; the tail-loss mutant is released only after retirement.
        if control == DraftControl::EarlyRestore {
            let restored = saved_draft(&mut draft).await;
            let discarded = release.send(parked_draft(seed)).is_err();
            (
                restored.composer.view.text.clone(),
                published.load(Ordering::Acquire),
                discarded,
            )
        } else {
            assert!(release.send(parked_draft(seed)).is_ok());
            let restored = saved_draft(&mut draft).await;
            (
                restored.composer.view.text.clone(),
                published.load(Ordering::Acquire),
                false,
            )
        }
    }
    #[tokio::test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the private test macro owns a runtime; production UI draft reservation never blocks"
    )]
    async fn draft_handoff_private_controls_expose_off_owner_reservation_early_restore_and_lost_tail()
     {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("missing.sock");
        let (correct, count, discarded) =
            faulty_draft_guard(path.clone(), DraftControl::Keep).await;
        assert_eq!(
            (correct.as_str(), count, discarded),
            ("base suffix", 1, false)
        );
        let (early, count, discarded) =
            faulty_draft_guard(path.clone(), DraftControl::EarlyRestore).await;
        assert_eq!((early.as_str(), count, discarded), (" suffix", 1, true));
        assert_ne!(
            early, correct,
            "removing predecessor await was not detected"
        );
        let (lost, count, _) =
            faulty_draft_guard(path.clone(), DraftControl::DropAcceptedTail).await;
        assert_eq!((lost.as_str(), count), ("base", 0));
        assert_ne!(
            lost, correct,
            "dropping accepted local tail was not detected"
        );
        let (first, first_schedule, first_slot) = off_owner_draft_pane(path.clone());
        let (second, second_schedule, second_slot) = off_owner_draft_pane(path);
        assert!(first.send(Input::Edit(ui::text_edit::Command::Insert("first;".into()))));
        assert!(second.send(Input::Edit(ui::text_edit::Command::Insert(
            "second;".into()
        ))));
        drop(first);
        drop(second);
        // Force worker execution order opposite to the synchronous UI order.
        // The faulty worker really moves/reserves the same exclusive slot.
        assert!(second_schedule.send(Draft::default()).is_ok());
        let slot = tokio::time::timeout(Duration::from_secs(10), second_slot)
            .await
            .unwrap()
            .unwrap();
        assert!(first_schedule.send(slot).is_ok());
        let mut slot = tokio::time::timeout(Duration::from_secs(10), first_slot)
            .await
            .unwrap()
            .unwrap();
        let reversed = saved_draft(&mut slot).await;
        assert_eq!(reversed.composer.view.text, "second;first;");
        assert_ne!(
            reversed.composer.view.text, "first;second;",
            "moving reservation off the UI owner failed to expose reordered drafts"
        );
    }
    #[test]
    fn queued_attention_preserves_newer_edits_and_refused_drafts() {
        use ui::text_edit::Command::Insert;
        let mut view = HarnessView::default();
        assert!(QueuedDraft::capture(&view, 1).is_err());
        view.edit(Insert("first".into()));
        let draft = QueuedDraft::capture(&view, 1).unwrap();
        draft.complete(&mut view, Err("offline".into()));
        assert_eq!(view.composer.view.text, "first");
        view.edit(Insert(" second".into()));
        draft.complete(&mut view, Ok(()));
        assert_eq!(view.composer.view.text, "first second");
        QueuedDraft::capture(&view, 1)
            .unwrap()
            .complete(&mut view, Ok(()));
        assert!(view.composer.view.text.is_empty());
    }
    #[test]
    fn cancel_requires_complete_ready_nonretired_identity() {
        let identity = Identity {
            session: serde_json::from_str("\"00000000000000000000000001\"").unwrap(),
            epoch: bboxy450_harness::protocol::Epoch(1),
            generation: 1,
        };
        for input in [Input::Cancel, Input::Queue] {
            let request = Request {
                input,
                identity: Some(identity),
            };
            assert!(request.remote_allowed(Some(identity), true, false));
            assert!(!request.remote_allowed(Some(identity), false, false));
            assert!(!request.remote_allowed(Some(identity), true, true));
            assert!(!request.remote_allowed(None, true, false));
            for changed in [
                Identity {
                    session: serde_json::from_str("\"00000000000000000000000002\"").unwrap(),
                    ..identity
                },
                Identity {
                    epoch: bboxy450_harness::protocol::Epoch(2),
                    ..identity
                },
                Identity {
                    generation: 2,
                    ..identity
                },
            ] {
                assert!(!request.remote_allowed(Some(changed), true, false));
            }
        }
    }
}
