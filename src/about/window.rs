//! The About screen's window: opened from the menu, closed with Esc, Cmd+W or
//! its button, and with it goes all that was made for it, pictures, sound and
//! threads. It is no window of the workspace's (`popout::Win`): it shows
//! nothing of it, and nothing done in it is for a session.
//!
//! It is drawn `PICTURES` times a second while it can be seen, and half as
//! often in Low Power Mode. Covered whole,
//! minimized or closed it is not drawn, and the tune is not played.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use objc2::{msg_send, rc::Retained, runtime::AnyClass, runtime::AnyObject};
use winit::{
    dpi::{LogicalSize, PhysicalSize},
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    platform::macos::WindowAttributesExtMacOS,
    window::{CursorIcon, Window, WindowButtons, WindowId},
};

use super::{
    PAGE, PICTURES, POINTS, Screen, Spot,
    music::{Music, Tune},
};
use crate::{
    gpu::{Gpu, about::SIZE},
    keymap,
    pictures::film::sound::Speakers,
    popout,
    session::{Key, KeyAction, KeyInput, Mods},
};

/// The file beside the session list that is there while the tune is turned
/// off.
const QUIET_FILE: &str = "about-quiet";

/// How many pictures a second there are in Low Power Mode.
const SPARING: f64 = PICTURES / 2.0;

/// What the app is to do about something that happened in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    /// It closes: by this key, if by one.
    Close(Option<Key>),
    Quit,
    Settings,
    Open(&'static str),
}

pub struct About {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    screen: Screen,
    music: Option<Music>,
    /// Where it is remembered that the tune is off, if anything is.
    file: Option<PathBuf>,
    mods: Mods,
    visible: bool,
    hand: bool,
    /// When it is next to be drawn, and the tune looked after.
    due: Option<Instant>,
    tend: Option<Instant>,
    retry: Option<Duration>,
}

/// Whether the system is set to move no more than it has to.
fn reduced() -> bool {
    let Some(class) = AnyClass::get(c"NSWorkspace") else {
        return false;
    };
    // SAFETY: the one workspace there is, or nil, asked a yes or no.
    unsafe {
        let space: Option<Retained<AnyObject>> = msg_send![class, sharedWorkspace];
        space.is_some_and(|space| msg_send![&*space, accessibilityDisplayShouldReduceMotion])
    }
}

/// What a key does here.
fn key(input: &KeyInput) -> Option<Act> {
    let cmd = input.mods.contains(Mods::SUPER);
    match input.key {
        _ if input.action != KeyAction::Press => None,
        Key::Escape => Some(Act::Close(Some(Key::Escape))),
        Key::W if cmd => Some(Act::Close(Some(Key::W))),
        Key::Q if cmd => Some(Act::Quit),
        Key::Comma if cmd => Some(Act::Settings),
        _ => None,
    }
}

/// Whether a key turns the tune off or on: M, by the letter, wherever that is
/// on the keyboard. (Where there are other letters on it than Latin ones, the key
/// that is M elsewhere.)
fn hushes(input: &KeyInput) -> bool {
    let m =
        |typed: &str| typed.eq_ignore_ascii_case("m") || input.key == Key::M && !typed.is_ascii();
    input.typed().is_some_and(m) && input.action == KeyAction::Press
}

