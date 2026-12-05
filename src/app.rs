//! The windowed application: one native window whose contents are drawn by
//! the workspace.

use std::{
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalPosition, LogicalSize},
    event::{
        ElementState, Ime, MouseButton as WinitButton, MouseScrollDelta, StartCause, WindowEvent,
    },
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    platform::macos::{OptionAsAlt, WindowAttributesExtMacOS},
    window::{CursorIcon, Window, WindowId},
};

use crate::{
    gpu::{self, Gpu},
    keymap, links, notify,
    session::{Mods, MouseButton},
    state::{Screen, WindowPlace},
    workspace::{KeyOutcome, Launch, Options, Workspace},
};

/// Height of the transparent title bar the content must stay clear of.
const TITLEBAR_POINTS: f32 = 28.0;
/// The window as it first opens, in points.
const FIRST_SIZE: (f64, f64) = (1500.0, 950.0);
/// The file, beside the session list, remembering where the window was.
const WINDOW_FILE: &str = "window.json";
/// A window being dragged or resized is written down this often at most.
const PLACE_SAVE_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug)]
enum UserEvent {
    /// A background thread has output or a hook event for us.
    Wake,
}

struct State {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    workspace: Workspace,
    mods: Mods,
    deadline: Option<Instant>,
    /// The pointer is shown as a pointing hand: it is on a link.
    hand: bool,
    /// The system has been asked for leave to show notifications.
    notifying: bool,
    /// How anything outside the event loop has the app look at what has
    /// come in.
    wake: Arc<dyn Fn() + Send + Sync>,
    /// Where the window is and how large, as last seen while it was an
    /// ordinary window; how it was when it opened, which is no news (a
    /// window opened away from its usual screen must not take that
    /// screen's place in the file unless it is moved); and what the file
    /// already says.
    /// Files dropped on the window and not yet handed on: they arrive one
    /// at a time, and go on together.
    dropped: Vec<std::path::PathBuf>,
    place: Option<WindowPlace>,
    place_opened: Option<WindowPlace>,
    /// The window has been heard from since it opened.
    place_settled: bool,
    place_saved: Option<WindowPlace>,
    place_written: Instant,
}

struct App {
    options: Options,
    launches: Vec<Launch>,
    /// Opened from the Dock rather than in some directory.
    nowhere: bool,
    proxy: EventLoopProxy<UserEvent>,
    wake_pending: Arc<AtomicBool>,
    state: Option<State>,
    error: Option<anyhow::Error>,
}

pub fn run(options: Options, launches: Vec<Launch>, nowhere: bool) -> Result<()> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .context("event loop")?;
    let mut app = App {
        options,
        launches,
        nowhere,
        proxy: event_loop.create_proxy(),
        wake_pending: Arc::new(AtomicBool::new(false)),
        state: None,
        error: None,
    };
    // Sessions on other machines that a previous run could not confirm
    // ended are ended now.
    if let Some(dir) = &app.options.state_dir {
        crate::remote::end_leftover_sessions(
            &app.options.ssh,
            &dir.join(crate::workspace::ENDING_FILE),
        );
    }
    event_loop.run_app(&mut app).context("run event loop")?;
    // Closing sessions on other machines takes a network round trip; give
    // those a moment rather than leaving them for the next launch.
    app.state = None;
    wait_for_endings();
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// At exit, once: sessions being ended on other machines, and programs
/// asked to stop here, get a moment to finish.
fn wait_for_endings() {
    static WAITED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WAITED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        crate::remote::wait_for_endings(std::time::Duration::from_secs(4));
        crate::pty::wait_for_children(std::time::Duration::from_secs(2));
    }
}

fn clipboard_text() -> String {
    // Without a UTF-8 locale (an app started from the Finder has none),
    // pbpaste mangles non-ASCII text.
    match Command::new("/usr/bin/pbpaste")
        .env("LC_CTYPE", "UTF-8")
        .output()
    {
        Ok(out) => String::from_utf8_lossy(&out.stdout).into_owned(),
        Err(e) => {
            log::warn!("could not read clipboard: {e}");
            String::new()
        }
    }
}

/// Do what the system does when a window's title bar is double-clicked:
/// what the user chose under "Double-click a window's title bar to" in
/// System Settings, which is to fill the screen (and to go back, the
/// second time) unless they chose to minimize or to do nothing.
fn title_double_click(window: &Window) {
    // A window that fills the screen already has no title bar to speak of.
    if window.fullscreen().is_some() {
        return;
    }
    let chosen = Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleActionOnDoubleClick"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string());
    match chosen.as_deref() {
        Some("None") => {}
        Some("Minimize") => window.set_minimized(true),
        _ => window.set_maximized(!window.is_maximized()),
    }
}

