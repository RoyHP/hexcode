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
    gpu::{self, Gpu, TEXTURE_FORMAT},
    hooks::HookEvent,
    links,
    protocol::{self, STATUS_EVENT},
    session::{Key, KeyAction, KeyInput, Mods, MouseButton},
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
        "space" => (Key::Space, Some(' ')),
        "up" => (Key::ArrowUp, None),
        "down" => (Key::ArrowDown, None),
        "left" => (Key::ArrowLeft, None),
        "right" => (Key::ArrowRight, None),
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

    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless target"),
        size: wgpu::Extent3d {
            width: viewport.0,
            height: viewport.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TEXTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());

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

    let run_for = |workspace: &mut Workspace, duration: Duration| -> Result<()> {
        let end = Instant::now() + duration;
        loop {
            workspace.pump();
            workspace.render(&view)?;
            tell(workspace);
            if Instant::now() >= end {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(8));
        }
    };

    for step in &config.steps {
        let (verb, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
        match verb {
            "wait" => run_for(&mut workspace, Duration::from_millis(arg.parse()?))?,
            "text" => workspace.text(arg),
            "paste" => workspace.paste(arg),
            "find" => workspace.find(arg),
            "key" => {
                let input = parse_key(arg)?;
                if workspace.key(&input) == KeyOutcome::Quit {
                    break;
                }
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
                        "auth" | "billing" => report[name] = json!(value),
                        "subscribed_before" => report[name] = json!(value == "true"),
                        "cost" => report[name] = json!(value.parse::<f64>()?),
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
                workspace.drop_files(at, paths);
            }
            // The window going out of use and coming back into it
            // (another app is in front), and out of sight and back
            // (covered whole, or minimized).
            "window" => match arg {
                "unfocused" => workspace.set_window_focused(false),
                "focused" => workspace.set_window_focused(true),
                "hidden" => workspace.set_window_visible(false),
                "shown" => workspace.set_window_visible(true),
                _ => bail!("window:unfocused|focused|hidden|shown"),
            },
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
            "options" => workspace.session_options_command(arg)?,
            // santa:fly sets the sleigh out across the window now,
            // santa:at:FRACTION keeps it that far along its way (0 is
            // just out of sight on the left, 1 on the right) for a
            // picture, and santa:off puts it away; `:SEED` after either
            // of the first two is which way it goes. Where it cannot fly
            // (not the season, Snow off, a window too small or not seen)
            // those two are errors. santa:clock:SEED has it fly by the
            // clock from then on, as it does in the app, at the moments
            // that seed gives: and as in the app, about one of those
            // flights in three lets a present go.
            "santa" => workspace.santa_command(arg)?,
            // day:eve has it be Christmas Eve from then on, whatever the
            // clock says (in season, with Snow on, the sleigh then comes
            // every five minutes by the clock, santa:clock, and its first
            // reindeer's nose glows), and day:ordinary an ordinary day.
            // day:clock:MM-DD:HH:MM:SS has it go by a clock that says that
            // now and goes on from there, as the app goes by its own (the
            // sleigh too, with santa:clock).
            "day" => workspace.day_command(arg)?,
            // present:fly sets the sleigh out with a present to let go on
            // its way, and present:fall:FRACTION keeps one that much of
            // the way through its fall for a picture (`:SEED` after either
            // is which way the sleigh goes, `:DESIGN` after that which of
            // the six presents it is, 1 to 6, and `:ALONG` after that how
            // far along its way the sleigh lets it go). present:rest puts
            // one at rest on the focused session's window, present:rest:ID on
            // that session's, present:rest:bottom at the bottom of the
            // app's window, and present:rest:at:X,Y wherever it is told,
            // over whatever is there (`:DESIGN` after any of them).
            // present:open opens it as a click does (present:open:MS
            // keeps its sparkle that far in), present:age:SECONDS has it
            // lain there that much longer, and present:off takes it away.
            // No present ever comes in a test that did not ask for one,
            // or for the flights the clock gives (santa:clock). Where a
            // present can be is only looked for while there is one to
            // place, so a frame that looks is drawn first.
            "present" => {
                workspace.survey_for_present();
                run_for(&mut workspace, Duration::ZERO)?;
                workspace.present_command(arg)?;
            }
            // drift:after:SECONDS puts the snow where the next storm ended
            // that long ago: what the storm left lying, then (ten seconds
            // on) the plow, then the thaw.
            "drift" => workspace.drift_command(arg)?,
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
            // dock:icon:PATH writes the picture the app gives the Dock
            // while its icon wears its hat, as a PNG.
            "dock" => println!("{}", crate::dock::command(arg)?),
            // perch:bird[:SEED] sends a bird to sit on a window's edge now
            // (a robin or a cardinal, as the seed has it; perch:robin and
            // perch:cardinal that one), and perch:elf[:SEED[:left|right|top]]
            // has the elf peek from behind a window. perch:at:FRACTION keeps
            // the one sent last at that point of its visit for a picture,
            // perch:off sends them away, and perch:due[:SECONDS] has them
            // come by the clock, the next that many seconds from now. They
            // come to the window as a frame finds it, so one is drawn first.
            "perch" => {
                workspace.survey_for_perch();
                run_for(&mut workspace, Duration::ZERO)?;
                workspace.perch_command(arg)?;
            }
            // runner:reindeer, runner:penguins and runner:chase set one of
            // the visitors out along the bottom now (`:SEED` after it is
            // which way it goes, and the rest a seed gives), runner:at:
            // FRACTION keeps the one under way that far through it for a
            // picture, and runner:off puts it away. runner:due says when
            // the next is due by the clock; runner:due:SECONDS has them
            // come by the clock, as in the app, the next that many seconds
            // from now. Where none can come the first three are errors.
            "runner" => {
                if let Some(line) = workspace.runner_command(arg)? {
                    println!("{line}");
                }
            }
            "move" => {
                let (x, y) = arg.split_once(',').ok_or_else(|| anyhow!("move:<x>,<y>"))?;
                workspace.mouse_move(x.parse::<f32>()? * scale, y.parse::<f32>()? * scale);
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
                workspace.mouse_move(x1, y1);
                workspace.mouse_button(MouseButton::Left, true);
                workspace.mouse_move((x1 + x2) / 2.0, (y1 + y2) / 2.0);
                workspace.mouse_move(x2, y2);
                workspace.mouse_button(MouseButton::Left, false);
            }
            "press" => {
                // press:<x>,<y> holds the button down there, for a drag in
                // steps: press, move, wait, release.
                // (With no place given, where the pointer is.)
                if !arg.is_empty() {
                    let (x, y) = arg
                        .split_once(',')
                        .ok_or_else(|| anyhow!("press[:<x>,<y>]"))?;
                    workspace.mouse_move(x.parse::<f32>()? * scale, y.parse::<f32>()? * scale);
                }
                workspace.mouse_button(MouseButton::Left, true);
            }
            "release" => workspace.mouse_button(MouseButton::Left, false),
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
                workspace.mouse_move(x * scale, y * scale);
                if verb == "scroll" {
                    workspace.scroll(amount * scale);
                } else {
                    workspace.wheel(amount);
                }
            }
            "click" => {
                let (x, y) = arg
                    .split_once(',')
                    .ok_or_else(|| anyhow!("click:<x>,<y>"))?;
                workspace.mouse_move(x.parse::<f32>()? * scale, y.parse::<f32>()? * scale);
                workspace.mouse_button(MouseButton::Left, true);
                workspace.mouse_button(MouseButton::Left, false);
            }
            // press and release work the left button where the pointer is;
            // mods:shift+cmd holds modifiers down for what follows (mods:
            // lets them go).
            "mods" => workspace.set_mods(parse_mods(arg)?),
            "shot" => {
                run_for(&mut workspace, Duration::ZERO)?;
                let rgba = gpu::read_texture(workspace.gpu(), &target)?;
                save_png(Path::new(arg), viewport.0, viewport.1, &rgba)?;
            }
            "record" => {
                // record:<file>:<ms> adds that long to a film of the
                // window: raw RGBA frames, thirty a second, one after
                // another in the file (see scripts/demos.sh).
                let (file, ms) = arg
                    .rsplit_once(':')
                    .ok_or_else(|| anyhow!("record:<file>:<ms>"))?;
                let mut film = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(file)
                    .with_context(|| format!("open {file}"))?;
                let frame = Duration::from_micros(1_000_000 / 30);
                let frames = ms.parse::<u64>()? * 30 / 1000;
                let mut due = Instant::now();
                for _ in 0..frames.max(1) {
                    workspace.pump();
                    workspace.render(&view)?;
                    let rgba = gpu::read_texture(workspace.gpu(), &target)?;
                    std::io::Write::write_all(&mut film, &rgba)?;
                    due += frame;
                    thread::sleep(due.saturating_duration_since(Instant::now()));
                }
            }
            "texture" => {
                run_for(&mut workspace, Duration::ZERO)?;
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
                let end = Instant::now() + Duration::from_millis(arg.parse()?);
                let mut frames = 0u32;
                let mut due = Some(Instant::now());
                while Instant::now() < end {
                    let arrived = workspace.pump();
                    let now = Instant::now();
                    if arrived || due.is_some_and(|at| at <= now) {
                        let info = workspace.render(&view)?;
                        frames += 1;
                        due = if info.animating {
                            Some(now + Duration::from_millis(16))
                        } else {
                            info.deadline
                        };
                    }
                    thread::sleep(Duration::from_millis(4));
                }
                println!("frames: {frames} in {arg} ms");
            }
            "dump" => {
                for line in workspace.describe() {
                    println!("{line}");
                }
                println!("{}", workspace.describe_font());
                // What would have gone to the system clipboard. Tests never
                // touch the real one.
                workspace.pump();
                if let Some(text) = workspace.take_clipboard() {
                    println!("clipboard: {text:?}");
                }
                // What the system would have been told of sessions that
                // wait unseen, since the last dump.
                tell(&mut workspace);
                for line in told.borrow_mut().drain(..) {
                    println!("{line}");
                }
                println!("waiting unseen: {}", workspace.unseen());
                if workspace.take_title_double_click() {
                    println!("title bar: double-clicked");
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
