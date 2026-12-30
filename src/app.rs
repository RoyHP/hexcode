//! The windowed application: one native window whose contents are drawn by
//! the workspace, and a small one more for each session popped out of it
//! (see `popout`). Every window is drawn by the same workspace on the same
//! GPU device; events are told apart by the window they name.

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
        ElementState, Ime, MouseButton as WinitButton, MouseScrollDelta, StartCause, TouchPhase,
        WindowEvent,
    },
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    platform::macos::{ActiveEventLoopExtMacOS, OptionAsAlt, WindowAttributesExtMacOS},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{CursorIcon, Window, WindowId},
};

use crate::{
    about::window::{About, Act},
    clipboard, colour_panel,
    compose::{self, Tell},
    gpu::{self, Gpu},
    keymap, links, menu, notify,
    pictures::film::sound::Speaker,
    popout::{self, Closing, Order, Win},
    power,
    session::{Mods, MouseButton, SessionId},
    state::{Screen, WindowPlace},
    system_text,
    workspace::{KeyOutcome, Launch, Options, Phase, Workspace},
};

/// Height of the transparent title bar the content must stay clear of.
const TITLEBAR_POINTS: f32 = 28.0;
/// The window as it first opens, in points.
const FIRST_SIZE: (f64, f64) = (1500.0, 950.0);
/// The file, beside the session list, remembering where the window was.
const WINDOW_FILE: &str = "window.json";
/// And the one remembering where Adjutant's was.
const ADJUTANT_FILE: &str = "adjutant-window.json";
/// A window being dragged or resized is written down this often at most.
const PLACE_SAVE_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug)]
enum UserEvent {
    /// A background thread has output or a hook event for us.
    Wake,
    /// Settings… was chosen from the app's menu (see `menu`).
    Settings,
    /// About was chosen there.
    About,
    /// The system's colour panel moved or closed (see `colour_panel`).
    ColourPanel(colour_panel::News),
    /// The system put text into a window without a key: dictation, an
    /// emoji chosen (see `system_text`).
    Inserted,
    /// Start Dictation… was chosen from the Edit menu: the app's own
    /// (see `dictation`).
    Dictate,
}

/// The window of a session that was popped out of the main one, and
/// what is kept for it.
struct PopWindow {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    mods: Mods,
    /// When it is next to be drawn if nothing happens before.
    deadline: Option<Instant>,
    /// How long it last waited to try a frame again that found no
    /// surface to draw on, while that goes on (see `try_again`).
    retry: Option<Duration>,
    /// The pointer in it is shown as a pointing hand.
    hand: bool,
    /// Files dropped on it and not yet handed on.
    dropped: Vec<std::path::PathBuf>,
    /// What the system calls it: its session's title, as last given.
    title: String,
    /// It fills its screen, where it has no title bar and no buttons of
    /// its own over the content.
    full: bool,
    /// Where the system was last told its windows for typing go here.
    typing: Typing,
}

/// A window's frame found no surface to draw on: it is tried again after
/// a wait (`popout::retry_frame`), or sooner if the window is due sooner.
fn try_again(deadline: &mut Option<Instant>, retry: &mut Option<Duration>) {
    let wait = popout::retry_frame(*retry);
    *retry = Some(wait);
    let at = Instant::now() + wait;
    *deadline = Some(deadline.map_or(at, |due| due.min(at)));
}

/// Where Adjutant's window is, and what its file says of that.
#[derive(Default)]
struct Kept {
    place: Option<WindowPlace>,
    saved: Option<WindowPlace>,
    written: Option<Instant>,
}