/// Put text on the system clipboard without holding up the UI.
fn set_clipboard(text: String) {
    std::thread::spawn(move || {
        let child = Command::new("/usr/bin/pbcopy")
            .env("LC_CTYPE", "UTF-8")
            .stdin(Stdio::piped())
            .spawn();
        match child {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = std::io::Write::write_all(&mut stdin, text.as_bytes());
                }
                let _ = child.wait();
            }
            Err(e) => log::warn!("could not write clipboard: {e}"),
        }
    });
}

/// Open a link in the default browser (or mail program), without holding
/// up the UI. The target is on screen because some program put it there,
/// perhaps on another machine: it is checked once more, and handed to
/// `open` as one argument, never through a shell. `-u` has it taken as a
/// URL and nothing else: without it, `open` prefers a file whose path
/// from the current directory spells the same thing.
fn open_link(target: String) {
    if !links::valid_target(&target) {
        log::warn!("not opening a link that is not a web or mail address");
        return;
    }
    std::thread::spawn(move || {
        let child = Command::new("/usr/bin/open")
            .arg("-u")
            .arg(&target)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(e) => log::warn!("could not open a link: {e}"),
        }
    });
}

/// Open a file whose path was clicked in a terminal, off the UI thread:
/// in the editor that is set, or the system's (see
/// [`links::open_command`], which never has a file run).
fn open_file(file: links::FileTarget, editor: Option<String>) {
    std::thread::spawn(move || {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
        let Some((file, is_dir)) = file.real() else {
            return;
        };
        let run = |command: &[String]| {
            Command::new(&command[0])
                .args(&command[1..])
                .current_dir("/")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
        };
        let Some(command) = links::open_command(&file, is_dir, editor.as_deref(), &shell) else {
            return;
        };
        let done = run(&command);
        if done.as_ref().is_ok_and(std::process::ExitStatus::success) {
            return;
        }
        log::warn!("could not open a file with {:?}: {done:?}", command[0]);
        // The editor that is set could not be run (not installed, or its
        // name mistyped): the file is opened all the same, in the
        // system's own.
        if command[0] != "/usr/bin/open"
            && !is_dir
            && let Some(command) = links::text_editor_command(&file)
        {
            let _ = run(&command);
        }
    });
}

impl App {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<State> {
        let attributes = Window::default_attributes()
            // Told apart in the Dock and the window list.
            .with_title(if cfg!(debug_assertions) {
                "HexCode (dev)"
            } else {
                "HexCode"
            })
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_option_as_alt(if self.options.option_as_alt {
                OptionAsAlt::Both
            } else {
                OptionAsAlt::None
            });
        // It opens where it was left and as large, if that still makes
        // sense on the screens there are.
        let remembered = self.window_file().and_then(|file| WindowPlace::load(&file));
        let place = remembered.map(|place| place.fitted(&screens(event_loop)));
        let (width, height) = place.map_or(FIRST_SIZE, |p| (p.width, p.height));
        let attributes = attributes.with_inner_size(LogicalSize::new(width, height));
        let attributes = match place.and_then(|p| p.at) {
            Some((x, y)) => attributes.with_position(LogicalPosition::new(x, y)),
            None => attributes,
        };
        // One that filled its screen does again, with the ordinary window
        // above to go back to.
        let zoomed = place.is_some_and(|p| p.zoomed);
        let attributes = attributes.with_maximized(zoomed);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("create window")?,
        );
        window.set_ime_allowed(true);

