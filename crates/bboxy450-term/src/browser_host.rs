// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! One CEF context per swarm, one offscreen browser per tab. The only DevTools transport is its inherited pipes.
use crate::browser_surface::Publisher;
use bboxy450_cef::{
    cdp::Request,
    defaults::Defaults,
    engine::{self, cef},
};
use bbt_mux::Ulid;
use bbt_proto::gui::BrowserInput;
use cef::{application_mac::*, *};
use objc2::{ClassType, MainThreadMarker, define_class, msg_send, runtime::Bool};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent};
use objc2_io_surface::IOSurfaceRef;
use std::{
    cell::{Cell, RefCell},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    ptr::{self, NonNull},
    rc::Rc,
    sync::mpsc::{self, SyncSender},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

define_class!(
    // This process owns the only NSApplication instance and creates it on the main thread.
    #[unsafe(super(NSApplication))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "BBoxyBrowserApplication"]
    struct BrowserApplication;

    unsafe impl CrAppProtocol for BrowserApplication {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn is_handling_send_event(&self) -> Bool {
            SENDING_EVENT.get()
        }
    }

    unsafe impl CrAppControlProtocol for BrowserApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn set_handling_send_event(&self, value: Bool) {
            SENDING_EVENT.set(value);
        }
    }

    unsafe impl CefAppProtocol for BrowserApplication {}

    impl BrowserApplication {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let previous = SENDING_EVENT.replace(Bool::YES);
            // Cocoa dispatches the event before we restore Chromium's nesting flag.
            unsafe { let _: () = msg_send![super(self), sendEvent: event]; }
            SENDING_EVENT.set(previous);
        }
    }
);

const VIEWPORT: Rect = Rect {
    x: 0,
    y: 0,
    width: 1024,
    height: 768,
};

wrap_render_handler! {
    struct Offscreen { view: Rc<RefCell<View>>, }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = self.view.borrow().rect.clone();
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> i32 {
            let Some(info) = info else { return 0 };
            { let view = &self.view;
                let view = view.borrow();
                info.device_scale_factor = view.scale;
                info.depth = 24;
                info.depth_per_component = 8;
                info.rect = view.rect.clone();
                info.available_rect = view.rect.clone();
            }
            1
        }

        fn on_accelerated_paint(
            &self, _browser: Option<&mut Browser>, kind: PaintElementType,
            _dirty: Option<&[Rect]>, info: Option<&AcceleratedPaintInfo>,
        ) {
            if kind != PaintElementType::VIEW {
                return;
            }
            let Some(info) = info else { return };
            let bgra = info.format == ColorType::BGRA_8888;
            if !bgra && info.format != ColorType::RGBA_8888 {
                return;
            }
            let Some(surface) = NonNull::new(info.shared_texture_io_surface.cast::<IOSurfaceRef>()) else { return };
            let stream = self.view.borrow().publisher.clone();
            // SAFETY: CEF keeps the IOSurface alive for this callback. The
            // publisher completes the GPU copy before we return it to CEF.
            let surface = unsafe { surface.as_ref() };
            if let Some(stream) = stream && !stream.paint(surface, bgra) {
                self.view.borrow_mut().publisher = None;
            }
        }
    }
}

wrap_life_span_handler! {
    struct Lifetime { tab: Ulid, }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _id: i32, _url: Option<&CefString>, _name: Option<&CefString>,
            _disposition: WindowOpenDisposition, _gesture: i32, _features: Option<&PopupFeatures>,
            _window: Option<&mut WindowInfo>, _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>, _extra: Option<&mut Option<DictionaryValue>>,
            _no_js: Option<&mut i32>,
        ) -> i32 {
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            TABS.with(|tabs| {
                tabs.borrow_mut().remove(&self.tab);
                if tabs.borrow().is_empty() && STOPPING.get() { quit_message_loop(); }
            });
        }
    }
}

wrap_jsdialog_handler! {
    struct NoDialogs;

    impl JsdialogHandler {
        fn on_jsdialog(
            &self, _browser: Option<&mut Browser>, _origin: Option<&CefString>,
            _kind: JsdialogType, _message: Option<&CefString>, _default: Option<&CefString>,
            _callback: Option<&mut JsdialogCallback>, suppress: Option<&mut i32>,
        ) -> i32 {
            if let Some(suppress) = suppress {
                *suppress = 1;
            }
            0
        }

        fn on_before_unload_dialog(
            &self, _browser: Option<&mut Browser>, _message: Option<&CefString>,
            _reload: i32, callback: Option<&mut JsdialogCallback>,
        ) -> i32 {
            if let Some(callback) = callback {
                callback.cont(1, None);
            }
            1
        }
    }
}