struct State {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// What windows are made on the GPU with, kept for the ones that are
    /// made later; and the windows of sessions popped out.
    instance: wgpu::Instance,
    pops: popout::Windows<WindowId, PopWindow>,
    option_as_alt: OptionAsAlt,
    workspace: Workspace,
    mods: Mods,
    deadline: Option<Instant>,
    /// (As for a session's own window: see `PopWindow::retry`.)
    retry: Option<Duration>,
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
    adjutant: Kept,
    /// The About screen, while it is open (see `about`).
    about: Option<About>,
    /// Where the system was last told its windows for typing go in the
    /// window (see `Typing`).
    typing: Typing,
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
    // Before the app finishes launching, when AppKit looks: no items of
    // its own in the Edit menu (see `menu`).
    menu::prepare();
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

/// A trackpad or a wheel scrolled over a window. Positive wheel motion moves
/// the content down (or to the right), that is the view towards earlier lines.
/// A trackpad says how far in pixels, a wheel in notches; the workspace sends
/// either to what the pointer is over: a terminal, or the stack.
fn scrolled(workspace: &mut Workspace, win: Win, delta: MouseScrollDelta, phase: TouchPhase) {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => workspace.notches_in(win, -glam::Vec2::new(x, y)),
        MouseScrollDelta::PixelDelta(p) => {
            let by = -glam::Vec2::new(p.x as f32, p.y as f32);
            let phase = match phase {
                TouchPhase::Started => Phase::Begins,
                TouchPhase::Moved => Phase::Goes,
                TouchPhase::Ended | TouchPhase::Cancelled => Phase::Ends,
            };
            workspace.fingers_in(win, by, phase, Instant::now());
        }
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

/// Put a picture that was copied in the viewer on the system clipboard.
fn set_clipboard_picture(copy: &crate::workspace::PictureCopy) {
    if !crate::pictures::pasteboard::put(&copy.forms) {
        log::warn!("could not put {} on the clipboard", copy.name);
    }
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
            .or_else(|| caps.formats.iter().copied().find(|f| !f.has_srgb_suffix()))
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
        // (Nothing else ever does: offscreen, and in a test, no film is heard
        // whatever is asked of it.)
        workspace.let_films_be_heard();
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
            instance,
            pops: popout::Windows::default(),
            option_as_alt: if self.options.option_as_alt {
                OptionAsAlt::Both
            } else {
                OptionAsAlt::None
            },
            workspace,
            mods: Mods::empty(),
            deadline: None,
            retry: None,
            hand: false,
            notifying: false,
            wake: waker,
            dropped: Vec::new(),
            place: opened,
            place_opened: opened,
            place_settled: false,
            place_saved: remembered,
            place_written: Instant::now(),
            adjutant: Kept::default(),
            about: None,
            typing: Typing::default(),
        })
    }

    fn window_file(&self) -> Option<std::path::PathBuf> {
        Some(self.options.state_dir.as_ref()?.join(WINDOW_FILE))
    }

    fn adjutant_file(&self) -> Option<std::path::PathBuf> {
        Some(self.options.state_dir.as_ref()?.join(ADJUTANT_FILE))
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
            // The session's own window, if it is in one.
            let window = match self.pops.get(self.workspace.window_of(session)) {
                Some(pop) => &pop.window,
                None => &self.window,
            };
            raise(window);
            self.workspace.activate(session);
            window.request_redraw();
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
        self.workspace.forget_shown();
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
            T::Success(frame) | T::Suboptimal(frame) => {
                self.retry = None;
                frame
            }
            T::Outdated | T::Lost => {
                self.surface
                    .configure(&self.workspace.gpu().device, &self.config);
                self.workspace.forget_shown();
                self.window.request_redraw();
                return Ok(());
            }
            // No surface was to be had: Metal gave none. (It is not to be
            // expected: wgpu has the layer wait for one with no end to it.
            // If it does come, it may for as long as what keeps the layer
            // from giving one lasts.) The frame is tried again after a
            // wait, longer each time in a row (see `popout::retry_frame`),
            // not at once: a refusal that comes at once would have the main
            // thread spin, and one that waited would hold up the app.
            T::Timeout => {
                try_again(&mut self.deadline, &mut self.retry);
                return Ok(());
            }
            // Not visible right now: being seen again asks for a frame.
            T::Occluded => return Ok(()),
            T::Validation => return Err(anyhow!("surface validation error")),
        };
        let view = frame.texture.create_view(&Default::default());
        let info = self.workspace.render(&view)?;
        // A frame the same as the one shown is not shown again: the window
        // keeps the one it has, and what comes next (the echo of a key
        // just pressed, say) is not held back behind it.
        if info.drawn {
            self.workspace.gpu().queue.present(frame);
        }
        // The Dock icon wears a hat while it snows, as the frame found.
        crate::dock::wear(self.workspace.dock_dress());
        let spot = self.workspace.ime_spot_in(Win::Main);
        let composing = self.workspace.composing_in(Win::Main);
        self.typing.place(&self.window, spot, composing);
        self.deadline = info.deadline;
        if info.animating {
            self.window.request_redraw();
        }
        Ok(())
    }

    /// What a window the system names is for. None for one that is not
    /// kept: an event for a window that has closed is nobody's.
    fn win_of(&self, id: WindowId) -> Option<Win> {
        if id == self.window.id() {
            Some(Win::Main)
        } else {
            self.pops.of(id)
        }
    }

    /// When the app is next to wake if nothing happens before: for the
    /// window that is due first.
    fn next_wake(&self) -> Option<Instant> {
        // (And when a place held back for the system's windows for typing
        // is to be told: see `Typing`.)
        popout::next_wake(
            [
                self.deadline,
                self.typing.due,
                self.about.as_ref().and_then(About::wake),
            ]
            .into_iter()
            .chain(
                self.pops
                    .iter()
                    .flat_map(|(_, pop)| [pop.deadline, pop.typing.due]),
            ),
        )
    }

    /// The About screen, or have it come forward if it is open. `state` is
    /// where small choices are kept.
    fn open_about(&mut self, event_loop: &ActiveEventLoop, state: Option<&std::path::Path>) {
        if let Some(about) = &self.about {
            return about.raise();
        }
        let with = (&self.instance, self.workspace.gpu());
        let state = state.filter(|_| self.workspace.remembers());
        match About::open(event_loop, with, &self.config, Some(Speaker::system), state) {
            Ok(about) => self.about = Some(about),
            Err(e) => log::error!("could not open the About screen: {e:#}"),
        }
    }

    /// Something happened in the About screen.
    fn about_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let Some(about) = &mut self.about else {
            return;
        };
        let act = about.event(self.workspace.gpu(), event);
        match act.unwrap_or_else(|e| {
            log::error!("the About screen failed: {e:#}");
            Act::Close(None)
        }) {
            Act::Nothing => {}
            Act::Close(key) => {
                self.about = None;
                if let Some(key) = key {
                    self.workspace.about_closed_by(key);
                }
            }
            Act::Quit => event_loop.exit(),
            Act::Settings => {
                self.workspace.settings_from_menu();
                // (The key may still be down, and would close them again.)
                self.workspace.about_closed_by(crate::session::Key::Comma);
                self.window.request_redraw();
            }
            Act::Open(page) => open_link(page.to_owned()),
        }
    }

    /// Where a session's own window first appears: by the main window's
    /// corner, on the display the main window is on. None where either
    /// cannot be told, and the system places it.
    fn pop_position(&self) -> Option<LogicalPosition<f64>> {
        // In points, which are the same on every display.
        let main = self
            .window
            .outer_position()
            .ok()?
            .to_logical::<f64>(self.window.scale_factor());
        let monitor = self.window.current_monitor()?;
        let scale = monitor.scale_factor();
        let corner = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        let (x, y) = popout::first_place(
            (main.x, main.y),
            ((corner.x, corner.y), (size.width, size.height)),
            popout::FIRST_SIZE,
            self.pops.len(),
        );
        Some(LogicalPosition::new(x, y))
    }

    /// Make a window for a session and pop the session out into it. If
    /// the window cannot be made, or the session cannot be popped out
    /// after all, nothing has changed.
    fn open_pop(&mut self, event_loop: &ActiveEventLoop, session: SessionId) -> Result<()> {
        // Asked first, so that no window is made for one that cannot be.
        if !self.workspace.may_pop_out(session) {
            return Ok(());
        }
        let title = self.workspace.session_title(session).unwrap_or_default();
        // A small window of the same kind as the main one: the content
        // under a transparent title bar, where the session's bar and
        // label are drawn. It is not shown until there is a picture in
        // it: whatever goes wrong before then, nothing was seen.
        let attributes = Window::default_attributes()
            .with_visible(false)
            .with_title(&title)
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_option_as_alt(self.option_as_alt)
            .with_inner_size(LogicalSize::new(popout::FIRST_SIZE.0, popout::FIRST_SIZE.1))
            .with_min_inner_size(LogicalSize::new(popout::LEAST_SIZE.0, popout::LEAST_SIZE.1));
        let attributes = match self.pop_position() {
            Some(at) => attributes.with_position(at),
            None => attributes,
        };
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("create window")?,
        );
        window.set_ime_allowed(true);
        let surface = self
            .instance
            .create_surface(window.clone())
            .context("create surface")?;
        let gpu = self.workspace.gpu();
        // Drawn as the main window is: the same format, which everything
        // that draws was built for.
        let caps = surface.get_capabilities(&gpu.adapter);
        if !caps.formats.contains(&self.config.format) {
            return Err(anyhow!("no suitable surface format"));
        }
        let size = window.inner_size();
        let mut config = self.config.clone();
        config.width = size.width.max(1);
        config.height = size.height.max(1);
        surface.configure(&gpu.device, &config);
        let scale = window.scale_factor() as f32;
        let popped = self.workspace.pop_out(
            session,
            (config.width, config.height),
            scale,
            (TITLEBAR_POINTS * scale).round(),
        )?;
        if !popped {
            return Ok(());
        }
        let win = Win::Pop(session);
        let mut pop = PopWindow {
            window,
            surface,
            config,
            mods: Mods::empty(),
            deadline: None,
            retry: None,
            hand: false,
            dropped: Vec::new(),
            title,
            full: false,
            typing: Typing::default(),
        };
        // Its first picture is drawn here and now if it can be, and then
        // it is shown, which brings it forward with the keyboard. A
        // window that has been seen may be refused a picture while it is
        // covered (one that never was is given its first): it is asked for
        // one again the moment it is shown, below, and whenever it is said
        // to have come into sight (`Occluded(false)`). Nothing waits on this
        // first one.
        if let Err(e) = pop.redraw(&mut self.workspace, win) {
            self.workspace.pop_in(session);
            return Err(e);
        }
        pop.window.set_visible(true);
        self.workspace.set_focused_in(win, pop.window.has_focus());
        pop.window.request_redraw();
        self.window.request_redraw();
        self.pops.insert(pop.window.id(), win, pop);
        Ok(())
    }

    /// Make Adjutant's window: where it was and as large, if that still makes sense
    /// on the screens there are. `quiet`: the keyboard stays where it is.
    fn open_adjutant(
        &mut self,
        event_loop: &ActiveEventLoop,
        file: Option<&std::path::Path>,
        quiet: bool,
    ) -> Result<()> {
        if self.pops.get(Win::Adjutant).is_some() {
            return Ok(());
        }
        let saved = file.and_then(WindowPlace::load);
        let place = saved.map(|place| place.fitted(&screens(event_loop)));
        let (width, height) = place.map_or(popout::ADJUTANT_FIRST, |p| (p.width, p.height));
        let attributes = Window::default_attributes()
            .with_visible(quiet)
            .with_active(!quiet)
            .with_title("Adjutant")
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_option_as_alt(self.option_as_alt)
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(
                popout::ADJUTANT_LEAST.0,
                popout::ADJUTANT_LEAST.1,
            ))
            .with_maximized(place.is_some_and(|p| p.zoomed));
        let attributes = match place.and_then(|p| p.at) {
            Some((x, y)) => attributes.with_position(LogicalPosition::new(x, y)),
            None => attributes,
        };
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("create window")?,
        );
        window.set_ime_allowed(true);
        let surface = self
            .instance
            .create_surface(window.clone())
            .context("create surface")?;
        let gpu = self.workspace.gpu();
        let caps = surface.get_capabilities(&gpu.adapter);
        if !caps.formats.contains(&self.config.format) {
            return Err(anyhow!("no suitable surface format"));
        }
        let size = window.inner_size();
        let mut config = self.config.clone();
        config.width = size.width.max(1);
        config.height = size.height.max(1);
        surface.configure(&gpu.device, &config);
        let scale = window.scale_factor() as f32;
        let opened = self.workspace.open_adjutant(
            (config.width, config.height),
            scale,
            (TITLEBAR_POINTS * scale).round(),
        )?;
        if !opened {
            return Ok(());
        }
        let mut pop = PopWindow {
            window,
            surface,
            config,
            mods: Mods::empty(),
            deadline: None,
            retry: None,
            hand: false,
            dropped: Vec::new(),
            title: "Adjutant".to_owned(),
            full: false,
            typing: Typing::default(),
        };
        // (As a session's own: drawn before it is shown, where it can be.)
        if let Err(e) = pop.redraw(&mut self.workspace, Win::Adjutant) {
            self.workspace.close_adjutant();
            return Err(e);
        }
        if !quiet {
            pop.window.set_visible(true);
        }
        self.workspace
            .set_focused_in(Win::Adjutant, pop.window.has_focus());
        pop.window.request_redraw();
        self.window.request_redraw();
        self.adjutant = Kept {
            place: None,
            saved,
            written: None,
        };
        self.pops.insert(pop.window.id(), Win::Adjutant, pop);
        Ok(())
    }

    /// Note where Adjutant's window is, and write it down: at most once a second
    /// while it is being dragged about, and at once when `now`. (As the main
    /// window's: see `note_place` and `keep_place`.)
    fn keep_adjutant(&mut self, file: Option<&std::path::Path>, moved: bool, now: bool) {
        let Some(window) = self.pops.get(Win::Adjutant).map(|pop| pop.window.clone()) else {
            return;
        };
        let kept = &mut self.adjutant;
        if moved && window.fullscreen().is_none() {
            if window.is_maximized() {
                if let Some(place) = &mut kept.place {
                    place.zoomed = true;
                }
            } else if let Some(place) = place_of(&window) {
                kept.place = Some(place);
            }
        }
        let (Some(place), Some(file)) = (kept.place, file) else {
            return;
        };
        let lately = kept
            .written
            .is_some_and(|at| at.elapsed() < PLACE_SAVE_EVERY);
        if kept.saved == Some(place) || !self.workspace.remembers() || (lately && !now) {
            return;
        }
        kept.written = Some(Instant::now());
        match place.save(file) {
            Ok(()) => kept.saved = Some(place),
            Err(e) => log::warn!("could not save where Adjutant's window is: {e:#}"),
        }
    }

    /// Something happened in a session's own window.
    fn pop_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        win: Win,
        event: WindowEvent,
    ) -> Result<()> {
        let Some(pop) = self.pops.get_mut(win) else {
            return Ok(());
        };
        match event {
            // Its session goes back to the main window, and the window
            // goes when the workspace says so (see `serve_windows`).
            WindowEvent::CloseRequested => match popout::closing(win) {
                Closing::Back(session) => {
                    self.workspace.pop_in(session);
                }
                Closing::Adjutant => self.workspace.close_adjutant(),
                Closing::Quit => event_loop.exit(),
            },
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                return pop.resize(&mut self.workspace, win);
            }
            WindowEvent::DroppedFile(path) => pop.dropped.push(path),
            WindowEvent::RedrawRequested => return pop.redraw(&mut self.workspace, win),
            WindowEvent::Occluded(covered) => {
                self.workspace.set_visible_in(win, !covered);
                if !covered {
                    pop.window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                self.workspace.set_focused_in(win, focused);
                pop.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                pop.mods = keymap::mods(modifiers.state());
                self.workspace.set_mods_in(win, pop.mods);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let input = keymap::key_input(&event, pop.mods);
                match self.workspace.key_in(win, &input) {
                    KeyOutcome::Quit => event_loop.exit(),
                    KeyOutcome::Paste => self.workspace.paste_from(win, &clipboard::System::now()),
                    KeyOutcome::Handled => {}
                }
                pop.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.workspace.text_in(win, &text);
                pop.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, caret)) => {
                self.workspace
                    .compose_in(win, &text, caret.map(|(at, _)| at));
                pop.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Disabled) => {
                self.workspace.compose_in(win, "", None);
                pop.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self
                    .workspace
                    .mouse_move_in(win, position.x as f32, position.y as f32)
                {
                    pop.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.workspace.mouse_left_in(win);
                pop.window.request_redraw();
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
                    self.workspace
                        .mouse_button_in(win, button, pressed == ElementState::Pressed);
                    pop.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                scrolled(&mut self.workspace, win, delta, phase);
                pop.window.request_redraw();
            }
            _ => {}
        }
        Ok(())
    }

    /// See to the windows of sessions popped out, after whatever has
    /// happened: hand on what was dropped on them, open, close and raise
    /// the ones the workspace asks for, have drawn again those that show
    /// something new, and keep their titles and pointers as they should
    /// be.
    fn serve_windows(&mut self, event_loop: &ActiveEventLoop, adjutant: Option<&std::path::Path>) {
        for (win, pop) in self.pops.iter_mut() {
            if !pop.dropped.is_empty() {
                let paths = std::mem::take(&mut pop.dropped);
                let at = pointer_in(&pop.window);
                self.workspace.drop_files_in(win, at, paths);
                pop.window.request_redraw();
            }
        }
        for order in self.workspace.take_window_orders() {
            match order {
                Order::Open(session) => {
                    if let Err(e) = self.open_pop(event_loop, session) {
                        log::error!("could not open a window for a session: {e:#}");
                    }
                }
                Order::OpenAdjutant { quiet } => {
                    if let Err(e) = self.open_adjutant(event_loop, adjutant, quiet) {
                        log::error!("could not open Adjutant's window: {e:#}");
                        self.workspace.adjutant_failed();
                    }
                }
                Order::CloseAdjutant => {
                    self.keep_adjutant(adjutant, false, true);
                    drop(self.pops.remove(Win::Adjutant));
                }
                // (The window goes with what is kept for it.)
                Order::Close(session) => drop(self.pops.remove(Win::Pop(session))),
                Order::Raise(Win::Main) => raise(&self.window),
                Order::Raise(win) => {
                    if let Some(pop) = self.pops.get(win) {
                        raise(&pop.window);
                    }
                }
            }
        }
        for win in self.workspace.take_redraws() {
            match self.pops.get(win) {
                Some(pop) => pop.window.request_redraw(),
                None if win == Win::Main => self.window.request_redraw(),
                None => {}
            }
        }
        for (win, pop) in self.pops.iter_mut() {
            if let Win::Pop(session) = win
                && let Some(title) = self.workspace.session_title(session)
                && title != pop.title
            {
                pop.window.set_title(&title);
                pop.title = title;
            }
            let hand = self.workspace.pointing_in(win);
            if hand != pop.hand {
                pop.hand = hand;
                pop.window.set_cursor(if hand {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                });
            }
            if self.workspace.take_title_double_click_in(win) {
                title_double_click(&pop.window);
            }
            // Filling its screen, or no longer: the title's row is laid
            // out again. (Asked here, after whatever happens, since the
            // window's size changes before it is known to be so.)
            if pop.window.fullscreen().is_some() != pop.full
                && let Err(e) = pop.resize(&mut self.workspace, win)
            {
                log::error!("a session's own window could not be laid out: {e:#}");
            }
        }
    }
}

