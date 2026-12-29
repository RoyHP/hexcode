//! Offscreen mode: run sessions without a window, drive them with scripted
//! steps and save what would be on screen as PNG files. Used to test the
//! renderer and terminal behaviour without a display.

use std::{
    fs::File,
    io::BufWriter,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::json;

use crate::{
    about::offscreen::Offscreen,
    clipboard,
    gpu::{self, Gpu, TEXTURE_FORMAT},
    hooks::HookEvent,
    links,
    popout::{self, Order, Win},
    protocol::{self, STATUS_EVENT},
    session::{Key, KeyAction, KeyInput, Mods, MouseButton, SessionId},
    workspace::{KeyOutcome, Launch, Options, Workspace},
};

pub struct Config {
    /// Window size in points.
    pub size: (u32, u32),
    pub scale: f32,
    /// Points left clear at the top, as a real window's title bar takes.
    pub top_inset: f32,
    pub steps: Vec<String>,
}

fn save_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let file = File::create(path).with_context(|| format!("create {}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(())
}

/// Parse modifiers like `shift+cmd`; nothing at all is none of them.
fn parse_mods(spec: &str) -> Result<Mods> {
    let mut mods = Mods::empty();
    for part in spec.split('+').filter(|part| !part.is_empty()) {
        mods |= match part {
            "shift" => Mods::SHIFT,
            "ctrl" => Mods::CTRL,
            "alt" | "option" => Mods::ALT,
            "cmd" | "super" => Mods::SUPER,
            other => bail!("unknown modifier '{other}'"),
        };
    }
    Ok(mods)
}

/// Parse a key like `shift+enter` or `ctrl+c`.
fn parse_key(spec: &str) -> Result<KeyInput> {
    // `:repeat` or `:release` after the key: the press held, or let go.
    let (spec, action) = match spec.split_once(':') {
        None => (spec, KeyAction::Press),
        Some((spec, "repeat")) => (spec, KeyAction::Repeat),
        Some((spec, "release")) => (spec, KeyAction::Release),
        Some((_, other)) => bail!("a key is pressed, or :repeat or :release, not '{other}'"),
    };
    let (held, name) = spec.rsplit_once('+').unwrap_or(("", spec));
    let mods = parse_mods(held)?;
    let (key, ch) = match name {
        "enter" => (Key::Enter, None),
        "tab" => (Key::Tab, None),
        "escape" | "esc" => (Key::Escape, None),
        "backspace" => (Key::Backspace, None),
        "delete" => (Key::Delete, None),
        "space" => (Key::Space, Some(' ')),
        "up" => (Key::ArrowUp, None),
        "down" => (Key::ArrowDown, None),
        "left" => (Key::ArrowLeft, None),
        "right" => (Key::ArrowRight, None),
        "pageup" => (Key::PageUp, None),
        "pagedown" => (Key::PageDown, None),
        "home" => (Key::Home, None),
        "end" => (Key::End, None),
        // f1 to f20.
        key if key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|n| (1..=20).contains(&n)) =>
        {
            let n: u32 = key[1..].parse()?;
            let key = Key::try_from(Key::F1 as u32 + n - 1);
            (key.map_err(|_| anyhow!("no key for '{name}'"))?, None)
        }
        one if one.chars().count() == 1 => {
            let c = one.chars().next().unwrap_or(' ').to_ascii_lowercase();
            let key = match c {
                'a'..='z' => Key::try_from(Key::A as u32 + (c as u32 - 'a' as u32)),
                '1'..='9' => Key::try_from(Key::Digit1 as u32 + (c as u32 - '1' as u32)),
                '0' => Ok(Key::Digit0),
                ',' => Ok(Key::Comma),
                _ => Ok(Key::Unidentified),
            }
            .map_err(|_| anyhow!("no key for '{c}'"))?;
            (key, Some(c))
        }
        other => bail!("unknown key '{other}'"),
    };
    let shifted = mods.contains(Mods::SHIFT);
    let text = ch.map(|c| if shifted { c.to_ascii_uppercase() } else { c }.to_string());
    Ok(KeyInput {
        key,
        mods,
        action,
        // (Letting a key go types nothing.)
        text: text.filter(|_| action != KeyAction::Release),
        unshifted: ch,
        consumed_mods: if shifted && ch.is_some_and(|c| c.is_alphabetic()) {
            Mods::SHIFT
        } else {
            Mods::empty()
        },
    })
}

/// The JSON Claude Code would give a hook for the step
/// `hook:<session>:<event>[:<detail>]`. What the detail is depends on the
/// event: a `Notification`'s type; for `Stop`, the ids of the subagents
/// its list of background tasks shows as running, with commas between
/// (`Stop:` is a list with none in it, `Stop` alone no list at all); for
/// any other event, the id of the subagent it comes from, or for
/// `SubagentStart` and `SubagentStop`, of the one that starts or stops.
fn hook_payload(name: &str, detail: Option<&str>) -> String {
    let mut payload = json!({ "hook_event_name": name });
    match (name, detail) {
        ("Notification", Some(kind)) => payload["notification_type"] = json!(kind),
        // The tool leave is asked for.
        ("PermissionRequest", Some(tool)) => payload["tool_name"] = json!(tool),
        ("Stop", Some(ids)) => {
            let running: Vec<_> = ids
                .split(',')
                .filter(|id| !id.is_empty())
                .map(|id| json!({ "id": id, "type": "subagent", "status": "running" }))
                .collect();
            // Something else in the background, which is no subagent.
            let shell = json!({ "id": "sh", "type": "shell", "status": "running" });
            payload["background_tasks"] = running.into_iter().chain([shell]).collect();
        }
        (_, Some(agent)) => {
            payload["agent_id"] = json!(agent);
            payload["agent_type"] = json!("general-purpose");
            if name.ends_with("ToolUse") {
                payload["tool_name"] = json!("Bash");
            }
        }
        (_, None) => {}
    }
    payload.to_string()
}

/// Something to draw a window into, in place of a window.
pub fn offscreen_target(gpu: &Gpu, size: (u32, u32)) -> (wgpu::Texture, wgpu::TextureView) {
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless target"),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TEXTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&Default::default());
    (target, view)
}

/// What stands in for the window of a session that was popped out.
struct PopTarget {
    session: SessionId,
    viewport: (u32, u32),
    scale: f32,
    /// It fills its screen: no title bar lies over its content.
    full: bool,
    target: wgpu::Texture,
    view: wgpu::TextureView,
}

/// The windows there would be besides the main one, and what has been
/// done with windows since the last dump.
struct Windows {
    /// What stands in for the main window, and its size in pixels.
    main: (wgpu::Texture, wgpu::TextureView, (u32, u32)),
    pops: Vec<PopTarget>,
    /// And for Adjutant's, with the scale of its display; and as how large it opens,
    /// in points.
    adjutant: Option<(wgpu::Texture, wgpu::TextureView, (u32, u32), f32)>,
    adjutant_first: ((f32, f32), f32),
    /// The About screen, which is no window of the workspace's.
    about: Option<Offscreen>,
    /// Which window the steps that type, point and drop are for.
    aim: Win,
    /// A window opened from the app (the button, the key) is this large,
    /// in points, on a display of this scale; and has this much of a
    /// title bar.
    first: ((f32, f32), f32),
    top_inset: f32,
    log: Vec<String>,
    /// The modifiers each window last heard were down, from the keys
    /// pressed in it.
    mods: Vec<(Win, Mods)>,
}

impl Windows {
    /// A key with these modifiers down was pressed in a window, or they
    /// were set there.
    fn heard(&mut self, win: Win, mods: Mods) {
        self.mods.retain(|(of, _)| *of != win);
        if !mods.is_empty() {
            self.mods.push((win, mods));
        }
    }

    /// A window loses the keyboard as the system has it: told first that
    /// every modifier is up, if it took any to be down, whatever is still
    /// held; and then that the keyboard is gone.
    fn unfocus(&mut self, workspace: &mut Workspace, win: Win) {
        if self.mods.iter().any(|(of, _)| *of == win) {
            self.heard(win, Mods::empty());
            workspace.set_mods_in(win, Mods::empty());
        }
        workspace.set_focused_in(win, false);
    }

    fn scale(&self, win: Win, main: f32) -> f32 {
        match win {
            Win::Main => main,
            Win::Adjutant => self.adjutant.as_ref().map_or(main, |a| a.3),
            Win::Pop(id) => self
                .pops
                .iter()
                .find(|pop| pop.session == id)
                .map_or(main, |pop| pop.scale),
        }
    }

    /// Give a window the keyboard, as the system does: every other
    /// window of the app loses it.
    fn focus(&mut self, workspace: &mut Workspace, win: Win) {
        let all: Vec<Win> = std::iter::once(Win::Main)
            .chain(self.pops.iter().map(|p| Win::Pop(p.session)))
            .chain(self.adjutant.is_some().then_some(Win::Adjutant))
            .collect();
        for other in all {
            if other == win {
                workspace.set_focused_in(other, true);
            } else {
                self.unfocus(workspace, other);
            }
        }
        workspace.set_visible_in(win, true);
    }

    /// Pop a session out into a window `size` points large on a display
    /// of `scale`. A new window takes the keyboard.
    fn open(
        &mut self,
        workspace: &mut Workspace,
        session: SessionId,
        size: (f32, f32),
        scale: f32,
    ) -> Result<bool> {
        let viewport = (
            (size.0 * scale).round() as u32,
            (size.1 * scale).round() as u32,
        );
        let inset = (self.top_inset * scale).round();
        if !workspace.pop_out(session, viewport, scale, inset)? {
            return Ok(false);
        }
        let (target, view) = offscreen_target(workspace.gpu(), viewport);
        self.pops.push(PopTarget {
            session,
            viewport,
            scale,
            full: false,
            target,
            view,
        });
        self.focus(workspace, Win::Pop(session));
        Ok(true)
    }

    /// Open Adjutant's window, or give it another size.
    fn adjutant(
        &mut self,
        workspace: &mut Workspace,
        size: (f32, f32),
        scale: f32,
        quiet: bool,
    ) -> Result<()> {
        let viewport = (
            (size.0 * scale).round() as u32,
            (size.1 * scale).round() as u32,
        );
        let inset = (self.top_inset * scale).round();
        let there = self.adjutant.is_some();
        if there {
            workspace.set_viewport_in(Win::Adjutant, viewport, scale, inset)?;
        } else if !workspace.open_adjutant(viewport, scale, inset)? {
            return Ok(());
        }
        let (target, view) = offscreen_target(workspace.gpu(), viewport);
        self.adjutant = Some((target, view, viewport, scale));
        if !there && !quiet {
            self.focus(workspace, Win::Adjutant);
        }
        Ok(())
    }

    /// Do with the windows what the workspace asks, as the app does
    /// after whatever happens.
    fn serve(&mut self, workspace: &mut Workspace) -> Result<()> {
        loop {
            let orders = workspace.take_window_orders();
            if orders.is_empty() {
                return Ok(());
            }
            for order in orders {
                match order {
                    Order::Open(session) => {
                        let (size, scale) = self.first;
                        if self.open(workspace, session, size, scale)? {
                            self.log.push(format!("window opened: session {session}"));
                        }
                    }
                    Order::OpenAdjutant { quiet } => {
                        let (size, scale) = self.adjutant_first;
                        self.adjutant(workspace, size, scale, quiet)?;
                        self.log.push("window opened: adjutant".to_owned());
                    }
                    Order::CloseAdjutant => {
                        self.adjutant = None;
                        self.mods.retain(|(of, _)| *of != Win::Adjutant);
                        if self.aim == Win::Adjutant {
                            self.aim = Win::Main;
                        }
                        self.log.push("window closed: adjutant".to_owned());
                    }
                    Order::Close(session) => {
                        self.pops.retain(|pop| pop.session != session);
                        self.mods.retain(|(of, _)| *of != Win::Pop(session));
                        if self.aim == Win::Pop(session) {
                            self.aim = Win::Main;
                        }
                        self.log.push(format!("window closed: session {session}"));
                    }
                    Order::Raise(win) => {
                        let known = match win {
                            Win::Main => true,
                            Win::Pop(id) => self.pops.iter().any(|pop| pop.session == id),
                            Win::Adjutant => self.adjutant.is_some(),
                        };
                        if known {
                            self.focus(workspace, win);
                            self.log.push(match win {
                                Win::Main => "window raised: main".to_owned(),
                                Win::Pop(id) => format!("window raised: session {id}"),
                                Win::Adjutant => "window raised: adjutant".to_owned(),
                            });
                        }
                    }
                }
            }
        }
    }

    /// Draw every window of a session's own.
    fn render(&self, workspace: &mut Workspace) -> Result<()> {
        for pop in &self.pops {
            workspace.render_popout(pop.session, &pop.view)?;
        }
        if let Some((_, view, ..)) = &self.adjutant {
            workspace.render_in(Win::Adjutant, view)?;
        }
        Ok(())
    }
}

/// The session a step names, as in `popin:2`.
fn parse_session(arg: &str) -> Result<SessionId> {
    arg.parse()
        .with_context(|| format!("'{arg}' is no session"))
}

pub fn run(options: Options, launches: Vec<Launch>, nowhere: bool, config: Config) -> Result<()> {
    // Nothing here happens by the clock on the wall: a test comes out the
    // same whenever it is run.
    let options = options.offscreen();
    let instance = gpu::instance();
    let gpu = Gpu::new(&instance, None)?;
    let scale = config.scale;
    let viewport = (
        (config.size.0 as f32 * scale).round() as u32,
        (config.size.1 as f32 * scale).round() as u32,
    );

    let (target, view) = offscreen_target(&gpu, viewport);

    // No event loop to wake: the loop below polls.
    let mut workspace = Workspace::new(
        gpu,
        TEXTURE_FORMAT,
        viewport,
        scale,
        (config.top_inset * scale).round(),
        Arc::new(|| {}),
        options,
    )?;
    workspace.start(launches, nowhere)?;
    let mut windows = Windows {
        main: (target, view, viewport),
        pops: Vec::new(),
        adjutant: None,
        adjutant_first: (
            (
                popout::ADJUTANT_FIRST.0 as f32,
                popout::ADJUTANT_FIRST.1 as f32,
            ),
            scale,
        ),
        about: None,
        aim: Win::Main,
        first: (
            (popout::FIRST_SIZE.0 as f32, popout::FIRST_SIZE.1 as f32),
            scale,
        ),
        top_inset: config.top_inset,
        log: Vec::new(),
        mods: Vec::new(),
    };

    // What the system would have been told of sessions that wait unseen,
    // gathered as the app gathers it (after whatever happens), and said at
    // the next dump. Tests never notify anyone.
    let told = std::cell::RefCell::new(Vec::new());
    let tell = |workspace: &mut Workspace| {
        let Some(orders) = workspace.take_notices() else {
            return;
        };
        let mut told = told.borrow_mut();
        if orders.clear {
            told.push("notices: all taken away".to_owned());
        }
        for session in &orders.withdraw {
            told.push(format!("notice taken away: session {session}"));
        }
        for notice in &orders.post {
            told.push(format!(
                "notice: session {} {:?} {:?} {:?}",
                notice.session,
                notice.title,
                notice.subtitle.as_deref().unwrap_or(""),
                notice.body
            ));
        }
        if let Some(badge) = orders.badge {
            told.push(format!("dock badge: {badge}"));
        }
    };

    let run_for =
        |workspace: &mut Workspace, windows: &mut Windows, duration: Duration| -> Result<()> {
            let end = Instant::now() + duration;
            loop {
                workspace.pump();
                windows.serve(workspace)?;
                workspace.render(&windows.main.1)?;
                windows.render(workspace)?;
                tell(workspace);
                if Instant::now() >= end {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(8));
            }
        };

    let mut slow = Duration::ZERO;
    for step in &config.steps {
        let (verb, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
        // The window the steps that type, point and drop are for (see
        // `on`), and the scale of its display.
        let aim = windows.aim;
        let main_scale = scale;
        let scale = windows.scale(aim, main_scale);
        match verb {
            "wait" => run_for(
                &mut workspace,
                &mut windows,
                Duration::from_millis(arg.parse()?),
            )?,
            "text" => workspace.text_in(aim, arg),
            // preedit:TEXT is what an input method is composing, its
            // caret at the end, as most put it: shown at the cursor and
            // not sent. preedit: is its being let go; text:TEXT commits.
            "preedit" => workspace.compose_in(aim, arg, Some(arg.len())),
            // dictate:… is the app's own dictation, with no microphone:
            // dictate:start begins one with nothing behind it, and the
            // rest say what the helper would (see
            // `Workspace::dictate_step`). dictate:file:PATH runs the real
            // helper on a sound file.
            "dictate" => workspace.dictate_step(aim, arg)?,
            "paste" => workspace.paste_in(aim, arg),
            // paste-picture:FILE is Cmd+V with that file's picture on the
            // clipboard and nothing else, in the window the steps are for
            // (paste-picture:FILE|TEXT with this text beside it, and
            // paste-picture:FILE|@ADDRESS with the address it was copied
            // from, as Safari puts it there); and paste-files:PATH[|PATH...]
            // with those files on it, as the Finder copies them. The
            // clipboard is one made up: the real one is never touched.
            "paste-picture" => {
                let (file, beside) = arg.split_once('|').unwrap_or((arg, ""));
                let picture = std::fs::read(file).with_context(|| file.to_owned())?;
                let mut board = clipboard::Made::picture(picture);
                if let Some(address) = beside.strip_prefix('@') {
                    board.address = Some(address.to_owned());
                }
                beside.trim_start_matches('@').clone_into(&mut board.text);
                board.slow = slow;
                workspace.paste_from(aim, &board);
            }
            "paste-files" => {
                let files = arg.split('|').map(std::path::PathBuf::from).collect();
                let mut board = clipboard::Made::files(files);
                board.slow = slow;
                workspace.paste_from(aim, &board);
            }
            // paste-slow:MS has what those two put on the clipboard take
            // that long to be there, from then on: as what was copied on
            // another Mac does.
            "paste-slow" => slow = Duration::from_millis(arg.parse()?),
            "find" => workspace.find_in(aim, arg),
            // view:PATH is a click on a picture's path where it is written
            // in the terminal of the session that has the keyboard in the
            // window the steps are for, and hover:PATH the pointer coming
            // to rest on it: found by what it says, wherever it is on
            // screen. view:next, view:prev, view:open, view:copy and
            // view:close are the keys of the viewer that the click opens,
            // and view:pause, view:back, view:on and view:sound those of a
            // film in it.
            "view" | "hover" => {
                let key = match (verb, arg) {
                    ("view", "next") => Some("right"),
                    ("view", "prev") => Some("left"),
                    ("view", "open") => Some("enter"),
                    ("view", "copy") => Some("cmd+c"),
                    ("view", "close") => Some("escape"),
                    // (Of a film.)
                    ("view", "pause") => Some("space"),
                    ("view", "back") => Some("shift+left"),
                    ("view", "on") => Some("shift+right"),
                    ("view", "sound") => Some("m"),
                    _ => None,
                };
                if let Some(key) = key {
                    for step in [key.to_owned(), format!("{key}:release")] {
                        let input = parse_key(&step)?;
                        windows.heard(aim, input.mods);
                        workspace.key_in(aim, &input);
                    }
                    windows.heard(aim, Mods::empty());
                    workspace.set_mods_in(aim, Mods::empty());
                } else {
                    let (x, y) = workspace
                        .picture_spot(aim, arg)
                        .ok_or_else(|| anyhow!("{verb}: '{arg}' is not written on screen"))?;
                    workspace.mouse_move_in(aim, x, y);
                    if verb == "view" {
                        workspace.mouse_button_in(aim, MouseButton::Left, true);
                        workspace.mouse_button_in(aim, MouseButton::Left, false);
                    }
                }
            }
            // copy:TEXT is a click of the right button where that is written in
            // the terminal that has the keyboard: on a link, it copies it.
            "copy" => {
                let (x, y) = workspace
                    .picture_spot(aim, arg)
                    .ok_or_else(|| anyhow!("copy: '{arg}' is not written on screen"))?;
                workspace.mouse_move_in(aim, x, y);
                workspace.mouse_button_in(aim, MouseButton::Right, true);
                workspace.mouse_button_in(aim, MouseButton::Right, false);
            }
            "key" => {
                let input = parse_key(arg)?;
                windows.heard(aim, input.mods);
                if workspace.key_in(aim, &input) == KeyOutcome::Quit {
                    break;
                }
            }
            // popout:ID[:WxH[:SCALE]] pops a session out into a window of
            // its own, that many points large on a display of that scale
            // (as large as the app first makes one, on the main window's
            // display); popin:ID brings it back, as closing its window
            // does. on:pop:ID has the steps that type, point and drop
            // (key, text, paste, click, move, press, release, drag,
            // scroll, wheel, mods, drop) go to that session's window from
            // then on, and on:main to the main window again.
            "popout" => {
                let mut parts = arg.splitn(3, ':');
                let session = parse_session(parts.next().unwrap_or(""))?;
                let (size, on) = windows.first;
                let size = match parts.next() {
                    Some(size) => {
                        let (w, h) = size
                            .split_once('x')
                            .ok_or_else(|| anyhow!("popout:<session>[:<w>x<h>[:<scale>]]"))?;
                        (w.parse()?, h.parse()?)
                    }
                    None => size,
                };
                let on = parts.next().map(str::parse).transpose()?.unwrap_or(on);
                if !windows.open(&mut workspace, session, size, on)? {
                    bail!("popout: session {session} cannot be popped out");
                }
            }
            "popin" => {
                let session = parse_session(arg)?;
                if !workspace.pop_in(session) {
                    bail!("popin: session {session} is not in a window of its own");
                }
            }
            "on" => {
                windows.aim = match arg.split_once(':') {
                    None if arg == "main" => Win::Main,
                    None if arg == "adjutant" => {
                        if windows.adjutant.is_none() {
                            bail!("on: Adjutant's window is not open");
                        }
                        Win::Adjutant
                    }
                    Some(("pop", session)) => {
                        let session = parse_session(session)?;
                        if !workspace.popouts().contains(&session) {
                            bail!("on: session {session} is not in a window of its own");
                        }
                        Win::Pop(session)
                    }
                    _ => bail!("on:main|adjutant|pop:<session>"),
                };
            }
            "hook" => {
                // hook:<session>:<event>[:<detail>]
                let mut parts = arg.splitn(3, ':');
                let session = parts.next().unwrap_or("").parse().context("hook session")?;
                let name = parts.next().ok_or_else(|| anyhow!("hook needs an event"))?;
                let payload = hook_payload(name, parts.next());
                // By the way a real hook's word comes: cut down, then read.
                let event = protocol::slim_hook_payload(payload.as_bytes())
                    .and_then(|slim| HookEvent::from_payload(session, slim.as_bytes()))
                    .ok_or_else(|| anyhow!("hook '{arg}' is no event"))?;
                workspace.apply_hook(&event);
            }
            "age" => {
                // age:<session>:<seconds> pretends the session entered its
                // status that long ago.
                let (session, secs) = arg
                    .split_once(':')
                    .ok_or_else(|| anyhow!("age:<session>:<secs>"))?;
                workspace.backdate(session.parse()?, Duration::from_secs_f32(secs.parse()?));
            }
            "limits" => {
                // limits:<session>:<window>=<percent>[@<seconds to its
                // reset>],…[:<seconds ago>] has the session report those
                // usage windows, as Claude Code does for a subscription
                // (none at all, as it does before its first answer). They
                // are read as a report from the status-line helper is, so
                // whatever is out of bounds is treated as it would be.
                let mut parts = arg.splitn(3, ':');
                let session = parts
                    .next()
                    .unwrap_or("")
                    .parse()
                    .context("limits session")?;
                let windows = parts
                    .next()
                    .ok_or_else(|| anyhow!("limits needs windows"))?;
                let limits = windows
                    .split(',')
                    .filter(|window| !window.is_empty())
                    .map(|window| {
                        let (name, used) = window
                            .split_once('=')
                            .ok_or_else(|| anyhow!("limits:<session>:<window>=<percent>,…"))?;
                        let (used, left) = match used.split_once('@') {
                            Some((used, left)) => (used, Some(left.parse::<f64>()?)),
                            None => (used, None),
                        };
                        Ok(json!({ "name": name, "used": used.parse::<f64>()?, "resets_in": left }))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let report = json!({ "hook_event_name": STATUS_EVENT, "limits": limits });
                let limits = HookEvent::from_payload(session, report.to_string().as_bytes())
                    .and_then(|event| event.status)
                    .map(|status| status.limits)
                    .unwrap_or_default();
                let ago = parts
                    .next()
                    .map(str::parse::<u64>)
                    .transpose()?
                    .unwrap_or(0);
                if !workspace.report_limits(session, limits, Duration::from_secs(ago)) {
                    bail!("limits: no session {session}");
                }
            }
            "status" => {
                // status:<session>:<field>=<value>,… has the session report
                // a status line with those in it and nothing else, to put
                // it in a state of billing: `auth` is how the helper says
                // it is signed in (Claude Code's word for it, or the
                // helper's `key_declined`), `subscribed_before=true` that
                // it was on a subscription earlier, `billing` what the
                // helper worked out (plan, credits or api), `cost` what the
                // session has cost in dollars, and any other field a usage
                // window with the percent of it used. Read as a report from
                // the status-line helper is.
                let (session, fields) = arg
                    .split_once(':')
                    .ok_or_else(|| anyhow!("status:<session>:<field>=<value>,…"))?;
                let session = session.parse().context("status session")?;
                let mut report = json!({ "hook_event_name": STATUS_EVENT });
                let mut limits = Vec::new();
                for field in fields.split(',').filter(|field| !field.is_empty()) {
                    let (name, value) = field
                        .split_once('=')
                        .ok_or_else(|| anyhow!("status:<session>:<field>=<value>,…"))?;
                    match name {
                        // (And what its label says of it: `model`, `effort`
                        // and `session_name` as words, `rc=true` that
                        // remote control is on.)
                        "auth" | "billing" | "model" | "effort" | "session_name" => {
                            report[name] = json!(value);
                        }
                        "subscribed_before" | "rc" => report[name] = json!(value == "true"),
                        "cost" => report[name] = json!(value.parse::<f64>()?),
                        // What Claude Code calls the conversation, by
                        // its shorter name here too (it may have no comma
                        // in it).
                        "name" => report["session_name"] = json!(value),
                        // How full the conversation is: the percentage
                        // Claude Code gives, the model's window and the
                        // tokens in the conversation, from which the cap
                        // beside the meter is worked out.
                        "context" | "context_size" | "context_tokens" => {
                            report[name] = json!(value.parse::<f64>()?);
                        }
                        // And what the helper read the window to be set
                        // to, where the session runs (see
                        // `window::Word::from_step`).
                        protocol::WINDOW_SET => {
                            let word = crate::window::Word::from_step(value)
                                .ok_or_else(|| anyhow!("status: '{value}' says no window"))?;
                            report[name] = word.to_json();
                        }
                        window => {
                            limits.push(json!({ "name": window, "used": value.parse::<f64>()? }));
                        }
                    }
                }
                if !limits.is_empty() {
                    report["limits"] = json!(limits);
                }
                let event = HookEvent::from_payload(session, report.to_string().as_bytes())
                    .ok_or_else(|| anyhow!("status '{arg}' is no report"))?;
                workspace.apply_hook(&event);
            }
            "activate" => workspace.activate(arg.parse()?),
            // adjutant:open[:WxH[:SCALE]] opens Adjutant's window, that many points
            // large on a display of that scale, or gives it that size if it is open;
            // adjutant:close closes it as its close button does; adjutant:show is
            // its key; adjutant:made-up has made-up machines to choose from, and
            // adjutant:press:BUTTON presses the button that `dump` calls so. (It must
            // be on: "adjutant": true in the config, and what it has to show is made
            // up: HEXCODE_ADJUTANT=usual, nothing, unconnected, crowded or long.) on:adjutant
            // has the steps that type and point be for its window.
            "adjutant" => match arg.split_once(':').unwrap_or((arg, "")) {
                ("open", rest) => {
                    let (size, on) = windows.adjutant_first;
                    let mut parts = rest.splitn(2, ':');
                    let size = match parts.next().filter(|size| !size.is_empty()) {
                        Some(size) => {
                            let (w, h) = size
                                .split_once('x')
                                .ok_or_else(|| anyhow!("adjutant:open[:<w>x<h>[:<scale>]]"))?;
                            (w.parse()?, h.parse()?)
                        }
                        None => size,
                    };
                    let on = parts.next().map(str::parse).transpose()?.unwrap_or(on);
                    workspace.pump();
                    windows.adjutant(&mut workspace, size, on, false)?;
                    if windows.adjutant.is_none() {
                        bail!("adjutant:open: it is not switched on");
                    }
                    run_for(&mut workspace, &mut windows, Duration::from_millis(60))?;
                }
                ("close", _) => workspace.close_adjutant(),
                _ => {
                    run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                    workspace.adjutant_step(arg)?;
                    run_for(&mut workspace, &mut windows, Duration::from_millis(40))?;
                }
            },
            // about:… is the About screen (see `Offscreen::step`), and
            // shot:about:FILE a picture of it. Nothing of it is ever heard.
            "about" => Offscreen::step(&mut windows.about, workspace.gpu(), arg)?,
            // drop:X,Y:PATH[|PATH...] drops files on the window at a point
            // (drop::PATH with no point: wherever the pointer is not
            // known to be).
            "drop" => {
                let (at, paths) = arg
                    .split_once(':')
                    .ok_or_else(|| anyhow!("drop:<x>,<y>:<path>"))?;
                let at = match at.split_once(',') {
                    Some((x, y)) => Some((x.parse::<f32>()? * scale, y.parse::<f32>()? * scale)),
                    None => None,
                };
                let paths = paths.split('|').map(std::path::PathBuf::from).collect();
                workspace.drop_files_in(aim, at, paths);
            }
            // The window going out of use and coming back into it
            // (another app is in front), and out of sight and back
            // (covered whole, or minimized).
            // (window:pop:ID:… is the same of that session's own window.)
            "window" => {
                let (win, what) = match arg.strip_prefix("pop:").map(|rest| rest.split_once(':')) {
                    Some(Some((session, what))) => (Win::Pop(parse_session(session)?), what),
                    Some(None) => bail!("window:pop:<session>:unfocused|focused|hidden|shown"),
                    None => match arg.strip_prefix("adjutant:") {
                        Some(what) => (Win::Adjutant, what),
                        None => (Win::Main, arg),
                    },
                };
                // (window:pop:ID:WxH[:SCALE] is its being dragged to that
                // size, in points, or to a display of that scale; and
                // window:WxH the main window's being dragged to that
                // size.)
                let size = what
                    .split_once('x')
                    .and_then(|(w, rest)| Some((w.parse::<f32>().ok()?, rest)));
                if let (Win::Main, Some((w, h))) = (win, size) {
                    let h = h.parse::<f32>()?;
                    let viewport = (
                        (w * main_scale).round() as u32,
                        (h * main_scale).round() as u32,
                    );
                    let (target, view) = offscreen_target(workspace.gpu(), viewport);
                    windows.main = (target, view, viewport);
                    // (A new picture to draw in, with nothing in it yet.)
                    workspace.forget_shown();
                    let inset = (windows.top_inset * main_scale).round();
                    workspace.set_viewport(viewport, main_scale, inset)?;
                } else if let (Win::Pop(session), Some((w, rest))) = (win, size) {
                    let (h, on) = match rest.split_once(':') {
                        Some((h, on)) => (h.parse::<f32>()?, Some(on.parse::<f32>()?)),
                        None => (rest.parse::<f32>()?, None),
                    };
                    let Some(pop) = windows.pops.iter_mut().find(|pop| pop.session == session)
                    else {
                        bail!("window: session {session} is not in a window of its own");
                    };
                    pop.scale = on.unwrap_or(pop.scale);
                    pop.viewport = (
                        (w * pop.scale).round() as u32,
                        (h * pop.scale).round() as u32,
                    );
                    (pop.target, pop.view) = offscreen_target(workspace.gpu(), pop.viewport);
                    let inset = if pop.full {
                        0.0
                    } else {
                        (windows.top_inset * pop.scale).round()
                    };
                    workspace.set_viewport_in(win, pop.viewport, pop.scale, inset)?;
                } else if let (Win::Pop(session), "full" | "windowed") = (win, what) {
                    // (window:pop:ID:full is its filling its screen, where
                    // no title bar lies over its content, at the size it
                    // has; window:pop:ID:windowed is its being a window
                    // again.)
                    let Some(pop) = windows.pops.iter_mut().find(|pop| pop.session == session)
                    else {
                        bail!("window: session {session} is not in a window of its own");
                    };
                    pop.full = what == "full";
                    let inset = if pop.full {
                        0.0
                    } else {
                        (windows.top_inset * pop.scale).round()
                    };
                    workspace.set_viewport_in(win, pop.viewport, pop.scale, inset)?;
                } else {
                    match what {
                        "unfocused" => windows.unfocus(&mut workspace, win),
                        "focused" => workspace.set_focused_in(win, true),
                        "hidden" => workspace.set_visible_in(win, false),
                        "shown" => workspace.set_visible_in(win, true),
                        _ => bail!("window:[pop:<session>:]unfocused|focused|hidden|shown"),
                    }
                }
            }
            // pet:CLIP plays one of the pet's clips, pet:say:TEXT has it
            // say something, pet:winter has it say a winter line as it
            // would now (pet:winter:N its Nth, pet:winter:KIND one of that
            // kind, such as storm, deep or dark, whatever the weather), and
            // pet:click clicks it.
            "pet" => workspace.pet_command(arg)?,
            // snow:seed:N has the weather of a seed, snow:at:SECONDS puts
            // it where it has snowed that far, and snow:light, usual,
            // heavy, building, storm and easing at the next moment it is
            // that: a fall that has been so for a while, a storm a second
            // before its wind rises, at its height, or a second before it
            // thins.
            "snow" => workspace.snow_command(arg)?,
            // options:open opens the session-options panel for the focused
            // session (options:open:ID for another), options:set:NAME=VALUE,…
            // sets rows of the panel that is open, however it was opened
            // (rc and skip are on or off; mode, model, effort and
            // autocompact take a value the row offers, or default), and
            // options:go presses its button.
            "options" => workspace.session_options_command_in(aim, arg)?,
            // update:ready has an update downloaded and waiting to go in,
            // as far as the app can tell (nothing is downloaded and
            // nothing is ever put in), and update:click is the user
            // saying not to wait: dump says whether it is due to go in.
            "update" => workspace.update_command(arg)?,
            // santa:fly sets the sleigh out across the window now,
            // santa:at:FRACTION keeps it that far along its way (0 is
            // just out of sight on the left, 1 on the right) for a
            // picture, and santa:off puts it away; `:SEED` after either
            // of the first two is which way it goes. Where it cannot fly
            // (not the season, Snow off, a window too small or not seen)
            // those two are errors. santa:clock:SEED has it fly by the
            // clock from then on, as it does in the app, at the moments
            // that seed gives: and as in the app, about one of those
            // flights in two lets a present go.
            "santa" => workspace.santa_command(arg)?,
            // day:eve has it be Christmas Eve from then on, whatever the
            // clock says (in season, with Snow on, the sleigh then comes
            // every five minutes by the clock, santa:clock, and its first
            // reindeer's nose glows), day:ordinary an ordinary day, and
            // day:MM-DD the day that date is: day:12-21, day:12-22 and
            // day:12-23 the three before the Eve, when it comes every
            // thirty, twenty and fifteen minutes.
            // day:clock:MM-DD:HH:MM:SS has it go by a clock that says that
            // now and goes on from there, as the app goes by its own (the
            // sleigh too, with santa:clock). Any of them but ordinary says
            // the date for Valentine's too (day:02-14, or day:clock:
            // 02-15:23:59:55 to see it end), which it can only be where
            // it is not the winter: give a test HEXCODE_MONTH=2.
            "day" => workspace.day_command(arg)?,
            // present:fly sets the sleigh out with a present to let go on
            // its way, and present:fall:FRACTION keeps one that much of
            // the way through its fall for a picture (`:SEED` after either
            // is which way the sleigh goes, `:DESIGN` after that which of
            // the six presents it is, 1 to 6, `:ALONG` after that how
            // far along its way the sleigh lets it go, and `:floats` or
            // `:lands` after that which it does). present:rest puts
            // one at rest on the focused session's window, present:rest:ID on
            // that session's, present:rest:bottom at the bottom of the
            // app's window, present:rest:air:X,Y floating there, and
            // present:rest:at:X,Y wherever it is told,
            // over whatever is there (`:DESIGN` after any of them), each in
            // place of any there are; present:add and the same after it
            // put one more beside those there are, clear of them (up to
            // three). present:open opens the first at rest as a click does
            // (present:open:MS keeps its opening that far in, and the card
            // beside a gift had for the first time),
            // present:gift:GIFT[:BURST] has the next one opened hold that
            // gift and open with that burst, present:send clicks away the
            // gift that is out, present:age:SECONDS has them lain there
            // that much longer, present:wiggle has each at rest make a move
            // now (`:MOVE` after it which: rock, lid, bounce or glint; and
            // `:FRACTION` after that keeps it that far through it), and
            // present:off takes them away.
            // No present ever comes in a test that did not ask for one,
            // or for the flights the clock gives (santa:clock). Where a
            // present can be is only looked for while there is one to
            // place, so a frame that looks is drawn first.
            "present" => {
                workspace.survey_for_present();
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                workspace.present_command(crate::santa::present::Kind::Present, arg)?;
            }
            // The same of a Christmas cookie: cookie:fly, cookie:fall:FRACTION,
            // cookie:rest, cookie:add (up to three in all), cookie:age:SECONDS,
            // cookie:wiggle and cookie:off are as they are for a present, but
            // that a cookie is told by its number, 1 to 24, or its name
            // (gingerbread-man); cookie:eat eats the first at rest as a click
            // does (cookie:eat:MS keeps it that far eaten).
            "cookie" => {
                workspace.survey_for_present();
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                workspace.present_command(crate::santa::present::Kind::Cookie, arg)?;
            }
            // The same of what is let go at Valentine's: parcel:rest, parcel:add,
            // parcel:age:SECONDS, parcel:wiggle, parcel:send and parcel:off as
            // they are for a present, a parcel being told by its name (arrow,
            // letter, box, bag or card); parcel:open[:MS] opens the first,
            // parcel:sweet:SWEET has that in the next one opened (1 to 30, or a
            // name such as jam-tart), and parcel:card has the pet offer its
            // valentine again. caller:cupid, caller:pigeon and caller:balloon
            // with caller:burst are how they come by themselves.
            "parcel" => {
                workspace.survey_for_present();
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                workspace.present_command(crate::santa::present::Kind::Parcel, arg)?;
            }
            // drift:after:SECONDS puts the snow where the next storm ended
            // that long ago: what the storm left lying, then (ten seconds
            // on) the plow, then the thaw.
            "drift" => workspace.drift_command(arg)?,
            // settings:achievements opens the settings at the page of
            // things had; settings:point:N points at its Nth place, counted
            // through the gifts and then the cookies.
            // settings:themes opens them at the page of themes, where
            // settings:point:N points at the Nth row in sight.
            // settings:edit:NAME and settings:copy:NAME open the editor of
            // a theme of one's own on that theme, settings:row:ROW puts
            // its focus on a row, settings:panel:#RRGGBB and
            // settings:panel:closed stand in for the colour panel (which
            // never opens here), settings:save is ⌘S, and
            // settings:delete:NAME deletes a theme of one's own.
            "settings" => workspace.settings_command(arg)?,
            // theme:NAME writes the theme into the settings as choosing
            // it does (custom:NAME for one of one's own): the terminals
            // take it at the next frame.
            "theme" => workspace.theme_command(arg)?,
            // changes:open opens the panel with a project's files and
            // changes (changes:open:ID, session ID's), changes:close shuts
            // it, changes:file:PATH is a click on a file or a folder of its
            // list, changes:back the app being come back to, and
            // changes:print prints what it says. changes:settle[:MS] waits
            // until nothing about any project's changes is being read, or
            // that long (20 seconds, unless told).
            "changes" => match arg.split_once(':').unwrap_or((arg, "")) {
                ("settle", most) => {
                    let most = if most.is_empty() {
                        20_000
                    } else {
                        most.parse()?
                    };
                    let until = Instant::now() + Duration::from_millis(most);
                    let moment = Duration::from_millis(30);
                    run_for(&mut workspace, &mut windows, moment)?;
                    while workspace.changes_reading() && Instant::now() < until {
                        run_for(&mut workspace, &mut windows, moment)?;
                    }
                    run_for(&mut workspace, &mut windows, moment)?;
                }
                _ => workspace.changes_step(arg)?,
            },
            // menu:settings is Settings… chosen from the app's menu, from
            // where the app hears of it: the main window comes forward
            // with the settings open (open already, they stay so).
            "menu" => match arg {
                "settings" => workspace.settings_from_menu(),
                _ => bail!("menu:settings"),
            },
            // plow:go sends the plow across the bottom now, plow:at:FRACTION
            // keeps it that far along for a picture, and plow:off puts it
            // away. Where it cannot drive (not the season, Snow off, a
            // window not seen, no room under the sessions' windows) the
            // first two are errors. plow:due[:SECONDS] puts the snow a
            // little short of the moment it next sets out by itself: after
            // the storm now on or just over, if its plow is still to come,
            // and otherwise after the next one.
            "plow" => workspace.plow_command(arg)?,
            // lights:on hangs the string lights whatever the season and
            // the snow switch (in a development build), lights:off takes
            // them down and lights:auto leaves them to those again;
            // lights:at:SECONDS puts their clock at that moment, and
            // lights:flicker[:N] has a bulb of the last frame's strand
            // flicker now (the Nth from the left, from 0; the middle one).
            "lights" => workspace.lights_command(arg)?,
            // valentine:seen:SECONDS puts the clock of what the window is
            // dressed up with at Valentine's there (petals come in spells
            // by it, the first after six seconds), and valentine:aglow:N,N
            // has those of its paper hearts be aglow (auto: as its clock has
            // it). Errors out of the season (give a test HEXCODE_MONTH=2).
            "valentine" => workspace.valentine_command(arg)?,
            // caller:cupid, caller:balloon, caller:pigeon, caller:lovebirds,
            // caller:hedgehogs, caller:swans and caller:bee (each [:SEED])
            // send one of those who call at Valentine's out now;
            // caller:at:FRACTION keeps it that far through its visit, for a
            // picture; caller:burst bursts the balloon; caller:off sends
            // whoever is there away. caller:due:KIND[:SEED] has one fall due,
            // to come when it is its turn, caller:pause:SECONDS has the pause
            // after the last end then, and caller:clock has them come by the
            // clock, as in the app. Errors where none can come.
            "caller" => {
                workspace.survey_for_callers();
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                workspace.caller_command(arg)?;
            }
            // dock:icon:PATH writes the picture the app gives the Dock
            // while its icon wears its hat, as a PNG.
            "dock" => println!("{}", crate::dock::command(arg)?),
            // perch:bird[:SEED] sends a bird to sit on a window's edge now
            // (a robin or a cardinal, as the seed has it; perch:robin and
            // perch:cardinal that one), perch:elf[:SEED[:left|right|top]]
            // has the elf peek from behind a window, and perch:owl[:SEED]
            // sends the owl, whatever the hour. perch:at:FRACTION keeps
            // the one sent last at that point of its visit for a picture,
            // perch:off sends them away, and perch:due[:SECONDS] has them
            // come by the clock, the next that many seconds from now. They
            // come to the window as a frame finds it, so one is drawn first.
            "perch" => {
                workspace.survey_for_perch();
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                workspace.perch_command(arg)?;
            }
            // runner:reindeer, runner:penguins, runner:chase,
            // runner:carols, runner:fox (only in a storm's deep bank) and
            // runner:snowball (only where a layer of snow lies) set one of
            // the visitors out along the bottom
            // now (`:SEED` after it is which way it goes, and the rest a
            // seed gives), runner:at:FRACTION keeps the one under way that
            // far through it for a picture, and runner:off puts it away.
            // runner:due says when
            // the next is due by the clock; runner:due:SECONDS has them
            // come by the clock, as in the app, the next that many seconds
            // from now; runner:due:fox[:SECONDS] (or due:snowball) puts the
            // snow that many seconds of fall before the next fox (or
            // snowball). Where none can come the first six are errors.
            "runner" => {
                if let Some(line) = workspace.runner_command(arg)? {
                    println!("{line}");
                }
            }
            // snowman:mound|ball|two|head|coal|carrot|arms|scarf has the
            // snowman in the corner built that far, whatever the weather
            // (`:hat` after one with a head, with its hat; snowman:finished
            // is the scarf and the hat); snowman:slumped|tilted|heap has it
            // melted that far; snowman:none has nothing of it, and
            // snowman:auto leaves it to the weather again; snowman:next:PHASE
            // puts the snow where its own life next comes to that phase
            // (waiting, building, finished, thawing or gone).
            // Where there can be none, a look asked for is an error.
            "snowman" => workspace.snowman_command(arg)?,
            // power:low is a Mac in Low Power Mode, and power:usual one that is not.
            "power" => {
                crate::power::set(match arg {
                    "low" => true,
                    "usual" => false,
                    _ => bail!("power:low|usual"),
                });
                workspace.pump();
            }
            // turn:due:KIND[:SEED] has one of the winter's visitors fall
            // due now, as its timetable would have it: it sets out when
            // it is its turn, at once if nothing is on and no pause runs
            // (sleigh, plow, bird, elf, owl, reindeer, penguins, chase,
            // carols, fox or snowball).
            // The steps that set one out at once (santa:fly, plow:go,
            // perch:bird, runner:reindeer and the like) do not wait for
            // a turn, but what they set out is on, and nothing is let go
            // under it. turn:pause:SECONDS has the pause that runs end
            // that many seconds from now, and turn:off empties the queue.
            // dump says who is on, who waits and how long, when the pause
            // ends and what falls due next.
            "turn" => workspace.turn_command(arg)?,
            "move" => {
                let (x, y) = arg.split_once(',').ok_or_else(|| anyhow!("move:<x>,<y>"))?;
                workspace.mouse_move_in(aim, x.parse::<f32>()? * scale, y.parse::<f32>()? * scale);
            }
            "drag" => {
                // drag:<x1>,<y1>,<x2>,<y2> presses, moves and releases.
                let n: Vec<f32> = arg
                    .split(',')
                    .map(|v| v.parse::<f32>().map(|v| v * scale))
                    .collect::<std::result::Result<_, _>>()
                    .context("drag:<x1>,<y1>,<x2>,<y2>")?;
                let [x1, y1, x2, y2] = n[..] else {
                    bail!("drag:<x1>,<y1>,<x2>,<y2>");
                };
                workspace.mouse_move_in(aim, x1, y1);
                workspace.mouse_button_in(aim, MouseButton::Left, true);
                workspace.mouse_move_in(aim, (x1 + x2) / 2.0, (y1 + y2) / 2.0);
                workspace.mouse_move_in(aim, x2, y2);
                workspace.mouse_button_in(aim, MouseButton::Left, false);
            }
            "press" => {
                // press:<x>,<y> holds the button down there, for a drag in
                // steps: press, move, wait, release.
                // (With no place given, where the pointer is.)
                if !arg.is_empty() {
                    let (x, y) = arg
                        .split_once(',')
                        .ok_or_else(|| anyhow!("press[:<x>,<y>]"))?;
                    workspace.mouse_move_in(
                        aim,
                        x.parse::<f32>()? * scale,
                        y.parse::<f32>()? * scale,
                    );
                }
                workspace.mouse_button_in(aim, MouseButton::Left, true);
            }
            "release" => workspace.mouse_button_in(aim, MouseButton::Left, false),
            "scroll" | "wheel" => {
                // scroll:<x>,<y>,<dy> scrolls what is at a point by so many
                // points, as two fingers on a trackpad do (positive is
                // towards the bottom); wheel:<x>,<y>,<n> turns a mouse
                // wheel there by so many notches.
                let n: Vec<f32> = arg
                    .split(',')
                    .map(str::parse)
                    .collect::<std::result::Result<_, _>>()
                    .with_context(|| format!("{verb}:<x>,<y>,<amount>"))?;
                let [x, y, amount] = n[..] else {
                    bail!("{verb}:<x>,<y>,<amount>");
                };
                workspace.mouse_move_in(aim, x * scale, y * scale);
                if verb == "scroll" {
                    workspace.scroll_in(aim, amount * scale);
                } else {
                    workspace.wheel_in(aim, amount);
                }
            }
            // click:<x>,<y> is a click as the system sends one: the
            // pointer's move to the place and the press, with no picture
            // drawn between the two, then the release. (So nothing that
            // only appears when the pointer comes near can be pressed by
            // it: for that, move there, wait, and click.) rclick is the
            // same with the right button.
            "click" | "rclick" => {
                let (x, y) = arg
                    .split_once(',')
                    .ok_or_else(|| anyhow!("{verb}:<x>,<y>"))?;
                let button = if verb == "rclick" {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                };
                workspace.mouse_move_in(aim, x.parse::<f32>()? * scale, y.parse::<f32>()? * scale);
                workspace.mouse_button_in(aim, button, true);
                workspace.mouse_button_in(aim, button, false);
            }
            // press and release work the left button where the pointer is;
            // mods:shift+cmd holds modifiers down for what follows (mods:
            // lets them go).
            "mods" => {
                let mods = parse_mods(arg)?;
                windows.heard(aim, mods);
                workspace.set_mods_in(aim, mods);
            }
            // shot:pop:ID:FILE is a picture of that session's own window
            // (shot:pop:FILE of the first there is).
            "shot" => {
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                if let Some(file) = arg.strip_prefix("about:") {
                    let Some(about) = &windows.about else {
                        bail!("shot:about: it is not open");
                    };
                    let (w, h, rgba) = about.pixels(workspace.gpu())?;
                    save_png(Path::new(file), w, h, &rgba)?;
                    continue;
                }
                if let Some(file) = arg.strip_prefix("adjutant:") {
                    let Some((target, _, viewport, _)) = &windows.adjutant else {
                        bail!("shot:adjutant: its window is not open");
                    };
                    let rgba = gpu::read_texture(workspace.gpu(), target)?;
                    save_png(Path::new(file), viewport.0, viewport.1, &rgba)?;
                    continue;
                }
                match arg.strip_prefix("pop:") {
                    None => {
                        let (target, _, viewport) = &windows.main;
                        let rgba = gpu::read_texture(workspace.gpu(), target)?;
                        save_png(Path::new(arg), viewport.0, viewport.1, &rgba)?;
                    }
                    Some(rest) => {
                        let named = rest.split_once(':').and_then(|(session, file)| {
                            let session = session.parse::<SessionId>().ok()?;
                            let pop = windows.pops.iter().find(|pop| pop.session == session)?;
                            Some((pop, file))
                        });
                        let (pop, file) = match named {
                            Some(found) => found,
                            None => match windows.pops.first() {
                                Some(pop) => (pop, rest),
                                None => bail!("shot:pop: no session is in a window of its own"),
                            },
                        };
                        let rgba = gpu::read_texture(workspace.gpu(), &pop.target)?;
                        save_png(Path::new(file), pop.viewport.0, pop.viewport.1, &rgba)?;
                    }
                }
            }
            "record" => {
                // record:<file>:<ms> adds that long to a film of the
                // window: raw RGBA frames, thirty a second, one after
                // another in the file (see scripts/demos.sh). With a
                // session in a window of its own, a film of that window
                // is made beside it, of the same frames: <file>.pop<ID>.
                let (file, ms) = arg
                    .rsplit_once(':')
                    .ok_or_else(|| anyhow!("record:<file>:<ms>"))?;
                let open = |file: &str| {
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(file)
                        .with_context(|| format!("open {file}"))
                };
                let mut film = open(file)?;
                let mut films = Vec::new();
                for pop in &windows.pops {
                    films.push((pop.session, open(&format!("{file}.pop{}", pop.session))?));
                }
                let frame = Duration::from_micros(1_000_000 / 30);
                let frames = ms.parse::<u64>()? * 30 / 1000;
                let mut due = Instant::now();
                for _ in 0..frames.max(1) {
                    workspace.pump();
                    windows.serve(&mut workspace)?;
                    windows.render(&mut workspace)?;
                    workspace.render(&windows.main.1)?;
                    let rgba = gpu::read_texture(workspace.gpu(), &windows.main.0)?;
                    std::io::Write::write_all(&mut film, &rgba)?;
                    for (session, film) in &mut films {
                        if let Some(pop) = windows.pops.iter().find(|pop| pop.session == *session) {
                            let rgba = gpu::read_texture(workspace.gpu(), &pop.target)?;
                            std::io::Write::write_all(film, &rgba)?;
                        }
                    }
                    due += frame;
                    thread::sleep(due.saturating_duration_since(Instant::now()));
                }
            }
            "texture" => {
                run_for(&mut workspace, &mut windows, Duration::ZERO)?;
                match workspace.read_active_texture()? {
                    Some((w, h, rgba)) => save_png(Path::new(arg), w, h, &rgba)?,
                    None => bail!("no active session to capture"),
                }
            }
            "sh" => {
                // sh:<command> runs a command with sh and waits for it:
                // for a test to change something around the app, such as
                // cutting a stand-in connection to another machine.
                let status = std::process::Command::new("/bin/sh")
                    .args(["-c", arg])
                    .stdin(std::process::Stdio::null())
                    .status()
                    .with_context(|| format!("run sh -c {arg:?}"))?;
                if !status.success() {
                    bail!("sh:{arg} failed ({status})");
                }
            }
            "frames" => {
                // frames:<ms> runs for that long as the window does: a
                // frame when something arrives, while something moves, or
                // when one is due, and none in between. Says how many
                // were drawn, to see what a state costs to show.
                // Each window of a session's own is counted apart: it
                // is drawn when its session prints or what it says of
                // the session changes, and when its own frame is due.
                let end = Instant::now() + Duration::from_millis(arg.parse()?);
                let mut frames = 0u32;
                // (Those that came out the same as the one before, and so
                // were not drawn again.)
                let mut same = 0u32;
                let mut due = Some(Instant::now());
                let mut adjutant = (0u32, due.filter(|_| windows.adjutant.is_some()));
                // (One that cannot be seen is not drawn to begin with
                // either: nothing asks for it.)
                let mut pops: Vec<(SessionId, u32, Option<Instant>)> = windows
                    .pops
                    .iter()
                    .map(|pop| {
                        let seen = workspace.popout_seen(pop.session);
                        (pop.session, 0, due.filter(|_| seen))
                    })
                    .collect();
                while Instant::now() < end {
                    let arrived = workspace.pump();
                    if let Some(at) = workspace.previews_due() {
                        due = Some(due.map_or(at, |due| due.min(at)));
                    }
                    windows.serve(&mut workspace)?;
                    let stale = workspace.take_redraws();
                    let now = Instant::now();
                    if arrived || stale.contains(&Win::Main) || due.is_some_and(|at| at <= now) {
                        let info = workspace.render(&windows.main.1)?;
                        frames += 1;
                        same += u32::from(!info.drawn);
                        due = if info.animating {
                            Some(now + Duration::from_millis(16))
                        } else {
                            info.deadline
                        };
                    }
                    if let Some((_, view, ..)) = &windows.adjutant
                        && (stale.contains(&Win::Adjutant)
                            || adjutant.1.is_some_and(|at| at <= now))
                    {
                        let info = workspace.render_in(Win::Adjutant, view)?;
                        adjutant = (adjutant.0 + 1, info.deadline);
                    }
                    for (session, drawn, due) in &mut pops {
                        let Some(pop) = windows.pops.iter().find(|pop| pop.session == *session)
                        else {
                            continue;
                        };
                        if stale.contains(&Win::Pop(*session)) || due.is_some_and(|at| at <= now) {
                            let info = workspace.render_popout(*session, &pop.view)?;
                            *drawn += 1;
                            *due = if info.animating {
                                Some(now + Duration::from_millis(16))
                            } else {
                                info.deadline
                            };
                        }
                    }
                    thread::sleep(Duration::from_millis(4));
                }
                println!("frames: {frames} in {arg} ms");
                if same > 0 {
                    println!("frames the same as the one before, not drawn again: {same}");
                }
                if windows.adjutant.is_some() {
                    println!("frames: {} in {arg} ms (Adjutant's window)", adjutant.0);
                }
                for (session, drawn, _) in pops {
                    println!("frames: {drawn} in {arg} ms (session {session}'s own window)");
                }
            }
            "dump" => {
                for line in workspace.describe() {
                    println!("{line}");
                }
                println!("{}", workspace.describe_font());
                // The connections shared with other machines.
                for line in crate::remote::link::dump() {
                    println!("connection to {line}");
                }
                // What would have gone to the system clipboard. Tests never
                // touch the real one.
                workspace.pump();
                if let Some(text) = workspace.take_clipboard() {
                    println!("clipboard: {text:?}");
                }
                // Nor does a picture copied in the viewer go there.
                if let Some(copy) = workspace.take_picture_copy() {
                    let forms: Vec<String> = (copy.forms.iter())
                        .map(|(kind, bytes)| format!("{kind} ({} bytes)", bytes.len()))
                        .collect();
                    println!(
                        "clipboard picture: {:?} {}x{} as {}",
                        copy.name,
                        copy.size.0,
                        copy.size.1,
                        forms.join(" and ")
                    );
                }
                // What the system would have been told of sessions that
                // wait unseen, since the last dump.
                tell(&mut workspace);
                for line in told.borrow_mut().drain(..) {
                    println!("{line}");
                }
                println!("waiting unseen: {}", workspace.unseen());
                // What an input method is composing, and where the
                // system's windows for typing would go.
                for line in workspace.describe_composing() {
                    println!("{line}");
                }
                // The app's own dictation: how far one has got, its panel
                // and buttons, and what it typed.
                for line in workspace.describe_dictation() {
                    println!("{line}");
                }
                if workspace.take_title_double_click() {
                    println!("title bar: double-clicked");
                }
                // What was done with windows since the last dump, and
                // which one the steps are for if not the main one.
                windows.serve(&mut workspace)?;
                for line in windows.log.drain(..) {
                    println!("{line}");
                }
                for line in workspace.describe_adjutant_window() {
                    println!("{line}");
                }
                for session in workspace.popouts() {
                    if workspace.take_title_double_click_in(Win::Pop(session)) {
                        println!("title bar: double-clicked (session {session}'s own window)");
                    }
                }
                match windows.aim {
                    Win::Pop(session) => {
                        println!("steps are for: session {session}'s own window");
                    }
                    Win::Adjutant => println!("steps are for: Adjutant's window"),
                    Win::Main => {}
                }
                // Links that were clicked. Tests never open one: nothing
                // here starts a browser.
                for target in workspace.take_links() {
                    println!("opened: {target}");
                }
                // Nor an editor: what would have been run is said.
                let (files, editor) = workspace.take_files();
                for file in files {
                    let command = file.real().and_then(|(file, is_dir)| {
                        links::open_command(&file, is_dir, editor.as_deref(), "SHELL")
                    });
                    println!("opened file: {}", command.unwrap_or_default().join(" "));
                }
            }
            other => bail!("unknown step '{other}'"),
        }
        windows.serve(&mut workspace)?;
        tell(&mut workspace);
    }
    // As at quit: remembered sessions on other machines carry on, the
    // rest are ended before leaving.
    workspace.shutdown();
    drop(workspace);
    crate::remote::wait_for_endings(Duration::from_secs(4));
    crate::pty::wait_for_children(Duration::from_secs(2));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_can_press_a_function_key() {
        let all = [
            Key::F1,
            Key::F2,
            Key::F3,
            Key::F4,
            Key::F5,
            Key::F6,
            Key::F7,
            Key::F8,
            Key::F9,
            Key::F10,
            Key::F11,
            Key::F12,
            Key::F13,
            Key::F14,
            Key::F15,
            Key::F16,
            Key::F17,
            Key::F18,
            Key::F19,
            Key::F20,
        ];
        for (n, key) in (1..).zip(all) {
            let input = parse_key(&format!("f{n}")).unwrap();
            assert_eq!((input.key, input.text), (key, None), "f{n}");
        }
        let held = parse_key("ctrl+f5:release").unwrap();
        assert_eq!(held.key, Key::F5);
        assert_eq!((held.mods, held.action), (Mods::CTRL, KeyAction::Release));
        // F by itself is the letter, and there is no other.
        assert_eq!(parse_key("cmd+f").unwrap().key, Key::F);
        for none in ["f0", "f21", "f1x"] {
            assert!(parse_key(none).is_err(), "{none}");
        }
    }
}