wrap_display_handler! {
    struct Address {
        output: SyncSender<Vec<u8>>,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if let Some(url) = url
                && frame.is_some_and(|frame| frame.is_main() != 0)
            {
                let url = url.to_string();
                if url.len() <= 32 * 1024 {
                    let notice = serde_json::json!({"method":"BBoxy.address","params":{"url":url}});
                    let _ = self.output.try_send(notice.to_string().into_bytes());
                }
            }
        }
    }
}

wrap_client! {
    struct OffscreenClient {
        tab: Ulid,
        view: Rc<RefCell<View>>,
        output: SyncSender<Vec<u8>>,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Address::new(self.output.clone()))
        }

        fn render_handler(&self) -> Option<RenderHandler> {
            Some(Offscreen::new(self.view.clone()))
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(NoDialogs::new())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(Lifetime::new(self.tab))
        }
    }
}

struct View {
    rect: Rect,
    scale: f32,
    ticket: Ulid,
    publisher: Option<Rc<Publisher>>,
}

#[derive(Clone)]
enum PipeInput {
    Open,
    Close,
    Stop,
    DevTools(Request),
    Pane(BrowserInput),
}

struct Tab {
    host: BrowserHost,
    view: Rc<RefCell<View>>,
    output: SyncSender<Vec<u8>>,
    _registration: Box<dyn std::any::Any>,
}
thread_local! {
    static TABS: RefCell<std::collections::BTreeMap<Ulid,Tab>> = const { RefCell::new(std::collections::BTreeMap::new()) };
    static STOPPING: Cell<bool> = const { Cell::new(false) };
    static SENDING_EVENT: Cell<Bool> = const { Cell::new(Bool::NO) };
}

wrap_task! {
    struct PipeMessage {
        tab: Ulid,
        request: PipeInput,
    }

    impl Task {
        fn execute(&self) {
            let id=self.tab;
            match self.request {
                PipeInput::Open => {
                    if let Ok(tab)=open_tab(id) { TABS.with(|tabs| tabs.borrow_mut().insert(id,tab)); }
                    else { println!("{id} closed"); }
                    return
                }
                PipeInput::Stop => {
                    STOPPING.set(true);
                    let hosts=TABS.with(|tabs|tabs.borrow().values().map(|tab|tab.host.clone()).collect::<Vec<_>>());
                    if hosts.is_empty(){quit_message_loop();}
                    for host in hosts {host.close_browser(1);}
                    return
                }
                _=>{}
            }
            let Some((host,view,output))=TABS.with(|tabs|tabs.borrow().get(&id).map(|t|(t.host.clone(),t.view.clone(),t.output.clone()))) else {return};
            match &self.request {
                PipeInput::Close => host.close_browser(1),
                PipeInput::Pane(input) => pane_input(&host, &view, input),
                PipeInput::DevTools(request) if !engine::send(&host, request) => {
                    let error = serde_json::json!({
                        "id":request.id,"error":{"code":-32000,"message":"CEF refused CDP request"}
                    });
                    let _ = output.send(error.to_string().into_bytes());
                }
                _ => {}
            }
        }
    }
}