        let instance = gpu::instance();
        let surface = instance
            .create_surface(window.clone())
            .context("create surface")?;
        let gpu = Gpu::new(&instance, Some(&surface))?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&gpu.adapter);
        // A non-sRGB format: colours are already sRGB-encoded and must reach
        // the screen untouched.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Bgra8Unorm)
            .or_else(|| caps.formats.iter().copied().find(|f| !f.is_srgb()))
            .ok_or_else(|| anyhow!("no suitable surface format"))?;
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow!("surface is not supported by the adapter"))?;
        config.format = format;
        config.color_space = wgpu::SurfaceColorSpace::Srgb;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        surface.configure(&gpu.device, &config);

        let scale = window.scale_factor() as f32;
        let waker = self.waker();
        let mut workspace = Workspace::new(
            gpu,
            format,
            (config.width, config.height),
            scale,
            (TITLEBAR_POINTS * scale).round(),
            waker.clone(),
            self.options.clone(),
        )?;
        workspace.start(std::mem::take(&mut self.launches), self.nowhere)?;
        // Opened behind another app, it is told of no focus to lose.
        workspace.set_window_focused(window.has_focus());

        // A second copy of the app reads the same place: it opens a little
        // down and to the right, not exactly over the first.
        if !workspace.remembers()
            && place.is_some_and(|p| p.at.is_some() && !p.zoomed)
            && let Ok(at) = window.outer_position()
        {
            let step = (f64::from(TITLEBAR_POINTS) * window.scale_factor()).round() as i32;
            window.set_outer_position(winit::dpi::PhysicalPosition::new(at.x + step, at.y + step));
        }
        // The ordinary window as it opened: read from the window itself,
        // or, of one that fills its screen, what was asked for.
        let opened = if window.is_maximized() {
            place.map(|p| WindowPlace { zoomed: true, ..p })
        } else {
            place_of(&window)
        };

        Ok(State {
            window,
            surface,
            config,
            workspace,
            mods: Mods::empty(),
            deadline: None,
            hand: false,
            notifying: false,
            wake: waker,
            dropped: Vec::new(),
            place: opened,
            place_opened: opened,
            place_settled: false,
            place_saved: remembered,
            place_written: Instant::now(),
        })
    }

    fn window_file(&self) -> Option<std::path::PathBuf> {
        Some(self.options.state_dir.as_ref()?.join(WINDOW_FILE))
    }

    /// Something to call, from any thread, to have the app look at what
    /// has come in.
    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let proxy = self.proxy.clone();
        let pending = self.wake_pending.clone();
        Arc::new(move || {
            if !pending.swap(true, Ordering::SeqCst) {
                let _ = proxy.send_event(UserEvent::Wake);
            }
        })
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        self.error = Some(error);
        event_loop.exit();
    }
}

/// Where the pointer is in a window, in its pixels, asked of the system
/// directly: no word of the pointer comes while something is being
/// dragged over the window, so what was last heard is where the drag
/// began. None if the system will not say.
fn pointer_in(window: &Window) -> Option<(f32, f32)> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Point {
        x: f64,
        y: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *const c_void) -> Point;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }
    // SAFETY: an event made from no source is a plain record of the
    // present state of things; it is read once and given back.
    let on_screens = unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let at = CGEventGetLocation(event);
        CFRelease(event);
        at
    };
    // Both are in points from the top left of the main screen.
    let scale = window.scale_factor();
    let corner = window.inner_position().ok()?.to_logical::<f64>(scale);
    Some((
        ((on_screens.x - corner.x) * scale) as f32,
        ((on_screens.y - corner.y) * scale) as f32,
    ))
}

/// A screen, in points.
fn screen_of(monitor: winit::monitor::MonitorHandle) -> Screen {
    let scale = monitor.scale_factor();
    let at = monitor.position().to_logical::<f64>(scale);
    let size = monitor.size().to_logical::<f64>(scale);
    Screen {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
    }
}

/// The screens there are, in points.
fn screens(event_loop: &ActiveEventLoop) -> Vec<Screen> {
    // The main one first: a window with no screen to go back to is sized
    // for that one.
    let main = event_loop.primary_monitor();
    let others = event_loop
        .available_monitors()
        .filter(|monitor| Some(monitor) != main.as_ref());
    main.clone()
        .into_iter()
        .chain(others)
        .map(screen_of)
        .collect()
}

/// Where a window is, how large, and on which screen, in points.
fn place_of(window: &Window) -> Option<WindowPlace> {
    let scale = window.scale_factor();
    let size = window.inner_size().to_logical::<f64>(scale);
    if size.width < 1.0 || size.height < 1.0 {
        return None;
    }
    // (The content fills the whole window, title bar and all, so its
    // corner is the window's.)
    let at = window.inner_position().ok().map(|at| {
        let at = at.to_logical::<f64>(scale);
        (at.x, at.y)
    });
    Some(WindowPlace {
        width: size.width,
        height: size.height,
        at,
        screen: window.current_monitor().map(screen_of),
        zoomed: false,
    })
}

impl State {
    /// Note where the window is and how large. It is the ordinary window
    /// that is gone back to: nothing is noted in full screen, and of a
    /// window made to fill its screen (zoomed) only that it was.
    fn note_place(&mut self) {
        if self.window.fullscreen().is_some() {
            return;
        }
        if self.window.is_maximized() {
            if let Some(place) = &mut self.place {
                place.zoomed = true;
            }
        } else if let Some(place) = place_of(&self.window) {
            self.place = Some(place);
        }
        if !self.place_settled {
            // The first word from a new window is of its opening, once
            // the system has had its say about where it may be.
            self.place_settled = true;
            self.place_opened = self.place;
        } else if self.place != self.place_opened {
            // Moved: going back to where it opened is news from now on.
            self.place_opened = None;
        }
    }

