//! hexcode: a stage for many Claude Code sessions.

mod about;
mod adjutant;
mod agent;
mod app;
mod billing;
mod browser;
mod cap;
mod changes;
mod clipboard;
mod colour_panel;
mod compose;
mod config;
mod days;
mod dictation;
mod dirs;
mod dock;
mod font;
mod gpu;
mod headless;
mod history;
mod hooks;
mod keymap;
mod launcher;
mod lights;
mod links;
mod machines;
mod menu;
mod modes;
mod notify;
mod perch;
mod pet;
mod picker;
mod pictures;
mod popout;
mod power;
mod protocol;
mod pty;
mod reading;
mod remote;
mod repos;
mod runners;
mod santa;
mod search;
mod season;
mod session;
mod session_options;
mod settings;
mod snow;
mod sprite;
mod stage;
mod state;
mod system_text;
mod theme;
mod turns;
mod update;
mod usage;
mod valentine;
mod whose;
mod window;
mod workspace;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use workspace::{Launch, Options};

const USAGE: &str = "\
HexCode: a stage for many Claude Code sessions

Usage: hexcode [OPTIONS] [DIR]...

Brings back the sessions that were open when the app last ran, and opens
one Claude Code session per DIR. With neither, it asks where to open one.
Machines, repository folders and prompts are read from
~/.config/hexcode/config.json (a development build uses ~/.config/hexcode-dev
throughout).