/// A window's view, by its address: what the system puts text into.
fn view_of(window: &Window) -> Option<usize> {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::AppKit(handle)) => Some(handle.ns_view.as_ptr() as usize),
        _ => None,
    }
}

/// Where the system's windows for typing (an input method's candidates,
/// dictation's microphone) go in a window, by the cursor of the session
/// with the keyboard, as the system was last told and is to be told.
/// Asked after every picture; told only when the place has moved, and
/// while nothing is composed at most every `compose::SPOT_GAP` (see
/// `compose::tell_spot`). A place held back is told when the app wakes
/// for it (`due`), with no picture drawn: once, after the last move.
#[derive(Default)]
struct Typing {
    /// Where it was last told, and when.
    told: Option<[f32; 4]>,
    at: Option<Instant>,
    /// A place held back, and when it is to be told.
    waiting: Option<[f32; 4]>,
    due: Option<Instant>,
}

impl Typing {
    /// After a picture: the place is `spot` (None, no session has the
    /// keyboard there), and something is being `composing` there.
    fn place(&mut self, window: &Window, spot: Option<[f32; 4]>, composing: bool) {
        let now = Instant::now();
        let since = self.at.map(|at| now.duration_since(at));
        match compose::tell_spot(spot != self.told, composing, since) {
            Tell::Nothing => {
                self.waiting = None;
                self.due = None;
            }
            Tell::Now => self.tell(window, spot, now),
            Tell::Later(wait) => {
                self.waiting = spot;
                self.due = Some(now + wait);
            }
        }
    }