    /// Write the window's place down if it has changed: at most once a
    /// second while it is being dragged about, and at once when `now`.
    /// Only the copy of the app that remembers the sessions does.
    fn keep_place(&mut self, file: Option<&std::path::Path>, now: bool) {
        let (Some(place), Some(file)) = (self.place, file) else {
            return;
        };
        if self.place_saved == Some(place)
            || self.place_opened == Some(place)
            || !self.workspace.remembers()
            || (!now && self.place_written.elapsed() < PLACE_SAVE_EVERY)
        {
            return;
        }
        self.place_written = Instant::now();
        match place.save(file) {
            Ok(()) => self.place_saved = Some(place),
            Err(e) => log::warn!("could not save the window's place: {e:#}"),
        }
    }

    /// Tell the system of sessions that have begun to wait while the app
    /// is not in front, and go to one whose notification was clicked.
    fn tell(&mut self) {
        // Leave to notify is asked for when the app opens, or when the
        // user turns this on: not at the first notification, which comes
        // while they are looking at something else.
        if self.workspace.notifies() && !self.notifying {
            self.notifying = true;
            let wake = self.wake.clone();
            notify::mac::start(move || wake());
        }
        if let Some(session) = notify::mac::take_clicked() {
            // (The click itself brings the app to the front; a window put
            // away in the Dock is brought back out.)
            if self.window.is_minimized() == Some(true) {
                self.window.set_minimized(false);
            }
            self.window.focus_window();
            self.workspace.activate(session);
            self.window.request_redraw();
        }
        if let Some(orders) = self.workspace.take_notices() {
            notify::mac::carry_out(&orders);
        }
        // A window that cannot be seen is not drawn, so nothing comes
        // back to what only time brings about: the app is woken for it.
        if let Some(at) = self.workspace.notices_due() {
            let at = at.max(Instant::now() + Duration::from_secs(1));
            self.deadline = Some(self.deadline.map_or(at, |deadline| deadline.min(at)));
        }
    }