Options:
  --shell DIR          Open a login shell in DIR instead (repeatable)
  --exec COMMAND       Open a session running COMMAND via sh -c (repeatable)
  --font NAME          Font family (default: the one in the settings, then
                       the one Ghostty is set to, then JetBrains Mono,
                       SF Mono, Menlo)
  --font-size POINTS   Font size in points (default: the one in the
                       settings, then Ghostty's, then 13)
  --option-as-alt on|off
                       Option acts as Alt rather than typing symbols
                       (default: on for US keyboard layouts, as in Ghostty)
  --fresh              Do not bring back the sessions open when the app last
                       ran; end the ones still running on other machines
  --version            Print the version
  --update             Look for a newer version of the installed app and, if
                       there is one, install it (the app does this itself
                       when asked in its window)
  -h, --help           Show this help

Keys:
  Cmd+N  new session panel       Cmd+T  new shell session
  Cmd+Shift+N  new Claude session in the same directory, remembered options
  Cmd+W  close the active one    Cmd+J  jump to the longest-waiting session
  Cmd+P  canned prompts          Cmd+C  copy the selection
  Cmd+D  one window or two       Cmd+O  focus the other window, and on
         round the sessions popped out into windows of their own
  Cmd+Shift+O  pop the focused session out into a window of its own; in
         that window, bring it back (so does closing it, and Cmd+W there)
  Cmd+F  find in the terminal    Cmd+G  next match (Shift: the other way)
  Cmd+E  find what is selected
  Cmd+M  machines: status and agent updates
  Cmd+U  Adjutant's window: mail and tickets (once it is on in the settings)
  Cmd+B  the project's files, and what has changed in it
  Cmd+R  past conversations, by project, to resume one (Cmd+Return there
         resumes it with options chosen for it)
  Cmd+I  the focused Claude session's options, to restart it with others
  Cmd+,  settings: machines, repository folders, prompts, snow, the pet
  Cmd+1..9  show that stack entry at full size
  Drag a preview in the stack to move it (and its project with it)
  Click a project's name in the stack for its past conversations; the
  button beside it starts another session there

Testing (no window):
  --headless           Render offscreen and run --do steps
  --state DIR          Remember sessions and choices in DIR (headless only;
                       the app itself uses ~/.config/hexcode)
  --config FILE        Read and save settings in FILE instead of the usual
                       config.json
  --size WxH           Window size in points (default: 1500x950)
  --scale FACTOR       Display scale (default: 2)
  --top-inset POINTS   Leave a title bar's height clear at the top, as the
                       window does (default: 0)
  --machine NAME=HOST  Add a machine reachable as `ssh HOST` (repeatable)
  --remote NAME:DIR    Open a Claude session in DIR on machine NAME
  --remote-shell NAME:DIR
                       Open a shell in DIR on machine NAME
  --root DIR           Offer the directories inside DIR for new sessions
  --prompt NAME=TEXT   Add a canned prompt (repeatable)
  --ssh PATH           ssh program to use
  --recent DIR         Offer DIR in the new-session panel (repeatable)
  --claude-bin PATH    Run PATH instead of claude
  --do STEP            wait:MS | text:S | paste:S | find:S |
                       preedit:S (an input method composing S; preedit:
                       lets it go, text:S commits it) |
                       dictate:start | dictate:press | dictate:menu |
                       dictate:listening[:LANG] | dictate:hear:S |
                       dictate:settle:S | dictate:level:0-1 |
                       dictate:asking | dictate:model |
                       dictate:downloading:0-1 | dictate:error:KIND:S |
                       dictate:stop | dictate:done | dictate:cancel
                       (the app's dictation with no microphone: each says
                       what the helper would) | dictate:file:PATH (the
                       real helper, on a sound file) |
                       key:SPEC[:repeat|:release] | click:X,Y |
                       rclick:X,Y (the right button) |
                       move:X,Y | drag:X1,Y1,X2,Y2 | press[:X,Y] | release | mods:SPEC |
                       scroll:X,Y,POINTS | wheel:X,Y,NOTCHES |
                       activate:ID | hook:ID:EVENT[:DETAIL] | age:ID:SECS |
                       limits:ID:WINDOW=PERCENT[@SECS_TO_RESET],...[:SECS_AGO] |
                       status:ID:FIELD=VALUE,... (a field may be
                       rc=true | name=TITLE |
                       autocompact=exact:TOKENS:PLACE[:model] | off:PLACE |
                       tuned | unknown:PLACE, what the window is found
                       set to and where: env, flag, managed, local,
                       project, user or global) |
                       options:open[:ID] | options:set:NAME=VALUE,... |
                       options:go |
                       shot:FILE | texture:FILE | record:FILE:MS | dump |
                       about:open[:SCALE] | about:close | about:on:SECS |
                       about:quiet | about:still |
                       about:point:credit|sound|none |
                       about:film:FILE:SECS | about:tune:FILE:SECS |
                       shot:about:FILE (the About screen, silent) |
                       adjutant:open[:WxH[:SCALE]] | adjutant:close |
                       adjutant:show | adjutant:made-up (made-up machines
                       to choose from) | adjutant:press:BUTTON (as dump
                       has it) | on:adjutant | shot:adjutant:FILE |
                       window:adjutant:... (it is to be on in the config,
                       and what it has is made up: HEXCODE_ADJUTANT=usual,
                       nothing, unconnected, crowded or long) |
                       pet:CLIP | pet:say:TEXT | pet:click | sh:COMMAND |
                       pet:winter[:N|:longest|:KIND] (KIND: any, starting,
                       light, heavy, storm, easing, deep, evening, dark,
                       november, december, january) |
                       snow:seed:N | snow:at:SECS |
                       snow:light|usual|heavy|building|storm|easing |
                       santa:fly[:SEED] | santa:at:FRACTION[:SEED] | santa:off |
                       santa:clock:SEED (one flight in two lets a
                       present go, as in the app) |
                       day:eve | day:ordinary | day:MM-DD |
                       day:clock:MM-DD:HH:MM:SS (on the Eve, in season,
                       the sleigh comes every five minutes and its first
                       reindeer's nose glows; on 12-21, 12-22 and 12-23
                       every 30, 20 and 15; HEXCODE_DAY=12-24 in a
                       development build; 02-14 is Valentine's, where
                       it is not the winter) |
                       valentine:seen:SECS | valentine:aglow:N[,N...]|auto |
                       caller:cupid|balloon|pigeon|lovebirds|hedgehogs|
                       swans|bee[:SEED] | caller:at:FRACTION | caller:burst |
                       caller:off | caller:clock | caller:pause:SECS |
                       caller:due:KIND[:SEED] |
                       parcel:rest[:ID|bottom|air:X,Y|at:X,Y[:PARCEL]] |
                       parcel:add[:...] | parcel:open[:MS] |
                       parcel:sweet:SWEET | parcel:send | parcel:card |
                       parcel:age:SECS | parcel:wiggle | parcel:off (what
                       the window wears, who calls and what they let go from
                       1 to 15 February: with HEXCODE_MONTH=2 in a
                       development build; PARCEL is arrow, letter, box, bag
                       or card, SWEET 1 to 30 or a name) |
                       present:fly[:SEED[:DESIGN[:ALONG[:floats|lands]]]] |
                       present:fall:FRACTION[:SEED[:DESIGN[:ALONG
                       [:floats|lands]]]] |
                       present:rest[:ID|bottom|air:X,Y|at:X,Y[:DESIGN]]
                       (air: it floats there) |
                       present:add[:ID|bottom|air:X,Y|at:X,Y[:DESIGN]]
                       (one more, beside those there are, up to three) |
                       present:open[:MS] | present:age:SECS | present:off |
                       present:wiggle[:MOVE[:FRACTION]] (each at rest
                       makes a move now: rock, lid, bounce or glint; or is
                       kept that far through it) |
                       present:gift:GIFT[:BURST] (what the next one opened
                       holds: 1 to 43 or a name, teddy-bear; BURST
                       confetti, sparkles, stars, ring, streamers, hearts
                       or snow) | present:send (the gift out is clicked
                       away) |
                       cookie:fly, fall, rest, add, age, wiggle and off (as
                       for a present, DESIGN being a cookie's: 1 to 24 or
                       a name, gingerbread-man; up to three) |
                       cookie:eat[:MS] (the first at rest is eaten, or
                       kept that far eaten) |
                       settings:achievements (the settings, at what has
                       been had) | settings:point:N (at the Nth place
                       there) |
                       settings:themes (the settings, at the page of
                       themes; settings:point:N there points at the Nth
                       row in sight) | theme:NAME (the terminals' theme
                       written into the settings, as choosing it does; one
                       of your own is custom:NAME) |
                       settings:edit:NAME | settings:copy:NAME (the editor
                       of a theme of your own opened on that theme, as ⌘E
                       and ⌘D do on the page of themes; NAME a built-in
                       one's, or custom:NAME for one of your own) |
                       settings:row:ROW (the editor's focus on the name or
                       a colour: background, text, cursor, red,
                       bright-red...; then text:#RRGGBB and key:enter type
                       its hex code, key:left|right, key:[ ] and key:{ }
                       nudge it, key:backspace makes it auto) |
                       settings:panel:#RRGGBB | settings:panel:closed (the
                       colour panel, opened with key:enter on a colour,
                       moved to that colour, or closed: it never opens
                       here) | settings:save (⌘S) |
                       settings:delete:NAME (that theme of your own
                       deleted, Delete pressed twice) |
                       menu:settings (Settings… chosen from the app's
                       menu: the main window forward, the settings open) |
                       changes:open[:ID] | changes:close | changes:back |
                       changes:file:PATH | changes:settle[:MS] |
                       changes:print (the panel with a project's changes:
                       a file of its list clicked, waited for until it is
                       all read, and what it says printed) |
                       drift:after:SECS |
                       plow:go | plow:at:FRACTION | plow:off | plow:due[:SECS] |
                       lights:on|off|auto | lights:at:SECS | lights:flicker[:N] |
                       dock:icon|arrow:PATH (the Dock icon with its hat, as PNG) |
                       perch:bird[:SEED] | perch:robin[:SEED] |
                       perch:cardinal[:SEED] |
                       perch:elf[:SEED[:left|right|top]] | perch:owl[:SEED]
                       (the owl, whatever the hour; by the clock it comes
                       from 17:00 to 07:00, HEXCODE_HOUR=22 in a
                       development build) | perch:at:FRACTION |
                       perch:off | perch:due[:SECS] (move:X,Y near a sitting
                       bird or owl sends it off) |
                       runner:reindeer|penguins|chase|carols|fox|
                       snowball[:SEED] (a snowball only where a layer of
                       snow lies, the fox only in a storm's deep bank) |
                       runner:at:FRACTION | runner:off | runner:due[:SECS] |
                       runner:due:fox|snowball[:SECS] (the snow put that many
                       seconds of fall before the next fox or snowball) |
                       power:low|usual (Low Power Mode, or not) |
                       snowman:mound|ball|two |
                       snowman:head|coal|carrot|arms|scarf[:hat] |
                       snowman:finished | snowman:slumped|tilted|heap[:hat] |
                       snowman:none | snowman:auto (the snowman in the
                       corner, built or melted that far whatever the
                       weather; auto leaves it to the weather again) |
                       snowman:next:waiting|building|finished|thawing|
                       gone (the snow put where it next is so: a storm
                       builds it, and it melts after the plow) |
                       turn:due:sleigh|plow|bird|elf|owl|reindeer|penguins|
                       chase|carols|fox|snowball[:SEED] (one falls due now and comes when it
                       is its turn:
                       one at a time, half a minute to a minute apart;
                       the steps above set theirs out at once instead;
                       the plow takes no seed) |
                       turn:pause:SECS (the pause that runs ends then) |
                       turn:off (nothing waits and no pause runs) |
                       frames:MS | window:unfocused|focused|hidden|shown |
                       window:WxH (the window is dragged to that size) |
                       update:ready | update:click (an update is ready,
                       as far as the app can tell; the user says not to
                       wait: dump says whether it is due) |
                       drop:X,Y:PATH[|PATH...] |
                       paste-picture:FILE[|TEXT or |@ADDRESS] |
                       paste-files:PATH[|PATH...] (Cmd+V with that
                       picture on the clipboard, or those files copied in
                       the Finder: a clipboard made up, never the real
                       one) | paste-slow:MS (which takes that long to be
                       read from then on) |
                       copy:TEXT (click with the right button where that
                       is written: a link is copied) |
                       view:PATH (click a picture's path where it is
                       written on screen) | hover:PATH (rest the pointer
                       on it) | view:next | view:prev | view:open |
                       view:copy | view:close (the viewer's keys) |
                       view:pause | view:back | view:on | view:sound (those
                       of a video that is open in it) |
                       popout:ID[:WxH[:SCALE]] (pop a session out into a
                       window of its own, so many points large on a
                       display of that scale) | popin:ID |
                       on:pop:ID | on:main (which window key, text, paste,
                       click, move, press, release, drag, scroll, wheel,
                       mods and drop are for from then on) |
                       window:pop:ID:unfocused|focused|hidden|shown |
                       window:pop:ID:full|windowed (it fills its screen) |
                       window:pop:ID:WxH[:SCALE] (it is dragged to that
                       size, or to a display of that scale) |
                       shot:pop:[ID:]FILE (frames: counts each window's
                       frames apart, and dump has a line for each;
                       it says too how many of the main window's came
                       out the same as the one before and were not drawn)
";

/// The folder in `~/.config` holding the settings and the list of open
/// sessions. A development build keeps its own, so that trying one out
/// never touches what the installed app has open.
const CONFIG_DIR: &str = if cfg!(debug_assertions) {
    "hexcode-dev"
} else {
    "hexcode"
};

fn main() -> Result<()> {
    // Started by itself, or by the agent, to decode one picture and no
    // more: before anything else, and with nothing else set up.
    if pictures::apart::asked() {
        pictures::apart::run();
    }
    // Or a film.
    if pictures::film::asked() {
        pictures::film::run();
    }
    // Copied to another machine under the agent's name, this program is
    // the agent.
    if agent::invoked() {
        agent::main();
        return Ok(());
    }
    // Or started by the app, to read the clipboard for one paste. (Which
    // the agent never does.)
    if clipboard::asked() {
        clipboard::run();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Hook helper mode comes first and must stay silent.
    if let Some(mode @ ("hook" | "statusline")) = args.first().map(String::as_str) {
        if let (Some(socket), Some(session)) = (args.get(1), args.get(2)) {
            if mode == "hook" {
                hooks::run_helper(Path::new(socket), session);
            } else {
                let passed = args.get(3).map(String::as_str);
                hooks::run_status_helper(Path::new(socket), session, passed);
            }
        }
        return Ok(());
    }

    // Offscreen, for tests: the sessions started from here must not have
    // Claude Code asked how it is really signed in. Their helpers are told
    // through the environment, which everything started from here is given.
    if args.iter().any(|arg| arg == "--headless") {
        // SAFETY: nothing else is running yet to read the environment
        // while it is changed.
        unsafe { std::env::set_var(protocol::AUTH_UNASKED, "1") };
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    // Opened from the Finder or the Dock, the app is nowhere in particular:
    // "here" is then the user's home folder.
    let nowhere = std::env::current_dir().is_ok_and(|dir| dir == Path::new("/"));
    if nowhere && let Some(home) = dirs::home() {
        let _ = std::env::set_current_dir(home);
    }
    // The agent for other machines is this program: take a copy now, while
    // the file on disk is certainly the one that is running.
    remote::prepare_agent();
    // And so is what decodes a picture: hold on to the file it is.
    pictures::apart::prepare();

    let mut options = Options {
        option_as_alt: us_keyboard_layout(),
        ..Options::default()
    };
    let mut launches = Vec::new();
    let mut recents = Vec::new();
    let mut machines = Vec::new();
    let mut roots = Vec::new();
    let mut prompts = Vec::new();
    let mut remotes: Vec<(String, String, bool)> = Vec::new();
    let mut is_headless = false;
    // Headless only: where to remember sessions and choices (default: not).
    let mut state_dir = None;
    let mut config_file = None;
    let mut config = headless::Config {
        size: (1500, 950),
        scale: 2.0,
        top_inset: 0.0,
        steps: Vec::new(),
    };

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| iter.next().ok_or_else(|| anyhow!("{name} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            "--version" => {
                println!("{}", update::VERSION);
                return Ok(());
            }
            "--update" => return update::run_now().map_err(|problem| anyhow!(problem)),
            "--shell" => launches.push(Launch::Shell {
                cwd: Some(directory(&value("--shell")?)?),
            }),
            "--exec" => launches.push(Launch::Command {
                argv: vec!["/bin/sh".into(), "-c".into(), value("--exec")?],
                cwd: None,
            }),
            "--font" => options.font_family = Some(value("--font")?),
            "--font-size" => {
                let size: f32 = value("--font-size")?.parse().context("--font-size")?;
                if !config::FONT_SIZES.contains(&size) {
                    bail!("--font-size must be between 4 and 72");
                }
                options.font_size = Some(size);
            }
            "--option-as-alt" => {
                options.option_as_alt = match value("--option-as-alt")?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => bail!("--option-as-alt takes on or off, not '{other}'"),
                }
            }
            "--machine" => {
                let v = value("--machine")?;
                let (name, host) = v
                    .split_once('=')
                    .ok_or_else(|| anyhow!("--machine takes NAME=HOST"))?;
                machines.push(remote::Machine {
                    name: name.to_owned(),
                    host: host.to_owned(),
                });
            }
            flag @ ("--remote" | "--remote-shell") => {
                let v = value(flag)?;
                let (name, dir) = v
                    .split_once(':')
                    .ok_or_else(|| anyhow!("{flag} takes NAME:DIR"))?;
                remotes.push((name.to_owned(), dir.to_owned(), flag == "--remote-shell"));
            }
            "--root" => roots.push(value("--root")?),
            "--prompt" => {
                let v = value("--prompt")?;
                let (name, text) = v
                    .split_once('=')
                    .ok_or_else(|| anyhow!("--prompt takes NAME=TEXT"))?;
                prompts.push(config::Prompt {
                    name: name.to_owned(),
                    text: text.to_owned(),
                });
            }
            "--ssh" => options.ssh = PathBuf::from(value("--ssh")?),
            "--recent" => recents.push(directory(&value("--recent")?)?),
            "--fresh" => options.fresh = true,
            // For tests of an installed copy: look for updates even
            // without a window.
            "--updates" => options.updates = true,
            "--state" => state_dir = Some(PathBuf::from(value("--state")?)),
            "--config" => config_file = Some(PathBuf::from(value("--config")?)),
            "--claude-bin" => options.claude_bin = Some(PathBuf::from(value("--claude-bin")?)),
            "--headless" => is_headless = true,
            "--size" => {
                let v = value("--size")?;
                let (w, h) = v
                    .split_once('x')
                    .ok_or_else(|| anyhow!("--size takes WxH"))?;
                config.size = (w.parse().context("--size")?, h.parse().context("--size")?);
                let valid = 100..=4000;
                if !valid.contains(&config.size.0) || !valid.contains(&config.size.1) {
                    bail!("--size must be between 100x100 and 4000x4000 points");
                }
            }
            "--scale" => {
                config.scale = value("--scale")?.parse().context("--scale")?;
                if !(0.5..=4.0).contains(&config.scale) {
                    bail!("--scale must be between 0.5 and 4");
                }
            }
            "--top-inset" => {
                config.top_inset = value("--top-inset")?.parse().context("--top-inset")?;
                if !(0.0..=200.0).contains(&config.top_inset) {
                    bail!("--top-inset must be between 0 and 200 points");
                }
            }
            "--do" => config.steps.push(value("--do")?),
            flag if flag.starts_with('-') => bail!("unknown option '{flag}' (see --help)"),
            dir => launches.push(Launch::Claude {
                cwd: Some(directory(dir)?),
                args: Vec::new(),
            }),
        }
    }
    let config_dir =
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join(CONFIG_DIR));
    let given = config_file.is_some();
    let config_path =
        config_file.or_else(|| config_dir.as_ref().map(|dir| dir.join("config.json")));
    if is_headless && !given {
        // Tests see only what they are given, never the user's own setup.
        options.config.repo_roots.clear();
    } else if let Some(path) = &config_path {
        // The prompts a setup starts with, if it has not had them. (Not
        // offscreen: a test's file is read, never written at the start.)
        if !is_headless && let Err(e) = config::Config::suggest_prompts(path) {
            log::warn!("the suggested prompts were not added: {e:#}");
        }
        let (config, problem) = config::Config::load(path);
        if let Some(problem) = problem {
            eprintln!("hexcode: {problem}; using defaults until it is fixed");
        }
        options.config = config;
        remote::link::share(options.config.share_connections);
        options.config_path = Some(path.clone());
    }
    options.config.machines.extend(machines);
    if !options.config.machines.is_empty() {
        remote::link::prepare(&options.ssh);
    }
    options.config.repo_roots.extend(roots);
    options.config.prompts.extend(prompts);
    for (name, dir, shell) in remotes {
        let machine = options
            .config
            .machines
            .iter()
            .find(|m| m.name == name)
            .cloned()
            .ok_or_else(|| anyhow!("no machine called '{name}' (see --machine)"))?;
        launches.push(Launch::Remote {
            machine,
            dir,
            args: Vec::new(),
            shell,
        });
    }
    if is_headless {
        // Tests see only what they are given: no lookups in the user's
        // Claude history, and nothing remembered afterwards.
        options.recent_dirs = Some(recents);
        options.state_dir = state_dir;
        // The pet does the same thing every time, whenever the test runs.
        options.pet_seed = Some(1);
        headless::run(options, launches, nowhere, config)
    } else {
        if !recents.is_empty() {
            options.recent_dirs = Some(recents);
        }
        options.state_dir = config_dir;
        options.updates = true;
        // Drawn as Ghostty is, where nothing here says otherwise.
        if let Some(home) = dirs::home() {
            let xdg = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from);
            options.ghostty_font = config::ghostty_font(&home, xdg.as_deref());
        }
        // Sessions opened at launch get the options the panel would offer.
        let choices = options
            .state_dir
            .as_ref()
            .map(|dir| launcher::Choices::load(&dir.join("launcher.json")))
            .unwrap_or_default();
        for launch in &mut launches {
            match launch {
                Launch::Claude { args, .. }
                | Launch::Remote {
                    args, shell: false, ..
                } => {
                    *args = choices.quick_args();
                }
                _ => {}
            }
        }
        app::run(options, launches, nowhere)
    }
}

/// Whether the current keyboard layout is a US one. On those, Option has
/// no everyday typing use, so it is free to act as Alt; on others it is
/// how characters such as `#` or `@` are typed.
fn us_keyboard_layout() -> bool {
    let layout = std::process::Command::new("/usr/bin/defaults")
        .args([
            "read",
            "com.apple.HIToolbox",
            "AppleCurrentKeyboardLayoutInputSourceID",
        ])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default();
    matches!(
        layout.as_str(),
        "com.apple.keylayout.US"
            | "com.apple.keylayout.ABC"
            | "com.apple.keylayout.USInternational-PC"
    )
}

fn directory(path: &str) -> Result<PathBuf> {
    let path = PathBuf::from(path);
    let path = path
        .canonicalize()
        .with_context(|| format!("{}", path.display()))?;
    if !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    Ok(path)
}