impl About {
    /// Make the window. `like` is how the app's other windows are drawn,
    /// `state` where small choices are kept, if they are.
    pub fn open(
        event_loop: &ActiveEventLoop,
        (instance, gpu): (&wgpu::Instance, &Gpu),
        like: &wgpu::SurfaceConfiguration,
        speakers: Option<Speakers>,
        state: Option<&Path>,
    ) -> Result<Self> {
        let attributes = Window::default_attributes()
            .with_visible(false)
            .with_title("About HexCode")
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::CLOSE | WindowButtons::MINIMIZE)
            .with_inner_size(LogicalSize::new(POINTS.0, POINTS.1));
        let window = event_loop
            .create_window(attributes)
            .context("create window")?;
        let window = Arc::new(window);
        // In the middle of its screen, a little above it.
        if let Some(screen) = window.current_monitor() {
            let (at, all, own) = (screen.position(), screen.size(), window.outer_size());
            let x = at.x + (all.width as i32 - own.width as i32) / 2;
            let y = at.y + (all.height as i32 - own.height as i32) * 2 / 5;
            window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        let surface = instance
            .create_surface(window.clone())
            .context("create surface")?;
        if !surface
            .get_capabilities(&gpu.adapter)
            .formats
            .contains(&like.format)
        {
            return Err(anyhow!("no suitable surface format"));
        }
        let PhysicalSize { width, height } = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            width: width.max(1),
            height: height.max(1),
            ..like.clone()
        };
        surface.configure(&gpu.device, &config);
        let tune = Tune::new();
        let mut screen = Screen::new(gpu, config.format, tune.clone());
        let file = state.map(|dir| dir.join(QUIET_FILE));
        screen.quiet = file.as_deref().is_some_and(Path::exists);
        screen.still = reduced();
        let mut about = Self {
            window,
            surface,
            config,
            screen,
            music: tune.map(|tune| Music::new(tune, speakers)),
            file,
            mods: Mods::empty(),
            visible: true,
            hand: false,
            due: None,
            tend: None,
            retry: None,
        };
        // (Drawn before it is shown, as the others are.)
        about.draw(gpu)?;
        about.window.set_visible(true);
        about.window.request_redraw();
        Ok(about)
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn raise(&self) {
        if self.window.is_minimized() == Some(true) {
            self.window.set_minimized(false);
        }
        self.window.focus_window();
    }

    /// When the app is to wake for it.
    pub fn wake(&self) -> Option<Instant> {
        popout::next_wake([self.due, self.tend])
    }

    /// See to what only time brings about, and to whether the tune may be
    /// heard: `hush` while something else is (a film, a dictation).
    pub fn tend(&mut self, hush: bool, now: Instant) {
        let wanted = self.visible && !self.screen.quiet && !hush;
        self.tend = (self.music.as_mut()).and_then(|m| m.tend(wanted, hush, now));
        if popout::wake_due(self.due, now) {
            self.due = None;
            self.window.request_redraw();
        }
    }