    /// The app woke at `now`: a place held back till then is told.
    fn catch_up(&mut self, window: &Window, now: Instant) {
        if popout::wake_due(self.due, now) {
            self.tell(window, self.waiting, now);
        }
    }

    fn tell(&mut self, window: &Window, spot: Option<[f32; 4]>, now: Instant) {
        self.told = spot;
        self.at = Some(now);
        self.waiting = None;
        self.due = None;
        // (In the window's pixels, from its top left corner, title bar
        // and all, as the workspace draws: winit takes them so, and tells
        // the system in points.)
        if let Some([x, y, w, h]) = spot {
            window.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(x, y),
                winit::dpi::PhysicalSize::new(w, h),
            );
        }
    }
}

/// Bring a window to the front and give it the keyboard; one put away in
/// the Dock is brought back out.
fn raise(window: &Window) {
    if window.is_minimized() == Some(true) {
        window.set_minimized(false);
    }
    window.focus_window();
}

impl PopWindow {
    fn resize(&mut self, workspace: &mut Workspace, win: Win) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface
            .configure(&workspace.gpu().device, &self.config);
        let scale = self.window.scale_factor() as f32;
        // Filling its screen it has no title bar over the content, and
        // none of the window's own buttons there to keep clear of.
        self.full = self.window.fullscreen().is_some();
        let top_inset = if self.full {
            0.0
        } else {
            (TITLEBAR_POINTS * scale).round()
        };
        workspace.set_viewport_in(win, (size.width, size.height), scale, top_inset)?;
        self.window.request_redraw();
        Ok(())
    }

    fn redraw(&mut self, workspace: &mut Workspace, win: Win) -> Result<()> {
        use wgpu::CurrentSurfaceTexture as T;
        // Its session has gone back to the main window (the key that sent
        // it there asks for this window to be drawn once more before it
        // closes): there is nothing to draw, and no picture is taken to
        // show empty.
        if let Win::Pop(session) = win
            && workspace.window_of(session) != win
        {
            return Ok(());
        }
        let frame = match self.surface.get_current_texture() {
            T::Success(frame) | T::Suboptimal(frame) => {
                self.retry = None;
                frame
            }
            T::Outdated | T::Lost => {
                self.surface
                    .configure(&workspace.gpu().device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            // (As for the main window.)
            T::Timeout => {
                try_again(&mut self.deadline, &mut self.retry);
                return Ok(());
            }
            T::Occluded => return Ok(()),
            T::Validation => return Err(anyhow!("surface validation error")),
        };
        let view = frame.texture.create_view(&Default::default());
        let info = workspace.render_in(win, &view)?;
        // (Nothing drawn when the session it shows has just gone: the
        // window keeps what it has until it closes.)
        if info.drawn {
            workspace.gpu().queue.present(frame);
        }
        let spot = workspace.ime_spot_in(win);
        self.typing
            .place(&self.window, spot, workspace.composing_in(win));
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
        // The app's windows are never tabs of one another: a session
        // popped out is to be a window of its own, also when the main one
        // fills its screen or the system prefers tabs. (Said before any
        // window is made; it is a setting of the app's windows as a
        // whole.)
        event_loop.set_allows_automatic_window_tabbing(false);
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
                // Settings… goes into the menu winit has made by now. Its
                // key stays the windows' (see `menu`): their view is
                // what a key pressed in one of them is known by.
                let view = match state.window.window_handle().map(|h| h.as_raw()) {
                    Ok(RawWindowHandle::AppKit(handle)) => Some(handle.ns_view),
                    _ => None,
                };
                let proxy = self.proxy.clone();
                let ask = move || {
                    let _ = proxy.send_event(UserEvent::Settings);
                };
                let proxy = self.proxy.clone();
                menu::install(view, ask, move || {
                    let _ = proxy.send_event(UserEvent::About);
                });
                // Text the system puts into the windows with no key
                // pressed (dictation, an emoji chosen) reaches them, by
                // the same view (see `system_text`).
                // Emoji & Symbols goes into the Edit menu only if it
                // does: it would type nowhere.
                let caught = match menu::views() {
                    Some(views) => {
                        let proxy = self.proxy.clone();
                        // SAFETY: the main thread, as the app is resumed,
                        // before any of the windows is sent a key or text.
                        unsafe {
                            system_text::install(views, move || {
                                let _ = proxy.send_event(UserEvent::Inserted);
                            })
                        }
                    }
                    None => {
                        log::warn!("the windows' view is not known: no text from the system");
                        false
                    }
                };
                // Start Dictation… there is the app's own dictation.
                let proxy = self.proxy.clone();
                menu::install_edit(caught, move || {
                    let _ = proxy.send_event(UserEvent::Dictate);
                });
                let proxy = self.proxy.clone();
                colour_panel::install(move |news| {
                    let _ = proxy.send_event(UserEvent::ColourPanel(news));
                });
                let wake = state.wake.clone();
                power::watch(move || wake());
                self.state = Some(state);
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached {
            requested_resume, ..
        } = cause
            && let Some(state) = &mut self.state
        {
            // A place for the system's windows for typing held back till
            // now is told, and is no reason to draw anything.
            let for_typing = popout::wake_due(state.typing.due, requested_resume)
                || state
                    .pops
                    .iter()
                    .any(|(_, pop)| popout::wake_due(pop.typing.due, requested_resume));
            let for_main = popout::wake_due(state.deadline, requested_resume);
            state.typing.catch_up(&state.window, requested_resume);
            for (_, pop) in state.pops.iter_mut() {
                pop.typing.catch_up(&pop.window, requested_resume);
            }
            // The app woke for the window that was due first: that one is
            // drawn, and any other that is due by now. (With no session
            // popped out there is only the main window to have woken for,
            // but for a place to tell.)
            for (_, pop) in state.pops.iter_mut() {
                if popout::wake_due(pop.deadline, requested_resume) {
                    pop.deadline = None;
                    pop.window.request_redraw();
                }
            }
            // (Nor is what the About screen woke for.)
            let for_about = (state.about.as_ref())
                .is_some_and(|about| popout::wake_due(about.wake(), requested_resume));
            if (state.pops.is_empty() && !for_typing && !for_about) || for_main {
                state.deadline = None;
                state.window.request_redraw();
            }
            // (A window that cannot be seen is not drawn: what the wait
            // was for is looked at here as well.)
            state.tell();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if let UserEvent::Settings = event {
            // (The window comes forward with what the workspace asks of
            // the windows, in `about_to_wait`.)
            if let Some(state) = &mut self.state {
                state.workspace.settings_from_menu();
                state.window.request_redraw();
            }
            return;
        }
        if let UserEvent::About = event {
            if let Some(state) = &mut self.state {
                state.open_about(event_loop, self.options.state_dir.as_deref());
            }
            return;
        }
        if let UserEvent::Inserted = event {
            // Each piece goes to the window it was put into, as text an
            // input method commits does; one whose window has gone since
            // goes nowhere.
            let Some(state) = &mut self.state else { return };
            for (view, text) in system_text::take() {
                let win = if view_of(&state.window) == Some(view) {
                    Some(Win::Main)
                } else {
                    state
                        .pops
                        .iter()
                        .find(|(_, pop)| view_of(&pop.window) == Some(view))
                        .map(|(win, _)| win)
                };
                let Some(win) = win else { continue };
                state.workspace.text_in(win, &text);
                match state.pops.get(win) {
                    Some(pop) => pop.window.request_redraw(),
                    None => state.window.request_redraw(),
                }
            }
            return;
        }
        if let UserEvent::Dictate = event {
            // (A session's own window is drawn again with what the
            // workspace asks of the windows, in `about_to_wait`.)
            if let Some(state) = &mut self.state {
                state.workspace.dictation_from_menu();
                state.window.request_redraw();
            }
            return;
        }
        if let UserEvent::ColourPanel(news) = event {
            if let Some(state) = &mut self.state
                && state.workspace.colour_panel_news(news)
            {
                state.window.request_redraw();
            }
            return;
        }
        self.wake_pending.store(false, Ordering::SeqCst);
        let Some(state) = &mut self.state else { return };
        if state.workspace.pump() {
            state.window.request_redraw();
        }
        if let Some(at) = state.workspace.previews_due() {
            state.deadline = Some(state.deadline.map_or(at, |due| due.min(at)));
        }
        if let Some(text) = state.workspace.take_clipboard() {
            set_clipboard(text);
        }
        if let Some(copy) = state.workspace.take_picture_copy() {
            set_clipboard_picture(&copy);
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

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let file = self.window_file();
        let adjutant = self.adjutant_file();
        let Some(state) = &mut self.state else { return };
        if state.about.as_ref().is_some_and(|about| about.id() == id) {
            return state.about_event(event_loop, event);
        }
        let Some(win) = state.win_of(id) else { return };
        let mut result = Ok(());
        let moved = matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_));
        match event {
            // What happens in a session's own window is seen to apart;
            // what follows any event follows it too.
            // (What goes wrong there costs that window and not the app:
            // its session goes back to the main one.)
            event if win != Win::Main => {
                if let Err(e) = state.pop_event(event_loop, win, event) {
                    log::error!("a window of its own failed: {e:#}");
                    match win {
                        Win::Pop(session) => {
                            state.workspace.pop_in(session);
                        }
                        _ => state.workspace.adjutant_failed(),
                    }
                }
                if win == Win::Adjutant {
                    state.keep_adjutant(adjutant.as_deref(), moved, false);
                }
            }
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
                    state.workspace.forget_shown();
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
                    KeyOutcome::Paste => {
                        state
                            .workspace
                            .paste_from(Win::Main, &clipboard::System::now());
                    }
                    KeyOutcome::Handled => {}
                }
                state.window.request_redraw();
            }
            // (Text an input method commits, and what it is composing
            // until then: see `workspace::composing`.)
            WindowEvent::Ime(Ime::Commit(text)) => {
                state.workspace.text_in(Win::Main, &text);
                state.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, caret)) => {
                state
                    .workspace
                    .compose_in(Win::Main, &text, caret.map(|(at, _)| at));
                state.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Disabled) => {
                state.workspace.compose_in(Win::Main, "", None);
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
            WindowEvent::MouseWheel { delta, phase, .. } => {
                scrolled(&mut state.workspace, Win::Main, delta, phase);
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
            if let Some(copy) = state.workspace.take_picture_copy() {
                set_clipboard_picture(&copy);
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
            if let Some(ask) = state.workspace.take_colour_panel() {
                colour_panel::ask(ask);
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
        let adjutant = self.adjutant_file();
        if let Some(state) = &mut self.state {
            state.keep_place(file.as_deref(), true);
            state.keep_adjutant(adjutant.as_deref(), false, true);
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
        let adjutant = self.adjutant_file();
        if let Some(state) = &mut self.state {
            state.serve_windows(event_loop, adjutant.as_deref());
            // (The Edit menu's item is named for what it would do.)
            menu::dictating(state.workspace.dictating());
            // (And the Dock icon's hat goes with Christmas, also while the window
            // is covered and has no frame. Nothing is done if it is as it was.)
            crate::dock::wear(state.workspace.dock_dress());
            // (The tune gives way to whatever else is heard, or listens.)
            if let Some(about) = &mut state.about {
                about.tend(state.workspace.wants_quiet(), Instant::now());
            }
        }
        let deadline = self.state.as_ref().and_then(State::next_wake);
        event_loop.set_control_flow(match deadline {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}