fn pane_input(host: &BrowserHost, view: &RefCell<View>, input: &BrowserInput) {
    match input {
        BrowserInput::View {
            stream: (name, ticket),
            width,
            height,
            scale,
        } => {
            let changed = (|| {
                let mut view = view.borrow_mut();
                let changed = view.scale != *scale;
                view.rect.width = *width as i32;
                view.rect.height = *height as i32;
                view.scale = *scale;
                view.ticket = *ticket;
                view.publisher = Publisher::connect(name, *ticket).map(Rc::new);
                changed
            })();
            if changed {
                host.notify_screen_info_changed();
            }
            host.was_resized();
            host.invalidate(PaintElementType::VIEW);
        }
        BrowserInput::Hide { ticket } => {
            let hidden = (|| {
                let mut view = view.borrow_mut();
                if view.ticket != *ticket {
                    return false;
                }
                view.publisher = None;
                view.ticket = Ulid::nil();
                true
            })();
            if hidden {
                host.send_capture_lost_event();
                host.set_focus(0);
            }
        }
        BrowserInput::Move {
            x,
            y,
            modifiers,
            leave,
        } => {
            host.send_mouse_move_event(
                Some(&MouseEvent {
                    x: *x,
                    y: *y,
                    modifiers: *modifiers,
                }),
                i32::from(*leave),
            );
        }
        BrowserInput::Click {
            x,
            y,
            modifiers,
            button,
            down,
            count,
        } => {
            let button = match button {
                0 => MouseButtonType::LEFT,
                1 => MouseButtonType::MIDDLE,
                _ => MouseButtonType::RIGHT,
            };
            host.send_mouse_click_event(
                Some(&MouseEvent {
                    x: *x,
                    y: *y,
                    modifiers: *modifiers,
                }),
                button,
                i32::from(!down),
                i32::from(*count),
            );
        }
        BrowserInput::Wheel {
            x,
            y,
            modifiers,
            dx,
            dy,
        } => {
            host.send_mouse_wheel_event(
                Some(&MouseEvent {
                    x: *x,
                    y: *y,
                    modifiers: *modifiers,
                }),
                *dx,
                *dy,
            );
        }
        BrowserInput::Focus { focused } => host.set_focus(i32::from(*focused)),
        BrowserInput::Key {
            down,
            modifiers,
            native,
            character,
            unmodified,
        } => {
            let mut event = KeyEvent {
                type_: if *down {
                    KeyEventType::KEYDOWN
                } else {
                    KeyEventType::KEYUP
                },
                native_key_code: *native as i32,
                character: *character,
                unmodified_character: *unmodified,
                modifiers: *modifiers,
                ..Default::default()
            };
            host.send_key_event(Some(&event));
            // CEF's macOS key-down carries key metadata. Insert printable
            // keystrokes as character events; IME commits use their own API.
            if *down
                && modifiers & ((1 << 2) | (1 << 7)) == 0
                && char::from_u32(u32::from(*character))
                    .is_some_and(|c| !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&c))
            {
                event.type_ = KeyEventType::CHAR;
                host.send_key_event(Some(&event));
            }
        }
        BrowserInput::Text { text } => {
            // The CEF callback requires a range pointer. Chromium's
            // invalid range sentinel commits at the current selection.
            let range = cef::Range {
                from: u32::MAX,
                to: u32::MAX,
            };
            host.ime_commit_text(Some(&CefString::from(text.as_str())), Some(&range), 0);
        }
        BrowserInput::Navigate { url } => {
            if let Some(frame) = host.browser().and_then(|browser| browser.main_frame()) {
                frame.load_url(Some(&CefString::from(url.as_str())));
            }
        }
        BrowserInput::Back => {
            if let Some(browser) = host.browser() {
                browser.go_back();
            }
        }
        BrowserInput::Forward => {
            if let Some(browser) = host.browser() {
                browser.go_forward();
            }
        }
        BrowserInput::Reload => {
            if let Some(browser) = host.browser() {
                browser.reload();
            }
        }
        BrowserInput::Copy | BrowserInput::Paste => {
            if let Some(frame) = host.browser().and_then(|browser| browser.focused_frame()) {
                if matches!(input, BrowserInput::Copy) {
                    frame.copy();
                } else {
                    frame.paste();
                }
            }
        }
    }
}

pub(super) fn entry() -> Option<Result<()>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some("browser-host".as_ref()) {
        return Some(match (args.next(), args.next()) {
            (Some(root), None) => run(&PathBuf::from(root)),
            _ => Err("usage: bboxy450-singularity browser-host PRIVATE_PROFILE_ROOT".into()),
        });
    }
    let executable = std::env::current_exe().ok()?;
    if executable
        .file_name()?
        .to_str()?
        .starts_with("bboxy450-singularity Helper")
        && executable
            .parent()?
            .ancestors()
            .nth(3)?
            .ends_with("Contents/Frameworks")
    {
        return Some(helper(&executable));
    }
    None
}

fn helper(executable: &Path) -> Result<()> {
    let args = cef::args::Args::new();
    let mut sandbox = cef::sandbox::Sandbox::new();
    sandbox.initialize(args.as_main_args());
    let loader = cef::library_loader::LibraryLoader::new(executable, true);
    if !loader.load() {
        return Err("could not load bundled Chromium in helper".into());
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut engine::app()),
        ptr::null_mut(),
    );
    std::process::exit(if code < 0 { 1 } else { code });
}