    pub fn event(&mut self, gpu: &Gpu, event: WindowEvent) -> Result<Act> {
        match event {
            WindowEvent::CloseRequested => return Ok(Act::Close(None)),
            WindowEvent::RedrawRequested => self.draw(gpu)?,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let size = self.window.inner_size();
                if size.width > 0 && size.height > 0 {
                    (self.config.width, self.config.height) = (size.width, size.height);
                    self.surface.configure(&gpu.device, &self.config);
                    self.window.request_redraw();
                }
            }
            WindowEvent::Occluded(covered) => {
                self.visible = !covered;
                self.due = None;
                if !covered {
                    self.window.request_redraw();
                }
            }
            // (Reduce motion may have been turned on or off meanwhile.)
            WindowEvent::Focused(_) => {
                self.screen.still = reduced();
                self.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => self.mods = keymap::mods(mods.state()),
            WindowEvent::KeyboardInput { event, .. } => {
                let input = keymap::key_input(&event, self.mods);
                if let Some(act) = key(&input) {
                    return Ok(act);
                }
                if hushes(&input) {
                    self.hush();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let by = SIZE.0 as f32 / self.config.width as f32;
                let at = (position.x as f32 * by, position.y as f32 * by);
                self.point(self.screen.spot(at));
            }
            WindowEvent::CursorLeft { .. } => self.point(None),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => match self.screen.hover {
                Some(Spot::Credit) => return Ok(Act::Open(PAGE)),
                Some(Spot::Sound) => self.hush(),
                None => {}
            },
            _ => {}
        }
        Ok(Act::Nothing)
    }

    fn point(&mut self, spot: Option<Spot>) {
        if spot == self.screen.hover {
            return;
        }
        self.screen.hover = spot;
        self.window.request_redraw();
        if spot.is_some() != self.hand {
            self.hand = spot.is_some();
            self.window.set_cursor(if self.hand {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            });
        }
    }

    /// Turn the tune off, or on again, and remember it.
    fn hush(&mut self) {
        self.screen.quiet = !self.screen.quiet;
        self.window.request_redraw();
        if let Some(file) = &self.file {
            keep_quiet(file, self.screen.quiet);
        }
    }

    fn draw(&mut self, gpu: &Gpu) -> Result<()> {
        use wgpu::CurrentSurfaceTexture as T;
        let now = Instant::now();
        let frame = match self.surface.get_current_texture() {
            T::Success(frame) | T::Suboptimal(frame) => frame,
            T::Outdated | T::Lost => {
                self.surface.configure(&gpu.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            // (As for the app's other windows.)
            T::Timeout => {
                let wait = popout::retry_frame(self.retry);
                (self.retry, self.due) = (Some(wait), Some(now + wait));
                return Ok(());
            }
            T::Occluded => return Ok(()),
            T::Validation => return Err(anyhow!("surface validation error")),
        };
        self.retry = None;
        let view = frame.texture.create_view(&Default::default());
        self.screen.draw(gpu, &view, self.config.width, now);
        gpu.queue.present(frame);
        // (Nothing moves in a still picture, nor in one that nobody sees.)
        let moves = self.visible && !self.screen.still;
        let most = if crate::power::look() {
            SPARING
        } else {
            PICTURES
        };
        self.due = moves.then(|| now + Duration::from_secs_f64(1.0 / most));
        Ok(())
    }
}

/// Note that the tune is off, or that it is not.
fn keep_quiet(file: &Path, quiet: bool) {
    let done = if quiet {
        let dir = file.parent().unwrap_or(file);
        std::fs::create_dir_all(dir).and_then(|()| std::fs::write(file, b""))
    } else {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    };
    if let Err(e) = done {
        log::warn!("could not note whether the tune is off: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, mods: Mods) -> KeyInput {
        KeyInput {
            key,
            mods,
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    #[test]
    fn esc_and_cmd_w_close_it_once() {
        let act = |input: &KeyInput| key(input);
        let esc = press(Key::Escape, Mods::empty());
        assert_eq!(act(&esc), Some(Act::Close(Some(Key::Escape))));
        let cmd_w = press(Key::W, Mods::SUPER);
        assert_eq!(act(&cmd_w), Some(Act::Close(Some(Key::W))));
        assert_eq!(act(&press(Key::W, Mods::empty())), None);
        assert_eq!(act(&press(Key::Q, Mods::SUPER)), Some(Act::Quit));
        let held = KeyInput {
            action: KeyAction::Repeat,
            ..esc
        };
        assert_eq!(act(&held), None);
    }

    #[test]
    fn m_is_the_letter_wherever_it_is_on_the_keyboard() {
        let types = |key, text: &str, mods| KeyInput {
            text: Some(text.to_owned()),
            ..press(key, mods)
        };
        assert!(hushes(&types(Key::M, "m", Mods::empty())));
        assert!(hushes(&types(Key::M, "M", Mods::SHIFT)));
        // On a French keyboard it is where the semicolon is on others, and a
        // comma is where it is on those.
        assert!(hushes(&types(Key::Semicolon, "m", Mods::empty())));
        assert!(!hushes(&types(Key::M, ",", Mods::empty())));
        assert!(hushes(&types(Key::M, "ь", Mods::empty())));
        assert!(!hushes(&types(Key::N, "т", Mods::empty())));
        assert!(!hushes(&types(Key::M, "m", Mods::SUPER)));
        let held = KeyInput {
            action: KeyAction::Repeat,
            ..types(Key::M, "m", Mods::empty())
        };
        assert!(!hushes(&held));
    }

    #[test]
    fn that_the_tune_is_off_is_remembered() {
        let dir = std::env::temp_dir().join(format!("hexcode-about-{}", std::process::id()));
        let file = dir.join(QUIET_FILE);
        keep_quiet(&file, true);
        keep_quiet(&file, true);
        assert!(file.exists());
        keep_quiet(&file, false);
        keep_quiet(&file, false);
        assert!(!file.exists());
        std::fs::remove_dir(&dir).unwrap();
    }
}