    fn resize(&mut self) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface
            .configure(&self.workspace.gpu().device, &self.config);
        let scale = self.window.scale_factor() as f32;
        self.workspace.set_viewport(
            (size.width, size.height),
            scale,
            (TITLEBAR_POINTS * scale).round(),
        )?;
        self.window.request_redraw();
        Ok(())
    }

    fn redraw(&mut self) -> Result<()> {
        use wgpu::CurrentSurfaceTexture as T;
        let frame = match self.surface.get_current_texture() {
            T::Success(frame) | T::Suboptimal(frame) => frame,
            T::Outdated | T::Lost => {
                self.surface
                    .configure(&self.workspace.gpu().device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            // Not visible right now; try again when something changes.
            T::Timeout | T::Occluded => return Ok(()),
            T::Validation => return Err(anyhow!("surface validation error")),
        };
        let view = frame.texture.create_view(&Default::default());
        let info = self.workspace.render(&view)?;
        self.workspace.gpu().queue.present(frame);
        // The Dock icon wears a hat while it snows, as the frame found.
        crate::dock::wear(self.workspace.dock_hat());
        self.deadline = info.deadline;
        if info.animating {
            self.window.request_redraw();
        }
        Ok(())
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match self.create(event_loop) {
            Ok(mut state) => {
                state.window.request_redraw();
                // Whatever an earlier run left up (it was killed, say) is
                // of sessions nobody can go to: it goes, and with it the
                // count on the Dock icon. And clicks are listened for from
                // the start.
                let all = state.workspace.remembers();
                state.workspace.forget_notices(all);
                state.tell();
                self.state = Some(state);
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. })
            && let Some(state) = &mut self.state
        {
            state.deadline = None;
            state.window.request_redraw();
            // (A window that cannot be seen is not drawn: what the wait
            // was for is looked at here as well.)
            state.tell();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let UserEvent::Wake = event;
        self.wake_pending.store(false, Ordering::SeqCst);
        let Some(state) = &mut self.state else { return };
        if state.workspace.pump() {
            state.window.request_redraw();
        }
        if let Some(text) = state.workspace.take_clipboard() {
            set_clipboard(text);
        }
        state.tell();
        // An update that is ready goes in, and the new copy takes over.
        if state.workspace.update_due() && state.workspace.apply_update() {
            event_loop.exit();
            return;
        }
        if state.workspace.finished() {
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let file = self.window_file();
        let Some(state) = &mut self.state else { return };
        let mut result = Ok(());
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                result = state.resize();
                state.note_place();
            }
            WindowEvent::Moved(_) => state.note_place(),
            // Each file of a drop comes by itself; they are handed on
            // together once the last has come (see `about_to_wait`).
            WindowEvent::DroppedFile(path) => state.dropped.push(path),
            WindowEvent::RedrawRequested => result = state.redraw(),
            // Frames are skipped while the window is covered; catch up when
            // it shows again.
            WindowEvent::Occluded(covered) => {
                state.workspace.set_window_visible(!covered);
                if !covered {
                    state.window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                state.workspace.set_window_focused(focused);
                state.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                state.mods = keymap::mods(modifiers.state());
                state.workspace.set_mods(state.mods);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let input = keymap::key_input(&event, state.mods);
                match state.workspace.key(&input) {
                    KeyOutcome::Quit => event_loop.exit(),
                    KeyOutcome::Paste => state.workspace.paste(&clipboard_text()),
                    KeyOutcome::Handled => {}
                }
                state.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                state.workspace.text(&text);
                state.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if state
                    .workspace
                    .mouse_move(position.x as f32, position.y as f32)
                {
                    state.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                state.workspace.mouse_left();
                state.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: pressed,
                button,
                ..
            } => {
                let button = match button {
                    WinitButton::Left => Some(MouseButton::Left),
                    WinitButton::Right => Some(MouseButton::Right),
                    WinitButton::Middle => Some(MouseButton::Middle),
                    _ => None,
                };
                if let Some(button) = button {
                    state
                        .workspace
                        .mouse_button(button, pressed == ElementState::Pressed);
                    state.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // Positive wheel motion moves the content down, i.e. the
                // view towards earlier lines. A trackpad says how far in
                // pixels, a wheel in notches; the workspace sends either
                // to what the pointer is over: a terminal, or the stack.
                match delta {
                    MouseScrollDelta::LineDelta(_, y) => state.workspace.wheel(-y),
                    MouseScrollDelta::PixelDelta(p) => state.workspace.scroll(-p.y as f32),
                }
                state.window.request_redraw();
            }
            _ => {}
        }
        if let Some(state) = &mut self.state {
            state.keep_place(file.as_deref(), false);
            if state.workspace.finished() {
                event_loop.exit();
            }
            if let Some(text) = state.workspace.take_clipboard() {
                set_clipboard(text);
            }
            state.tell();
            if state.workspace.update_due() && state.workspace.apply_update() {
                event_loop.exit();
            }
            if state.workspace.take_title_double_click() {
                title_double_click(&state.window);
            }
            for target in state.workspace.take_links() {
                open_link(target);
            }
            let (files, editor) = state.workspace.take_files();
            for file in files {
                open_file(file, editor.clone());
            }
            // On a link the pointer is a pointing hand, and on a present
            // that can be opened.
            let hand = state.workspace.over_link() || state.workspace.over_present();
            if hand != state.hand {
                state.hand = hand;
                state.window.set_cursor(if hand {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                });
            }
            if let Some(path) = state.workspace.take_open_request() {
                // Open in the user's default text editor.
                if let Err(e) = Command::new("/usr/bin/open").arg("-t").arg(&path).spawn() {
                    log::warn!("could not open {}: {e}", path.display());
                }
            }
        }
        if let Err(e) = result {
            self.fail(event_loop, e);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // Sessions on other machines carry on, to be rejoined next time;
        // the rest end with the workspace, which also removes the hook
        // socket and settings files.
        let file = self.window_file();
        if let Some(state) = &mut self.state {
            state.keep_place(file.as_deref(), true);
            state.workspace.shutdown();
            // No count is left on the Dock icon of an app that is not
            // running, nor notices of sessions it no longer shows.
            state.workspace.forget_notices(false);
            state.tell();
        }
        self.state = None;
        // Quitting from the menu or the Dock ends the process without
        // going back to `run`: sessions being ended on other machines get
        // their moment here.
        wait_for_endings();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(state) = &mut self.state
            && !state.dropped.is_empty()
        {
            let paths = std::mem::take(&mut state.dropped);
            let at = pointer_in(&state.window);
            state.workspace.drop_files(at, paths);
            state.window.request_redraw();
        }
        let deadline = self.state.as_ref().and_then(|s| s.deadline);
        event_loop.set_control_flow(match deadline {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}