fn run(root: &Path) -> Result<()> {
    if !root.is_absolute() || !root.is_dir() {
        return Err("browser-host requires an existing absolute private profile root".into());
    }
    let executable = std::env::current_exe()?;
    let framework = executable
        .parent()
        .ok_or("browser executable has no parent")?
        .join("../Frameworks/Chromium Embedded Framework.framework/Chromium Embedded Framework");
    if !framework.is_file() {
        return Err("browser-host requires the bundled Chromium framework".into());
    }
    let loader = cef::library_loader::LibraryLoader::new(&executable, false);
    if !loader.load() {
        return Err("could not load bundled Chromium".into());
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let _main = MainThreadMarker::new().ok_or("CEF requires the main thread")?;
    // Like NSApplication::sharedApplication, with our required CefAppProtocol subclass.
    let app: objc2::rc::Retained<NSApplication> =
        unsafe { msg_send![BrowserApplication::class(), sharedApplication] };
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);

    let args = cef::args::Args::new();
    let mut application = engine::app();
    let mut settings = engine::settings(&Defaults::new(root));
    settings.persist_session_cookies = 1;
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut application),
        ptr::null_mut(),
    ) == 0
    {
        return Err(format!("CEF initialization failed ({})", get_exit_code()).into());
    }
    let result = serve();
    shutdown();
    result
}

fn open_tab(id: Ulid) -> Result<Tab> {
    let mut window = WindowInfo::default().set_as_windowless(ptr::null_mut());
    window.shared_texture_enabled = 1;
    let (send, receive) = mpsc::sync_channel::<Vec<u8>>(32);
    let view = Rc::new(RefCell::new(View {
        rect: VIEWPORT,
        scale: 1.0,
        ticket: Ulid::nil(),
        publisher: None,
    }));
    let mut client = OffscreenClient::new(id, view.clone(), send.clone());
    let browser = browser_host_create_browser_sync(
        Some(&window),
        Some(&mut client),
        Some(&CefString::from("about:blank")),
        Some(&BrowserSettings {
            windowless_frame_rate: 30,
            ..Default::default()
        }),
        None,
        None,
    )
    .ok_or("CEF could not create the offscreen browser")?;
    let host = browser.host().ok_or("CEF browser has no host")?;
    let registration =
        host.add_dev_tools_message_observer(Some(&mut engine::observer(send.clone())));

    drop(browser);

    std::thread::spawn(move || -> io::Result<()> {
        let mut out = io::stdout();
        writeln!(out, r#"{id} {{"method":"BBoxy.browserReady"}}"#)?;
        out.flush()?;
        while let Ok(line) = receive.recv() {
            let mut out = out.lock();
            write!(out, "{id} ")?;
            out.write_all(&line)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
        Ok(())
    });

    Ok(Tab {
        host,
        view,
        output: send,
        _registration: Box::new(registration),
    })
}

fn serve() -> Result<()> {
    std::thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        loop {
            let mut line = Vec::new();
            // The seat MCP argument limit is 64 KiB. Leave room for our CDP envelope.
            let mut limited = io::Read::take(&mut stdin, 128 * 1024 + 28);
            if !limited.read_until(b'\n', &mut line).is_ok_and(|n| n > 0)
                || line.pop() != Some(b'\n')
            {
                break;
            }
            let Some((tag, data)) = line.split_at_checked(27) else {
                break;
            };
            let Some(id) = std::str::from_utf8(&tag[..26])
                .ok()
                .and_then(|s| s.parse::<Ulid>().ok())
            else {
                break;
            };
            let input = match data {
                b"open" => PipeInput::Open,
                b"close" => PipeInput::Close,
                _ => {
                    let line = data.to_vec();
                    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&line) else {
                        break;
                    };
                    if let Some(id) = value["id"].as_u64() {
                        PipeInput::DevTools(Request { id, bytes: line })
                    } else if let Some(pane) = value.get("pane") {
                        let Ok(input) = serde_json::from_value::<BrowserInput>(pane.clone()) else {
                            break;
                        };
                        if input.validate().is_err() {
                            break;
                        }
                        PipeInput::Pane(input)
                    } else {
                        break;
                    }
                }
            };
            if post_task(ThreadId::UI, Some(&mut PipeMessage::new(id, input))) == 0 {
                return;
            }
        }
        post_task(
            ThreadId::UI,
            Some(&mut PipeMessage::new(Ulid::nil(), PipeInput::Stop)),
        );
    });

    run_message_loop();
    Ok(())
}
