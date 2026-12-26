//! The wire format between the app and the agent that keeps a session
//! running on another machine.
//!
//! Messages travel over an SSH connection's standard streams (and a Unix
//! socket on the far side), so the framing is binary-safe and
//! self-delimiting: one type byte, a four-byte big-endian length, then the
//! payload. This file is shared by both programs.

use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::{
    pictures::film,
    window::{Files, Word},
};

/// Largest payload either side accepts.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

/// Sent by the agent before its first frame. A login shell on the far
/// machine may print a greeting first; the app skips everything up to this.
pub const PREAMBLE: &[u8] = b"\x1eHEXCODE-AGENT-1\x1e\n";

/// Read and discard bytes up to and including the [`PREAMBLE`]. Returns
/// false if the stream ends (or runs too long) without it.
pub fn skip_preamble(input: &mut impl Read) -> io::Result<bool> {
    let mut matched = 0;
    let mut byte = [0u8; 1];
    for _ in 0..256 * 1024 {
        if input.read(&mut byte)? == 0 {
            return Ok(false);
        }
        if byte[0] == PREAMBLE[matched] {
            matched += 1;
            if matched == PREAMBLE.len() {
                return Ok(true);
            }
        } else {
            matched = usize::from(byte[0] == PREAMBLE[0]);
        }
    }
    Ok(false)
}

/// Hook payload fields that drive session status. Hook helpers forward
/// only these, so a payload's size (tool inputs can be megabytes) never
/// matters.
pub const HOOK_FIELDS: &[&str] = &[
    "hook_event_name",
    "notification_type",
    "tool_name",
    "source",
    "agent_id",
    "agent_type",
    "session_id",
];

/// The field of a `Stop` hook with the last that was said in the turn, and how much
/// of it is passed on, in characters: only of a session that this is wanted of (see
/// [`Frame::Last`]).
pub const LAST_SAID: &str = "last_assistant_message";
pub const LAST_SAID_MAX: usize = 4_000;

/// A long answer to an errand is sent a piece at a time, and never more of it than this
/// ahead of what is known to have come: whoever takes it in says a letter for each piece.
/// (Sent as fast as it is read, all of it would be under way at once, and what somebody
/// types in a session over the same line would wait behind it: with this much, a tenth of
/// a second on a line of a megabit.)
pub const EASED_PIECE: usize = 4 << 10;
pub const EASED_AHEAD: usize = 3;

/// The longest id of a subagent that is kept, in characters, and the most
/// running subagents taken from one list of background tasks. What a hook
/// says is cut to these wherever it is read: a session on another machine
/// can send anything.
pub const AGENT_ID_MAX: usize = 64;
pub const AGENT_TASKS_MAX: usize = 64;
/// How far into a list of background tasks to look for them.
const TASKS_READ_MAX: usize = 1024;

/// The name under which a status-line update travels with the hook events.
pub const STATUS_EVENT: &str = "StatusLine";

/// The field of a status-line update that says what the session's
/// auto-compact window is set to (see `window`). A helper from before it
/// was read sends none, and an app from before then reads none.
pub const WINDOW_SET: &str = "autocompact";

/// The field of a status-line update that names the session's model as
/// Claude Code's `--model` takes it. The update's `model` is the name
/// people read, which Claude Code does not take back.
pub const MODEL_ID: &str = "model_id";

/// The name under which word that a session was started on the machine
/// travels (see [`added_event`]).
pub const ADDED_EVENT: &str = "SessionAdded";

/// How the agent begins what it says when it will not start a session it
/// was asked to start, and asking again would change nothing: one that
/// was ended on its machine on purpose, or one more than the machine may
/// run of its kind (see `lateral` in the agent). The app does not try
/// again.
pub const REFUSED: &str = "not started: ";

/// The most text a session may put on this Mac's clipboard at once, in
/// bytes. More than this is not copied at all: part of what was asked for
/// would be worse than none of it.
pub const CLIPBOARD_MAX: usize = 1024 * 1024;

/// How old word of a copy may be and still be acted on. A copy made while
/// the app was away was asked for then, and must not take the place of
/// what is on the clipboard by the time the app is back.
pub const CLIPBOARD_FRESH: std::time::Duration = std::time::Duration::from_secs(60);

/// How word of a copy begins and ends, around the text in hex: text a
/// session's program copied on another machine travels with the hook
/// events, under a name of its own (see [`clipboard_event`]).
const CLIPBOARD_HEAD: &str = r#"{"hook_event_name":"Clipboard","text_hex":""#;
const CLIPBOARD_TAIL: &str = r#""}"#;

/// The longest that word of a copy can be, in bytes.
pub const CLIPBOARD_EVENT_MAX: usize =
    CLIPBOARD_HEAD.len() + 2 * CLIPBOARD_MAX + CLIPBOARD_TAIL.len();

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    /// App to agent, first: what the app already has and the window size.
    Hello(Hello),
    /// Agent to app, in reply.
    Welcome(Welcome),
    /// Terminal output from the session (agent to app).
    Output(Vec<u8>),
    /// Keyboard and mouse input for the session (app to agent).
    Input(Vec<u8>),
    Resize(Size),
    /// A Claude Code hook event (agent to app).
    Hook(HookNotice),
    /// The session's process ended (agent to app).
    Exit {
        code: Option<u32>,
        /// The agent was asked to end the session, and saw its program
        /// out: nothing of it is left running. An agent that could not
        /// (the program outlived being killed, as far as could be seen)
        /// says so by this being false; and so, by saying nothing of it,
        /// does an agent from before this was said, and one whose session
        /// ended by itself.
        seen_out: bool,
    },
    /// End the session (app to agent).
    Kill,
    /// The agent could not do what was asked.
    Error(String),
    /// What is the session, and how is it getting on? Asked in the place
    /// of a hello, by a command on the session's own machine, of the
    /// session's daemon: which answers once with [`Frame::About`] and
    /// hangs up, and whoever is connected to the session never knows. A
    /// daemon from before this could be asked takes it for no hello, and
    /// hangs up with nothing said.
    Ask,
    /// The answer to [`Frame::Ask`]: what the daemon knows of its session,
    /// as JSON text (see [`About`]).
    About(String),
    /// What can be asked over this connection besides the session itself
    /// (agent to app): said once, before anything of the session. An agent
    /// from before there was anything of the kind says nothing, and is
    /// known by that; an app from before then skips it.
    Can(Can),
    /// Read a picture on the session's machine and send it; or stop
    /// sending one; or word of how much of one has arrived (app to
    /// agent). Never sent to an agent that has not said it [`Can`]; one
    /// that got it all the same would skip it.
    Fetch(Fetch),
    /// A piece of a picture that was asked for, or word of it (agent to
    /// app): see [`Part`]. Sent only in answer to a [`Frame::Fetch`].
    Picture(Piece),
    /// How far the session's output may go before more of it is known to
    /// have arrived, and how long a word takes to get across (both ways):
    /// see [`Go`]. For the process at the far end of the connection, not
    /// for the session's daemon; one from before it was said passes it on
    /// to the daemon, which skips it.
    Go(Go),
    /// Whether the last that is said in each turn is wanted with word that the turn
    /// has ended (app to agent): said once connected, where it is, and again when that
    /// changes. A daemon from before it was said skips it, and nothing of the kind is
    /// ever sent.
    Last(bool),
    /// A kind of frame this build does not know: one from a newer build of
    /// the other side. It is skipped, so that a session started under one
    /// version can still be joined by another.
    Unknown(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hello {
    /// How many bytes of output the app has already processed.
    pub offset: u64,
    /// The last hook event the app has seen.
    pub hook_seq: u64,
    pub size: Size,
    /// A number of the link's own, the same on each of its connections,
    /// by which the agent knows the link that started the session from
    /// another that joins it later. Zero from a build without one.
    pub token: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Welcome {
    /// Output resumes from this offset. Greater than the app's own offset
    /// only if the agent no longer holds the bytes in between.
    pub offset: u64,
    /// Some output was lost; the agent has asked the program to repaint.
    pub gap: bool,
    /// How much output the session had produced when this connection was
    /// made. Anything before it is a replay of the past: the program is no
    /// longer waiting on answers to questions it asked back then.
    pub live_from: u64,
    /// This is the first connection the session has ever had: the app that
    /// made it is the one that started the program, just now.
    pub fresh: bool,
    /// Asked to end the session, this agent sees its program out first,
    /// killing one that will not go, and says the session is over only
    /// once it has gone. An agent from before that was so says nothing
    /// here, and is known by that: it asked the program to go and left at
    /// once, so its word that a session is over is no word that the
    /// program has ended.
    pub sees_out: bool,
    /// Where there is a gap: what the program had asked of its terminal by
    /// `offset`, as it is to be told that (see `modes`). An agent from
    /// before this was followed says nothing here.
    pub modes: Option<String>,
}

/// What a connection can be asked besides the session itself (see
/// [`Frame::Can`]). Anything not said is something that cannot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can {
    /// Pictures on the session's machine can be fetched
    /// ([`Frame::Fetch`]).
    pub pictures: bool,
    /// And of a path that has marks where something may be missing (see
    /// `pictures::gaps`) the file is found. An agent that has not said so
    /// is only asked for paths as they stand.
    pub joins: bool,
    /// And films (see `pictures::film`), and a picture that stands for one.
    pub films: bool,
    /// And Markdown files (see `reading`), and the beginning of one.
    pub texts: bool,
}

/// Word of how fast a session's output is to be sent (see
/// [`Frame::Go`]). Said by the app over a connection that other sessions
/// share (see `remote::pace`): one that floods is held to its part of
/// what the connection carries, and the others' keys and echoes do not
/// wait behind it. A connection nothing of the kind is said over is not
/// held back at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Go {
    /// App to agent: so many bytes of output may be sent over this
    /// connection in all, counted from its beginning.
    pub upto: Option<u64>,
    /// App to agent: say this number back, at once.
    pub ping: Option<u64>,
    /// Agent to app: the number, said back.
    pub pong: Option<u64>,
}

/// The most folders a picture's path is looked for in, and the longest
/// path or folder there may be, in bytes: what an app asks is cut to
/// these wherever it is read.
pub const FETCH_BASES_MAX: usize = 8;
pub const FETCH_PATH_MAX: usize = 4096;

/// A picture asked of the session's machine (see [`Frame::Fetch`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fetch {
    /// A number of the app's choosing, which every [`Piece`] of the
    /// answer carries.
    pub id: u64,
    /// Nothing more of the one with this number is wanted: the rest of
    /// what is here says nothing.
    pub cancel: bool,
    /// So many bytes of the one with this number have arrived, in all:
    /// the rest of what is here says nothing. The agent sends no more
    /// than a little past what it has been told arrived (see
    /// `pictures::WINDOW`), so that however slow the connection, and
    /// whatever it holds in hand, the session's own output is never far
    /// behind a picture.
    pub got: Option<u64>,
    /// How much may be on its way from now on, where that is another than
    /// `pictures::WINDOW`: with the request for a film, and with word of what
    /// arrived of one.
    pub window: Option<u64>,
    /// Not the file but a small picture made of it, no more than so many
    /// pixels on its longer side: for a preview. (Of a Markdown file, its
    /// beginning, whatever the number.) Nothing, for the file.
    pub preview: u32,
    /// The path as it was written in the session's terminal: a full one,
    /// one from the home folder (`~/…`), or one to be looked for in
    /// `bases`. With marks in it where something may be missing, for an
    /// agent that can make that out ([`Can::joins`]).
    pub path: String,
    /// The folders the session works in on its machine, the likeliest
    /// first.
    pub bases: Vec<String>,
    /// The most bytes that are wanted. The agent has a most of its own,
    /// and sends nothing larger than either.
    pub most: u64,
    /// The size and time of change of a copy the app holds already (see
    /// [`Part::Begins`]): a file that is still that one is not sent
    /// again, and [`Part::Same`] is the whole answer.
    pub unless: Option<(u64, u64)>,
}

/// One frame of the answer to a [`Fetch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The number the picture was asked for by.
    pub id: u64,
    pub part: Part,
}

/// What a [`Piece`] holds. A picture comes as one `Begins`, its bytes in
/// as many `Bytes` as it takes, and `Ends`; or as `Same` alone; or as
/// `Refused` alone, or after any of the others if reading it failed on
/// the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The picture was found and will follow: how many bytes, where it
    /// is on that machine, and when it was last changed there (in
    /// milliseconds since 1970; nothing, if that is not known).
    Begins {
        size: u64,
        path: String,
        modified: u64,
        /// How long the file itself is: the same as `size`, but for a
        /// preview, where what follows is a small picture made of it.
        whole: u64,
        /// What is known of the film that is a picture of.
        film: Option<film::About>,
    },
    Bytes(Vec<u8>),
    Ends,
    /// The file is the one the app said it holds ([`Fetch::unless`]):
    /// nothing of it is sent.
    Same,
    /// It will not be sent, or no more of it: why, as a word and what
    /// goes with it (see `pictures::Refusal::code`).
    Refused(String),
}

/// What is said of a film a picture is of, if it makes sense.
fn about_film(v: &Value) -> Option<film::About> {
    let side = |n: usize| v.get("size")?.get(n)?.as_u64();
    let said = |name: &str| v.get(name).and_then(Value::as_bool).unwrap_or(false);
    film::About {
        size: (u32::try_from(side(0)?).ok()?, u32::try_from(side(1)?).ok()?),
        length: v.get("length")?.as_u64()?,
        sound: if said("sound") {
            film::Sound::Some
        } else {
            film::Sound::None
        },
        moves: said("moves"),
    }
    .sensible()
}

/// How each [`Part`] is marked, after the picture's number.
const PART_BEGINS: u8 = b'b';
const PART_BYTES: u8 = b'd';
const PART_ENDS: u8 = b'e';
const PART_SAME: u8 = b's';
const PART_REFUSED: u8 = b'x';

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookNotice {
    pub seq: u64,
    /// How long ago the event happened, so a status seen after a reconnect
    /// is dated from when it really changed.
    pub age_ms: u64,
    /// The slimmed hook payload, as JSON text.
    pub payload: String,
}

fn size_json(size: Size) -> Value {
    json!({ "cols": size.cols, "rows": size.rows, "pw": size.pixel_width, "ph": size.pixel_height })
}

fn size_from(value: &Value) -> Size {
    let field = |name: &str| value.get(name).and_then(Value::as_u64).unwrap_or(0) as u16;
    Size {
        cols: field("cols").max(1),
        rows: field("rows").max(1),
        pixel_width: field("pw"),
        pixel_height: field("ph"),
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

impl Frame {
    fn encode(&self) -> (u8, Vec<u8>) {
        let json = |value: Value| value.to_string().into_bytes();
        match self {
            Frame::Hello(h) => (
                b'H',
                json(json!({
                    "offset": h.offset,
                    "hook_seq": h.hook_seq,
                    "size": size_json(h.size),
                    "token": h.token,
                })),
            ),
            Frame::Welcome(w) => (
                b'W',
                json(json!({
                    "offset": w.offset,
                    "gap": w.gap,
                    "live_from": w.live_from,
                    "fresh": w.fresh,
                    "sees_out": w.sees_out,
                    "modes": w.modes,
                })),
            ),
            Frame::Output(data) => (b'O', data.clone()),
            Frame::Input(data) => (b'I', data.clone()),
            Frame::Resize(size) => (b'R', json(size_json(*size))),
            Frame::Hook(n) => (
                b'E',
                json(json!({ "seq": n.seq, "age_ms": n.age_ms, "payload": n.payload })),
            ),
            Frame::Exit { code, seen_out } => {
                (b'X', json(json!({ "code": code, "seen_out": seen_out })))
            }
            Frame::Kill => (b'K', Vec::new()),
            Frame::Last(wanted) => (b'L', vec![u8::from(*wanted)]),
            Frame::Ask => (b'Q', Vec::new()),
            Frame::About(said) => (b'A', said.clone().into_bytes()),
            Frame::Can(can) => (
                b'C',
                json(json!({
                    "pictures": can.pictures,
                    "joins": can.joins,
                    "films": can.films,
                    "texts": can.texts,
                })),
            ),
            Frame::Fetch(fetch) if fetch.cancel => {
                (b'F', json(json!({ "id": fetch.id, "cancel": true })))
            }
            Frame::Fetch(Fetch {
                id,
                got: Some(got),
                window,
                ..
            }) => {
                let mut arrived = json!({ "id": id, "got": got });
                if let Some(window) = window {
                    arrived["window"] = json!(window);
                }
                (b'F', json(arrived))
            }
            Frame::Fetch(fetch) => {
                let mut asked = json!({
                    "id": fetch.id,
                    "path": fetch.path,
                    "bases": fetch.bases,
                    "most": fetch.most,
                });
                if let Some((size, modified)) = fetch.unless {
                    asked["unless"] = json!([size, modified]);
                }
                if fetch.preview > 0 {
                    asked["preview"] = json!(fetch.preview);
                }
                if let Some(window) = fetch.window {
                    asked["window"] = json!(window);
                }
                (b'F', json(asked))
            }
            Frame::Picture(piece) => {
                let mut payload = piece.id.to_be_bytes().to_vec();
                match &piece.part {
                    Part::Begins {
                        size,
                        path,
                        modified,
                        whole,
                        film,
                    } => {
                        payload.push(PART_BEGINS);
                        let mut begins = json!({
                            "size": size,
                            "path": path,
                            "modified": modified,
                            "whole": whole,
                        });
                        if let Some(film) = film {
                            begins["film"] = json!({
                                "size": [film.size.0, film.size.1],
                                "length": film.length,
                                "sound": film.sound == film::Sound::Some,
                                "moves": film.moves,
                            });
                        }
                        payload.extend(json(begins));
                    }
                    Part::Bytes(bytes) => {
                        payload.push(PART_BYTES);
                        payload.extend_from_slice(bytes);
                    }
                    Part::Ends => payload.push(PART_ENDS),
                    Part::Same => payload.push(PART_SAME),
                    Part::Refused(why) => {
                        payload.push(PART_REFUSED);
                        payload.extend_from_slice(why.as_bytes());
                    }
                }
                (b'P', payload)
            }
            Frame::Go(go) => {
                let said = [("upto", go.upto), ("ping", go.ping), ("pong", go.pong)];
                let said = said
                    .into_iter()
                    .filter_map(|(name, n)| Some((name.to_owned(), json!(n?))));
                (b'G', json(Value::Object(said.collect())))
            }
            Frame::Unknown(kind) => (*kind, Vec::new()),
            Frame::Error(message) => (b'!', message.clone().into_bytes()),
        }
    }

    fn decode(kind: u8, payload: Vec<u8>) -> io::Result<Self> {
        let parse = |payload: &[u8]| {
            serde_json::from_slice::<Value>(payload).map_err(|_| invalid("malformed frame"))
        };
        let number = |v: &Value, name: &str| v.get(name).and_then(Value::as_u64).unwrap_or(0);
        Ok(match kind {
            b'H' => {
                let v = parse(&payload)?;
                Frame::Hello(Hello {
                    offset: number(&v, "offset"),
                    hook_seq: number(&v, "hook_seq"),
                    size: size_from(v.get("size").unwrap_or(&Value::Null)),
                    token: number(&v, "token"),
                })
            }
            b'W' => {
                let v = parse(&payload)?;
                Frame::Welcome(Welcome {
                    offset: number(&v, "offset"),
                    gap: v.get("gap").and_then(Value::as_bool).unwrap_or(false),
                    live_from: number(&v, "live_from"),
                    fresh: v.get("fresh").and_then(Value::as_bool).unwrap_or(false),
                    sees_out: v.get("sees_out").and_then(Value::as_bool).unwrap_or(false),
                    modes: v.get("modes").and_then(Value::as_str).map(str::to_owned),
                })
            }
            b'O' => Frame::Output(payload),
            b'I' => Frame::Input(payload),
            b'R' => Frame::Resize(size_from(&parse(&payload)?)),
            b'E' => {
                let v = parse(&payload)?;
                Frame::Hook(HookNotice {
                    seq: number(&v, "seq"),
                    age_ms: number(&v, "age_ms"),
                    payload: v
                        .get("payload")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                })
            }
            b'X' => {
                let v = parse(&payload)?;
                Frame::Exit {
                    code: v.get("code").and_then(Value::as_u64).map(|c| c as u32),
                    seen_out: v.get("seen_out").and_then(Value::as_bool).unwrap_or(false),
                }
            }
            b'K' => Frame::Kill,
            b'L' => Frame::Last(payload.first() == Some(&1)),
            b'Q' => Frame::Ask,
            b'A' => Frame::About(String::from_utf8_lossy(&payload).into_owned()),
            b'C' => {
                let v = parse(&payload)?;
                Frame::Can(Can {
                    pictures: v.get("pictures").and_then(Value::as_bool).unwrap_or(false),
                    joins: v.get("joins").and_then(Value::as_bool).unwrap_or(false),
                    films: v.get("films").and_then(Value::as_bool).unwrap_or(false),
                    texts: v.get("texts").and_then(Value::as_bool).unwrap_or(false),
                })
            }
            b'F' => {
                let v = parse(&payload)?;
                // (Text from the app, cut to what a path can be.)
                let text = |v: &Value| -> Option<String> {
                    v.as_str()
                        .filter(|text| text.len() <= FETCH_PATH_MAX)
                        .map(str::to_owned)
                };
                Frame::Fetch(Fetch {
                    id: number(&v, "id"),
                    cancel: v.get("cancel").and_then(Value::as_bool).unwrap_or(false),
                    got: v.get("got").and_then(Value::as_u64),
                    window: v.get("window").and_then(Value::as_u64),
                    preview: number(&v, "preview").min(u64::from(u32::MAX)) as u32,
                    path: v.get("path").and_then(text).unwrap_or_default(),
                    bases: v
                        .get("bases")
                        .and_then(Value::as_array)
                        .map(|bases| {
                            bases
                                .iter()
                                .filter_map(text)
                                .take(FETCH_BASES_MAX)
                                .collect()
                        })
                        .unwrap_or_default(),
                    most: number(&v, "most"),
                    unless: v.get("unless").and_then(Value::as_array).and_then(|held| {
                        match held.as_slice() {
                            [size, modified] => Some((size.as_u64()?, modified.as_u64()?)),
                            _ => None,
                        }
                    }),
                })
            }
            b'P' => {
                let (Some(id), Some(mark)) = (payload.first_chunk::<8>(), payload.get(8)) else {
                    return Err(invalid("malformed frame"));
                };
                let (id, rest) = (u64::from_be_bytes(*id), &payload[9..]);
                let part = match *mark {
                    PART_BEGINS => {
                        let v = parse(rest)?;
                        Part::Begins {
                            size: number(&v, "size"),
                            path: v
                                .get("path")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            modified: number(&v, "modified"),
                            whole: match v.get("whole").and_then(Value::as_u64) {
                                Some(whole) => whole,
                                None => number(&v, "size"),
                            },
                            film: v.get("film").and_then(about_film),
                        }
                    }
                    PART_BYTES => Part::Bytes(rest.to_vec()),
                    PART_ENDS => Part::Ends,
                    PART_SAME => Part::Same,
                    PART_REFUSED => Part::Refused(String::from_utf8_lossy(rest).into_owned()),
                    // (A part of a kind a newer agent has: skipped.)
                    _ => return Ok(Frame::Unknown(kind)),
                };
                Frame::Picture(Piece { id, part })
            }
            b'G' => {
                let v = parse(&payload)?;
                let number = |name: &str| v.get(name).and_then(Value::as_u64);
                Frame::Go(Go {
                    upto: number("upto"),
                    ping: number("ping"),
                    pong: number("pong"),
                })
            }
            b'!' => Frame::Error(String::from_utf8_lossy(&payload).into_owned()),
            // Only a small one: a stream that has lost its place must
            // fail, not be read as a run of large frames to skip.
            other if payload.len() <= 64 * 1024 => Frame::Unknown(other),
            _ => return Err(invalid("unknown frame type")),
        })
    }

    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let (kind, payload) = self.encode();
        // One buffer, one write: a frame must never be interleaved with
        // another writer's.
        let mut buffer = Vec::with_capacity(payload.len() + 5);
        buffer.push(kind);
        buffer.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buffer.extend_from_slice(&payload);
        out.write_all(&buffer)?;
        out.flush()
    }

    /// Read one frame. `Ok(None)` means the stream ended cleanly between
    /// frames.
    pub fn read(input: &mut impl Read) -> io::Result<Option<Self>> {
        let mut header = [0u8; 5];
        match input.read(&mut header[..1])? {
            0 => return Ok(None),
            _ => input.read_exact(&mut header[1..])?,
        }
        let length = u32::from_be_bytes([header[1], header[2], header[3], header[4]]) as usize;
        if length > MAX_FRAME {
            return Err(invalid("frame too large"));
        }
        let mut payload = vec![0u8; length];
        input.read_exact(&mut payload)?;
        Self::decode(header[0], payload).map(Some)
    }
}

/// Claude Code hook events that drive session status.
pub const HOOK_EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "PreCompact",
    "SubagentStart",
    "SubagentStop",
];

/// Reduce the JSON Claude Code gives a status-line command to what the app
/// shows, shaped like a hook event so it can travel the same way.
///
/// `ask` asks Claude Code how it is signed in (see [`signed_in`]), and is
/// called only when the answer kept from an earlier run has grown old.
/// `files` is Claude Code's settings as they bear on the session, and
/// `told` reads what the session's auto-compact window is set to (see
/// `window`), given the report as Claude Code made it. `here` is whether
/// Claude Code named a remote control connection in the helper's
/// environment (see [`bridge_named`]).
#[cfg(test)]
pub fn slim_status(
    payload: &[u8],
    files: &Files,
    ask: impl FnOnce() -> Option<&'static str>,
    told: impl FnOnce(&Value) -> Option<Word>,
    here: bool,
) -> Option<String> {
    slim_status_and_when(payload, files, ask, told, here).map(|(slim, _)| slim)
}

/// The same, and the moment its times are counted from.
fn slim_status_and_when(
    payload: &[u8],
    files: &Files,
    ask: impl FnOnce() -> Option<&'static str>,
    told: impl FnOnce(&Value) -> Option<Word>,
    here: bool,
) -> Option<(String, u64)> {
    let full = serde_json::from_slice::<Value>(payload).ok()?;
    let transcript = full.get("transcript_path").and_then(Value::as_str);
    let plan_seen = transcript.map(|t| notes_file("plan", t));
    let version = full.get("version").and_then(Value::as_str);
    let known = Known {
        rc: match transcript {
            Some(t) => remote_control(Path::new(t), &rc_notes(t), here, version),
            None => here.then_some(true),
        },
        ttl_pinned: ttl_pinned(files),
        subscribed: plan_seen.as_ref().is_some_and(|seen| seen.exists()),
        auth: transcript.and_then(|t| signed_in(&notes_file("auth", t), epoch_now(), ask)),
        told: told(&full),
    };
    // Remember a subscription once seen: the usage windows that give it
    // away are not in every report (not after they reset, until the next
    // answer), and their absence must not read as paying per token.
    if !known.subscribed
        && has_usage_windows(&full)
        && let Some(seen) = &plan_seen
    {
        let _ = std::fs::write(seen, b"");
    }
    let now = epoch_now();
    Some((slim_status_at(payload, now, known)?, now))
}

/// A report that says what the one before it said is sent again only after so long, in
/// seconds. (Each is a packet or more from another Mac, for every session there, and there
/// is one every five seconds all day.) Not left out for good: the app goes by hearing from a
/// session at all (see `whose::QUIET` and `usage::STALE`).
const STATUS_SAME_EVERY: u64 = 20;

/// What a report says, as a number: the same for two that differ only in how long it is
/// from each to the same moment. `to` is whom it is sent to, and `by` who says it (see
/// `whose::terminal_above`): what one has said another has not.
fn status_says(slim: &str, now: u64, to: &str, by: u32) -> u64 {
    let mut said: Value = serde_json::from_str(slim).unwrap_or(Value::Null);
    let moment = |left: &mut Value, most: u64| {
        *left = match left.as_u64() {
            // (Gone by, or as far off as is ever said: not a moment.)
            Some(0) => json!("past"),
            Some(left) if left >= most => json!("far"),
            Some(left) => json!(now + left),
            None => return,
        };
    };
    if let Some(left) = said.get_mut("cache_left") {
        moment(left, CACHE_LEFT_MAX);
    }
    let limits = said.get_mut("limits").and_then(Value::as_array_mut);
    for limit in limits.into_iter().flatten() {
        if let Some(left) = limit.get_mut("resets_in") {
            moment(left, LIMIT_RESET_MAX);
        }
    }
    let said = format!("{said}\n{by}\n{to}");
    said.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// Send a report, unless it says what was sent a moment ago. `notes` has what that was, and
/// when; a report that could not be handed over is not noted. One helper at a time: of two
/// side by side the one that is noted is the one that was sent last.
fn send_status(notes: &Path, says: u64, now: u64, send: impl FnOnce() -> bool) {
    let _held = lock_notes(notes, SENT_WAIT);
    let noted = std::fs::read_to_string(notes).unwrap_or_default();
    let mut noted = noted.split(' ').map(|word| word.trim().parse::<u64>().ok());
    let (last, at) = (noted.next().flatten(), noted.next().flatten());
    // (A moment still to come is of a clock that was put back.)
    let lately = at.is_some_and(|at| at <= now && now - at < STATUS_SAME_EVERY);
    if last == Some(says) && lately {
        return;
    }
    if send() {
        let _ = std::fs::write(notes, format!("{says} {now}"));
    } else {
        let _ = std::fs::remove_file(notes);
    }
}

/// What the status helper knows beyond the report in hand.
#[derive(Clone, Copy, Debug, Default)]
struct Known {
    /// Whether remote control is on, if this run of Claude Code has let it
    /// be known (see `remote_control`).
    rc: Option<bool>,
    /// The cache lifetime was chosen by the user, so it says nothing about
    /// who is paying.
    ttl_pinned: bool,
    /// Usage windows were reported earlier in this run of Claude Code.
    subscribed: bool,
    /// How Claude Code says it is signed in, if it has been asked and has
    /// said.
    auth: Option<SignIn>,
    /// What the session's auto-compact window is set to, if that could
    /// be read.
    told: Option<Word>,
}

/// Usage windows are reported only to someone signed in with a
/// subscription.
fn has_usage_windows(full: &Value) -> bool {
    ["five_hour", "seven_day"].iter().any(|window| {
        full.get("rate_limits")
            .and_then(|limits| limits.get(*window))
            .is_some_and(|w| !w.is_null())
    })
}

/// Whether the user has fixed how long the prompt cache lasts (in the
/// environment or in settings), instead of leaving it to follow the billing.
fn ttl_pinned(files: &Files) -> bool {
    [
        "FORCE_PROMPT_CACHING_5M",
        "CLAUDE_CODE_PROMPT_CACHE_TTL",
        "ENABLE_PROMPT_CACHING_1H",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
        || files
            .own()
            .any(|settings| settings.get("promptCacheTtl").is_some_and(|v| !v.is_null()))
}

fn epoch_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ---- remote control -------------------------------------------------------
//
// Claude Code does not tell the status line whether remote control is on.
// It lets it be known in two other ways, neither of them whole:
//
// - From version 2.1.199 it names the connection in a variable of the
//   environment it gives its hooks (and the commands it runs) while one is
//   open, and takes the variable away when it closes. The hook helper notes,
//   with every event, whether it was given it. The status line may be given
//   it too, though nothing promises that: if it is, that settles it, but its
//   absence there says nothing.
// - It writes a line into the conversation's transcript when it connects
//   with the `--remote-control` flag, and when it is disconnected. Not when
//   `/remote-control` is typed later, nor when it connects again by itself,
//   which is why the transcript alone so often said nothing, or said "off"
//   when it was on again.
//
// The status-line helper puts them together: the variable in its own
// environment means on; otherwise whichever of a hook and the transcript
// spoke last. A hook that was not given the variable says "off" only for a
// Claude Code that would have given it. The transcript is read only for
// what has been added since it was last looked at, and only for lines
// written by the run of Claude Code that is going now (a resumed
// conversation's transcript still holds the lines of earlier runs).

/// The variable Claude Code names a session's remote control connection in.
pub const BRIDGE_VAR: &str = "CLAUDE_CODE_BRIDGE_SESSION_ID";

/// The first version of Claude Code to name it.
const BRIDGE_SINCE: (u64, u64, u64) = (2, 1, 199);

/// The longest version of Claude Code that is kept as a hook said it.
const VERSION_MAX: usize = 32;

/// How far back from its end a new run's transcript is read: a notice
/// written a moment before the run's first hook is the run's own. Older
/// lines in that stretch are kept out by when they were written.
const RC_LOOK_BACK: u64 = 256 * 1024;

/// Where the helper keeps its place in a transcript between runs.
fn rc_notes(transcript: &str) -> PathBuf {
    notes_file("rc", transcript)
}

/// A file of the helper's own about one transcript, kept between runs.
fn notes_file(kind: &str, transcript: &str) -> PathBuf {
    notes_in(&std::env::temp_dir(), kind, transcript)
}

/// That file, were the helper's files kept in `dir`.
fn notes_in(dir: &Path, kind: &str, transcript: &str) -> PathBuf {
    let hash = transcript.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    dir.join(format!("hexcode-{kind}-{hash:016x}"))
}

/// How long the lock on notes is waited for. Long, for what remote control is known by: the
/// status line reads a whole transcript under it, and whoever went on without it would have
/// what it wrote undone. (A session's start waits for it twice before it is sent on, and once
/// for the other, and Claude Code gives a hook five seconds.) Short, for when a report was
/// last sent: one too many does no harm.
const NOTES_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
const SENT_WAIT: std::time::Duration = std::time::Duration::from_millis(300);
const _: () = assert!(2 * NOTES_WAIT.as_millis() + SENT_WAIT.as_millis() < 4_500);

/// Keep the notes to one helper at a time. The status line and the hooks
/// run side by side, and one writing back what it read before the other
/// wrote would undo it. Held until the returned file is dropped. Waited for no longer than
/// `wait`: whoever has it then has been stopped, and Claude Code waits for this helper.
fn lock_notes(notes: &Path, wait: std::time::Duration) -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(notes.with_extension("lock"))
        .ok()?;
    let until = std::time::Instant::now() + wait;
    loop {
        // SAFETY: flock on a descriptor that is open for the whole call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Some(file);
        }
        if std::time::Instant::now() >= until {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
}

/// A time as transcripts write it (UTC, to the second), which sorts as text.
fn iso_time(epoch: u64) -> String {
    let (days, secs) = (epoch / 86_400, epoch % 86_400);
    // Days since 1970 to a calendar date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// A time to the millisecond, written just as Claude Code writes the times
/// of its transcript's lines, so that the two sort together as text.
fn iso_time_ms(epoch_ms: u64) -> String {
    format!("{}.{:03}Z", iso_time(epoch_ms / 1000), epoch_ms % 1000)
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Whether Claude Code has named a remote control connection in this
/// process's environment.
fn bridge_named() -> bool {
    std::env::var_os(BRIDGE_VAR).is_some_and(|v| !v.is_empty())
}

/// Whether a version of Claude Code is one that names its remote control
/// connection to its hooks. One that cannot be read is taken not to.
fn names_bridge(version: Option<&str>) -> bool {
    let number = |part: Option<&str>| -> Option<u64> {
        let digits: String = part?.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    let Some(version) = version else {
        return false;
    };
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let Some(major) = number(parts.next()) else {
        return false;
    };
    let minor = number(parts.next()).unwrap_or(0);
    let patch = number(parts.next()).unwrap_or(0);
    (major, minor, patch) >= BRIDGE_SINCE
}

/// What a hook was given of remote control.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HookSaw {
    /// The connection was named in its environment.
    on: bool,
    /// When it ran, as [`iso_time_ms`] writes it.
    at: String,
    /// The version of Claude Code that ran it, if the hook was told.
    version: Option<String>,
}

/// What the helpers remember of remote control between runs, for one
/// transcript.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RcNotes {
    /// How far into the transcript has been read.
    offset: u64,
    /// When this run of Claude Code began: notices from before are not its.
    since: Option<String>,
    /// What the transcript last said, and when, as it gives the time.
    said: Option<bool>,
    said_at: Option<String>,
    /// What the last hook to run was given.
    hook: Option<HookSaw>,
    /// A hook of this run has been given the connection's name. Until one
    /// has, a hook not given it is not believed: it may be that this
    /// Claude Code does not hand it on at all, whatever its version says,
    /// and the transcript knows more.
    hook_named: bool,
}

impl RcNotes {
    fn read(notes: &Path) -> Self {
        let saved: Value = std::fs::read(notes)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        let text = |name: &str| saved.get(name).and_then(Value::as_str).map(str::to_owned);
        let hook = saved
            .get("hook_rc")
            .and_then(Value::as_bool)
            .zip(text("hook_at"))
            .map(|(on, at)| HookSaw {
                on,
                at,
                version: text("hook_version"),
            });
        Self {
            offset: saved.get("offset").and_then(Value::as_u64).unwrap_or(0),
            since: text("since"),
            said: saved.get("rc").and_then(Value::as_bool),
            said_at: text("rc_at"),
            hook,
            hook_named: saved.get("hook_named").and_then(Value::as_bool) == Some(true),
        }
    }

    fn write(&self, notes: &Path) {
        let tmp = notes.with_extension(format!("{}.tmp", std::process::id()));
        let hook = self.hook.as_ref();
        let text = json!({
            "offset": self.offset,
            "since": self.since,
            "rc": self.said,
            "rc_at": self.said_at,
            "hook_rc": hook.map(|hook| hook.on),
            "hook_at": hook.map(|hook| &hook.at),
            "hook_version": hook.and_then(|hook| hook.version.as_ref()),
            "hook_named": self.hook_named,
        })
        .to_string();
        if std::fs::write(&tmp, text)
            .and_then(|()| std::fs::rename(&tmp, notes))
            .is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Whether remote control is on, by what has been noted, for a
    /// session whose status line says it runs `version` of Claude Code:
    /// `None` until this run has said either way.
    fn verdict(&self, version: Option<&str>) -> Option<bool> {
        // A hook that was not given the variable knows nothing if its
        // Claude Code would not have given it anyway, nor if no hook of
        // this run has ever been given it.
        let hook = self.hook.as_ref().filter(|hook| {
            hook.on || (self.hook_named && names_bridge(hook.version.as_deref().or(version)))
        });
        match (hook, self.said) {
            // The transcript spoke after the hook: a connection that was
            // ended or made since.
            (Some(hook), Some(said)) if self.said_at.as_ref().is_some_and(|at| *at > hook.at) => {
                Some(said)
            }
            (Some(hook), _) => Some(hook.on),
            (None, said) => said,
        }
    }
}

/// Note what a hook was given of remote control (see [`bridge_named`]),
/// for the status line to go by. Every event of every kind is noted: a
/// connection made or lost goes with no event of its own.
fn hook_saw(full: &serde_json::Map<String, Value>) {
    hook_saw_in(&std::env::temp_dir(), full, bridge_named(), epoch_ms());
}

/// The same, were the helper's files kept in `dir`, for a hook that ran at
/// `now` (in milliseconds) and was given a connection's name or not.
///
/// The hook is taken to have run a little earlier than it says: Claude
/// Code made its environment before the helper got going, and a notice in
/// the transcript written in between is the later word. Hooks come often
/// and put themselves right; a notice comes once.
fn hook_saw_in(dir: &Path, full: &serde_json::Map<String, Value>, on: bool, now: u64) {
    /// How much earlier, in milliseconds.
    const SLACK: u64 = 500;
    let Some(transcript) = full.get("transcript_path").and_then(Value::as_str) else {
        return;
    };
    let notes = notes_in(dir, "rc", transcript);
    let _held = lock_notes(&notes, NOTES_WAIT);
    let mut saved = RcNotes::read(&notes);
    let version = full
        .get("version")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .map(|v| v.chars().take(VERSION_MAX).collect());
    let at = iso_time_ms(now.saturating_sub(SLACK));
    // Of hooks run side by side, the one that ran later is kept, whichever
    // got here last.
    if saved.hook.as_ref().is_some_and(|hook| hook.at > at) {
        return;
    }
    saved.hook = Some(HookSaw { on, at, version });
    saved.hook_named |= on;
    saved.write(&notes);
}

/// A run of Claude Code is starting (a SessionStart hook): whatever its
/// transcript says about remote control so far belongs to earlier runs.
fn session_started(full: &serde_json::Map<String, Value>) {
    session_started_in(&std::env::temp_dir(), full);
}

/// The same, were the helper's files kept in `dir`.
fn session_started_in(dir: &Path, full: &serde_json::Map<String, Value>) {
    if full.get("hook_event_name").and_then(Value::as_str) != Some("SessionStart")
        // Compaction is not a new run: remote control stays as it was.
        || full.get("source").and_then(Value::as_str) == Some("compact")
    {
        return;
    }
    let Some(transcript) = full.get("transcript_path").and_then(Value::as_str) else {
        return;
    };
    let notes = notes_in(dir, "rc", transcript);
    let _held = lock_notes(&notes, NOTES_WAIT);
    // A moment's slack: the hook runs a little after the run began, and a
    // notice of connecting may have been written in between. From a
    // little before the end, then, and by time, not only by place.
    let since = iso_time(epoch_now().saturating_sub(5));
    let fresh = RcNotes {
        offset: line_before_end(Path::new(transcript), RC_LOOK_BACK),
        since: Some(since),
        ..RcNotes::default()
    };
    fresh.write(&notes);
    // Nor is it known yet who pays for this run, or how it is signed in.
    let _ = std::fs::remove_file(notes_in(dir, "plan", transcript));
    let _ = std::fs::remove_file(notes_in(dir, "auth", transcript));
    status_forgotten_in(dir, full);
}

/// The app takes a new run of Claude Code to begin with nothing known of it: whatever a
/// report says next is news. Called once the app has been told of the run (`slim`), too: a
/// report may have gone out just before that. (`payload` may be long, and is read again only
/// if it is of a run's beginning. Compaction is none.)
pub fn status_forgotten(slim: &str, payload: &[u8]) {
    let slim: Value = serde_json::from_str(slim).unwrap_or(Value::Null);
    let says = |name: &str| slim.get(name).and_then(Value::as_str);
    if says("hook_event_name") == Some("SessionStart")
        && says("source") != Some("compact")
        && let Ok(Value::Object(full)) = serde_json::from_slice(payload)
    {
        status_forgotten_in(&std::env::temp_dir(), &full);
    }
}

fn status_forgotten_in(dir: &Path, full: &serde_json::Map<String, Value>) {
    if let Some(transcript) = full.get("transcript_path").and_then(Value::as_str) {
        let notes = notes_in(dir, "sent", transcript);
        let _held = lock_notes(&notes, SENT_WAIT);
        let _ = std::fs::remove_file(&notes);
    }
}

/// Where the first whole line begins among a file's last `back` bytes: its
/// start if it is no longer than that, its end if there is none.
fn line_before_end(file: &Path, back: u64) -> u64 {
    use std::io::{Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(file) else {
        return 0;
    };
    let size = file.metadata().map_or(0, |m| m.len());
    let Some(from) = size.checked_sub(back).filter(|&from| from > 0) else {
        return 0;
    };
    // From the byte before, so that a line beginning just there counts.
    let mut tail = Vec::new();
    if file.seek(SeekFrom::Start(from - 1)).is_err()
        || file.take(back + 1).read_to_end(&mut tail).is_err()
    {
        return size;
    }
    tail.iter()
        .position(|&b| b == b'\n')
        .map_or(size, |i| from + i as u64)
}

/// Whether remote control is on, for a status line given the connection's
/// name or not (`here`), from a session that says it runs `version` of
/// Claude Code: `None` until this run of it has said either way.
fn remote_control(
    transcript: &Path,
    notes: &Path,
    here: bool,
    version: Option<&str>,
) -> Option<bool> {
    let _held = lock_notes(notes, NOTES_WAIT);
    let mut saved = RcNotes::read(notes);
    let before = saved.clone();
    // Read even when the answer is known, so that there is never much to
    // catch up on while the hooks wait for the notes.
    read_transcript(transcript, &mut saved);
    if saved != before {
        saved.write(notes);
    }
    // Given the name, it is on. Not given it says nothing: Claude Code may
    // not hand it to a status line at all.
    if here {
        return Some(true);
    }
    saved.verdict(version)
}

/// Read what has been added to the transcript since it was last read, for
/// Claude Code's notices of connecting and being disconnected.
fn read_transcript(transcript: &Path, saved: &mut RcNotes) {
    use std::io::{Seek, SeekFrom};
    /// The most read in one go; a longer transcript is caught up over
    /// several runs.
    const CHUNK: u64 = 64 * 1024 * 1024;
    let Ok(mut file) = std::fs::File::open(transcript) else {
        return;
    };
    let Ok(size) = file.metadata().map(|m| m.len()) else {
        return;
    };
    let mut offset = saved.offset;
    if size < offset {
        // Rewritten from the start: read it all again.
        offset = 0;
    }
    let mut added = Vec::new();
    if file.seek(SeekFrom::Start(offset)).is_err()
        || file.take(CHUNK).read_to_end(&mut added).is_err()
    {
        return;
    }
    // Whole lines only: the last may still be being written. Unless it is
    // a line longer than is ever read at once: that one is passed over
    // (it is no notice of Claude Code's), or reading would stop here for
    // good.
    let whole = match added.iter().rposition(|&b| b == b'\n') {
        Some(i) => i + 1,
        None if added.len() as u64 >= CHUNK => added.len(),
        None => 0,
    };
    for line in added[..whole].split(|&b| b == b'\n') {
        let mentions = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        if !mentions(b"bridge_status") && !mentions(b"Remote Control disconnected") {
            continue;
        }
        // Only Claude Code's own notices count, not a conversation that
        // happens to talk about them.
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let field = |name: &str| entry.get(name).and_then(Value::as_str);
        if field("type") != Some("system") {
            continue;
        }
        if let (Some(since), Some(at)) = (saved.since.as_deref(), field("timestamp"))
            && at < since
        {
            continue;
        }
        let content = field("content").unwrap_or("");
        let said = if content.contains("Remote Control disconnected") {
            // However it ended: the command, a lost connection, a move to
            // another conversation. Claude Code words them all this way.
            false
        } else if field("subtype") == Some("bridge_status") {
            // Connected, or else some other state of the connection.
            content.starts_with("/remote-control is active")
        } else {
            continue;
        };
        saved.said = Some(said);
        // A notice that does not say when is taken to be from when it was
        // read, which is no earlier than it was written.
        saved.said_at =
            Some(field("timestamp").map_or_else(|| iso_time_ms(epoch_ms()), str::to_owned));
    }
    saved.offset = offset + whole as u64;
}

// ---- how the session is signed in ------------------------------------------
//
// Claude Code says how it is signed in when asked (`claude auth status`),
// which settles what the reports only hint at: whether a session is on a
// subscription or pays per token with an API key. The status-line helper
// asks, in its own environment, which is the session's: the same API key in
// it, the same settings folder, the same PATH. It asks when a session's
// first status line is made and every few minutes after that, and keeps
// the answer in between, as it keeps its place in the transcript. Of the
// answer only the one word is kept or sent on: the rest names the account.

/// Claude Code's words for how it is signed in: nobody is; a Claude
/// subscription, by a login or by a long-lived token; an API key, given
/// outright or fetched by a helper; a cloud provider.
pub const AUTH_NONE: &str = "none";
pub const AUTH_CLAUDE_AI: &str = "claude.ai";
pub const AUTH_OAUTH_TOKEN: &str = "oauth_token";
pub const AUTH_API_KEY: &str = "api_key";
pub const AUTH_API_KEY_HELPER: &str = "api_key_helper";
pub const AUTH_THIRD_PARTY: &str = "third_party";
pub const AUTH_METHODS: [&str; 6] = [
    AUTH_NONE,
    AUTH_CLAUDE_AI,
    AUTH_OAUTH_TOKEN,
    AUTH_API_KEY,
    AUTH_API_KEY_HELPER,
    AUTH_THIRD_PARTY,
];
/// A word of the helper's own, in place of Claude Code's `api_key`: there
/// is an API key in the environment, which Claude Code reports whether or
/// not it uses it, and the user has told Claude Code not to.
pub const AUTH_KEY_DECLINED: &str = "key_declined";
/// Every word that is ever kept or sent on: Claude Code's, and that one.
pub const AUTH_WORDS: [&str; 7] = [
    AUTH_NONE,
    AUTH_CLAUDE_AI,
    AUTH_OAUTH_TOKEN,
    AUTH_API_KEY,
    AUTH_API_KEY_HELPER,
    AUTH_THIRD_PARTY,
    AUTH_KEY_DECLINED,
];

/// Set in the environment of sessions that must not have Claude Code asked
/// how it is signed in: those of the app run offscreen, for tests, which
/// have no business with anyone's real sign-in.
pub const AUTH_UNASKED: &str = "HEXCODE_NO_SIGN_IN_CHECK";

/// The variable an API key is given in, and what Claude Code calls a key
/// that came from it.
const API_KEY_VAR: &str = "ANTHROPIC_API_KEY";

/// How long an answer stands before Claude Code is asked again, in
/// seconds (asking may cost it a request over the network, so not often);
/// how long after asking another helper may ask, if that asking is not
/// known to have come to an end (the helper was stopped half way), which
/// is twice as long each time that happens again, up to the first; and
/// how long the last answer is believed while asking again fails.
const AUTH_ASK_EVERY: u64 = 3 * 60;
const AUTH_ASK_AGAIN: u64 = 5;
const AUTH_BELIEVED: u64 = 10 * 60;
/// How long Claude Code is given to answer. It takes a fraction of a
/// second; a status line must not wait long for it.
const AUTH_ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How a session is signed in, as a status line says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SignIn {
    /// One of [`AUTH_WORDS`].
    word: &'static str,
    /// Claude Code has said, earlier in this run of it, that it was signed
    /// in with a subscription. A session that says something else now has
    /// changed part way, whatever of the subscription its reports still
    /// carry.
    subscribed_before: bool,
}

/// What the helper remembers between runs of asking Claude Code how it is
/// signed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AuthNotes {
    /// The last answer, and when it was given.
    auth: Option<(&'static str, u64)>,
    /// When Claude Code was last asked, and whether that asking has come
    /// to an end, with an answer or without.
    asked: Option<(u64, bool)>,
    /// How many askings in a row before that one did not come to an end.
    unended: u32,
    /// An answer in this run of Claude Code has been a subscription.
    subscribed: bool,
}

impl AuthNotes {
    fn read(notes: &Path) -> Self {
        let saved: Value = std::fs::read(notes)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        let time = |name: &str| saved.get(name).and_then(Value::as_u64);
        let auth = saved
            .get("auth")
            .and_then(Value::as_str)
            .and_then(auth_word);
        Self {
            auth: auth.zip(time("at")),
            asked: time("asked").map(|at| {
                let done = saved.get("answered").and_then(Value::as_bool);
                (at, done.unwrap_or(false))
            }),
            unended: time("unended").map_or(0, |count| count.min(32) as u32),
            subscribed: saved.get("subscribed").and_then(Value::as_bool) == Some(true),
        }
    }

    fn write(&self, notes: &Path) {
        let tmp = notes.with_extension(format!("{}.tmp", std::process::id()));
        let text = json!({
            "auth": self.auth.map(|(auth, _)| auth),
            "at": self.auth.map(|(_, at)| at),
            "asked": self.asked.map(|(at, _)| at),
            "answered": self.asked.is_some_and(|(_, done)| done),
            "unended": self.unended,
            "subscribed": self.subscribed,
        })
        .to_string();
        if std::fs::write(&tmp, text)
            .and_then(|()| std::fs::rename(&tmp, notes))
            .is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Whether Claude Code is to be asked at `now`: it never has been, or
    /// not for a while, or the helper that was asking never said how it
    /// went. That last is waited for longer each time it happens again: a
    /// status line that is stopped whenever it asks must not go on asking
    /// with every one made. (Nor is a time of asking that is still to
    /// come believed: the clock has been put back.)
    fn due(&self, now: u64) -> bool {
        match self.asked {
            None => true,
            Some((at, _)) if at > now => true,
            Some((at, true)) => now - at >= AUTH_ASK_EVERY,
            Some((at, false)) => {
                let wait = AUTH_ASK_AGAIN << self.unended.min(8);
                now - at >= wait.min(AUTH_ASK_EVERY)
            }
        }
    }

    /// How the session is signed in, as far as is known at `now`: the
    /// last answer, while it is not too old to believe.
    fn known(&self, now: u64) -> Option<SignIn> {
        let (word, at) = self.auth?;
        let subscription = matches!(word, AUTH_CLAUDE_AI | AUTH_OAUTH_TOKEN);
        (now.saturating_sub(at) <= AUTH_BELIEVED).then_some(SignIn {
            word,
            subscribed_before: self.subscribed && !subscription,
        })
    }
}

/// One of [`AUTH_WORDS`], if `word` is one: the word from that list, so
/// that nothing but those words can ever be kept or sent on.
fn auth_word(word: &str) -> Option<&'static str> {
    AUTH_WORDS.iter().copied().find(|known| *known == word)
}

/// What to say of how Claude Code is signed in, out of what `claude auth
/// status` printed. Nothing if that cannot be read, or its word is not one
/// known here: not knowing is never taken for an API key.
///
/// Two of its words are not taken as they stand. Nobody signed in is said
/// only if it also says outright that nobody is logged in: a setup that
/// reaches Claude some other way can be called `none` while it works, and
/// must not be told to log in. And an API key that comes from the
/// environment is reported whether or not Claude Code uses it. It uses
/// such a key once the user has approved it, and keeps a note of the ones
/// they declined, which is looked at here: `key` is the key in the
/// environment, and `config` reads Claude Code's own settings file, asked
/// for only in that case. A key that was declined is said to be that, so
/// that someone who keeps a key about for other tools is not warned about
/// sessions that do not use it. If the note cannot be read the key
/// stands: wrongly warning is the safe way to be wrong.
fn auth_said(
    printed: &[u8],
    key: Option<&str>,
    config: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<&'static str> {
    // (Whatever else was printed around it is passed over.)
    let from = printed.iter().position(|&b| b == b'{')?;
    let to = printed.iter().rposition(|&b| b == b'}')?;
    let said: Value = serde_json::from_slice(printed.get(from..=to)?).ok()?;
    let method = said.get("authMethod")?.as_str()?;
    let method = AUTH_METHODS
        .iter()
        .copied()
        .find(|known| *known == method)?;
    match method {
        AUTH_NONE => {
            let out = said.get("loggedIn").and_then(Value::as_bool) == Some(false);
            out.then_some(AUTH_NONE)
        }
        AUTH_API_KEY => {
            let from_env = said.get("apiKeySource").and_then(Value::as_str) == Some(API_KEY_VAR);
            let declined = from_env
                && key.is_some_and(|key| config().is_some_and(|config| key_declined(&config, key)));
            Some(if declined {
                AUTH_KEY_DECLINED
            } else {
                AUTH_API_KEY
            })
        }
        method => Some(method),
    }
}

/// Whether Claude Code's settings file (`config`, as it is on disk) says
/// the user declined the API key `key`. Claude Code keeps the keys it has
/// asked about by their last twenty characters, those approved and those
/// declined. Only that is looked at, and nothing of the file or the key
/// is kept.
fn key_declined(config: &[u8], key: &str) -> bool {
    let Ok(config) = serde_json::from_slice::<Value>(config) else {
        return false;
    };
    let from = key.chars().count().saturating_sub(20);
    let tail: String = key.chars().skip(from).collect();
    let listed = |list: &str| {
        config
            .get("customApiKeyResponses")
            .and_then(|responses| responses.get(list))
            .and_then(Value::as_array)
            .is_some_and(|keys| keys.iter().any(|kept| kept.as_str() == Some(&tail)))
    };
    !tail.is_empty() && listed("rejected") && !listed("approved")
}

/// Where Claude Code keeps its settings file: in the folder named by
/// `config_dir` (`CLAUDE_CONFIG_DIR`) if there is one, else in `home`.
fn claude_config(config_dir: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    config_dir
        .filter(|dir| !dir.as_os_str().is_empty())
        .or(home)
        .map(|dir| dir.join(".claude.json"))
}

/// How the session is signed in, for the status line being made at `now`.
/// `notes` is where the answer is kept between runs, and `ask` asks Claude
/// Code, giving the word for its answer (see [`auth_said`]) if it gave
/// one in time. It is asked only when that is due.
///
/// Asking that fails is not knowing: the last answer stands for a while
/// yet (one slow answer on a busy machine must not make a session's
/// billing flicker), and then nothing is said, which leaves the app with
/// what is worked out from the reports, as before any of this.
fn signed_in(notes: &Path, now: u64, ask: impl FnOnce() -> Option<&'static str>) -> Option<SignIn> {
    let mut kept = AuthNotes::read(notes);
    if kept.due(now) {
        // Said before asking, so that the helpers running beside this one
        // (hooks and status lines overlap) do not all ask at once.
        kept.unended = match kept.asked {
            Some((_, false)) => kept.unended.saturating_add(1),
            _ => 0,
        };
        kept.asked = Some((now, false));
        kept.write(notes);
        if let Some(word) = ask().and_then(auth_word) {
            kept.auth = Some((word, now));
            kept.subscribed |= matches!(word, AUTH_CLAUDE_AI | AUTH_OAUTH_TOKEN);
        }
        kept.asked = Some((now, true));
        kept.unended = 0;
        kept.write(notes);
    }
    kept.known(now)
}

/// Where the `claude` program is: in a folder of the PATH this helper was
/// given, which is the session's own, or failing that where Claude Code's
/// installers put it. Only a program of that name is ever run, and never
/// one in a folder not named in full: a PATH with `.` in it must not have
/// a project's own `claude` run.
fn find_claude(path: Option<&std::ffi::OsStr>, home: Option<&Path>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let on_path = path.into_iter().flat_map(std::env::split_paths);
    let own = home
        .into_iter()
        .flat_map(|home| [home.join(".local/bin"), home.join(".claude/local")]);
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    on_path
        .chain(own)
        .chain(shared)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("claude"))
        .find(|file| {
            std::fs::metadata(file)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

/// Run a program and give what it printed, if it came to an end within
/// `wait`. However it goes, nothing is waited for longer than that, and
/// nothing is left running: the program is started in a process group of
/// its own, and whatever is in the group when the program ends, or when
/// time is up, is ended with it. (A program that is a script may start
/// others. One of those still holding the pipe would otherwise be waited
/// for, and one left behind each time would add up.)
fn run_bounded(program: &Path, args: &[&str], wait: std::time::Duration) -> Option<Vec<u8>> {
    use std::{
        os::{fd::AsRawFd, unix::process::CommandExt},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    /// The most of what it prints that is kept.
    const MOST: usize = 64 * 1024;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let group = child.id() as libc::pid_t;
    let end = |child: &mut std::process::Child| {
        // Before the program is reaped: until then its number is its own,
        // and the group's.
        // SAFETY: a signal to a process group this function made.
        unsafe { libc::kill(-group, libc::SIGKILL) };
        let _ = child.wait();
    };
    let Some(mut out) = child.stdout.take() else {
        end(&mut child);
        return None;
    };
    // Read without waiting: what is there is taken, and no more is waited
    // for than the time allows.
    // SAFETY: fcntl on a descriptor that is open for the whole call.
    let unblocked = unsafe {
        let flags = libc::fcntl(out.as_raw_fd(), libc::F_GETFL);
        flags >= 0 && libc::fcntl(out.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
    };
    if !unblocked {
        end(&mut child);
        return None;
    }
    let give_up = Instant::now() + wait;
    let mut printed = Vec::new();
    let mut chunk = [0u8; 4096];
    let ended = loop {
        // Looked at first, so that all it printed before it ended is
        // read below.
        // SAFETY: waitid fills in a record that lives for the call; with
        // WNOWAIT the program is only looked at, not reaped.
        let gone = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
            libc::waitid(libc::P_PID, group as libc::id_t, &mut info, options) != 0
                || info.si_pid != 0
        };
        loop {
            match out.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let room = MOST.saturating_sub(printed.len());
                    printed.extend_from_slice(&chunk[..n.min(room)]);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        if gone {
            break true;
        }
        if Instant::now() >= give_up {
            break false;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    end(&mut child);
    ended.then_some(printed)
}

/// Ask Claude Code how it is signed in, and give the word for its answer
/// (see [`auth_said`]). It says how whether or not anyone is signed in
/// (it fails when nobody is, having said so), so how it ended is not
/// looked at. Run in this helper's own environment, which is the
/// session's. This is the only place a program is run for the answer, and
/// only the status line of a real session comes here.
fn ask_claude() -> Option<&'static str> {
    if std::env::var_os(AUTH_UNASKED).is_some() {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let claude = find_claude(std::env::var_os("PATH").as_deref(), home.as_deref())?;
    let printed = run_bounded(&claude, &["auth", "status", "--json"], AUTH_ASK_WAIT)?;
    let key = std::env::var(API_KEY_VAR).ok();
    auth_said(&printed, key.as_deref(), || {
        let config_dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        let file = claude_config(config_dir.as_deref(), home.as_deref())?;
        let mut config = Vec::new();
        std::fs::File::open(file)
            .ok()?
            .take(64 * 1024 * 1024)
            .read_to_end(&mut config)
            .ok()?;
        Some(config)
    })
}

/// Set in the environment of the user's own status-line command.
const STATUS_GUARD: &str = "HEXCODE_STATUS_LINE";

/// How a session's usage is paid for: within a subscription plan, from
/// usage credits on top of one, or per token (an API key or a cloud
/// provider).
pub const BILLING_PLAN: &str = "plan";
pub const BILLING_CREDITS: &str = "credits";
pub const BILLING_API: &str = "api";

/// How often Claude Code is asked to run the status line when nothing
/// else prompts it.
const STATUS_REFRESH_SECS: u64 = 5;

/// Longest time to a cache expiry that is believed.
pub const CACHE_LEFT_MAX: u64 = 24 * 60 * 60;

/// The most usage windows passed on from one report, the longest name one
/// may have, and the longest time to a reset that is believed. The app
/// holds what it is sent to the same limits.
pub const LIMITS_MOST: usize = 8;
pub const LIMIT_NAME_MAX: usize = 32;
pub const LIMIT_RESET_MAX: u64 = 366 * 24 * 60 * 60;

/// Whether a usage window's name is one to pass on: short, beginning with
/// a letter or a digit, and made of nothing but those, `_`, `-` and `.`.
pub fn limit_name_ok(name: &str) -> bool {
    (1..=LIMIT_NAME_MAX).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// Where a usage window goes among the others: the five-hour one, the
/// weekly one, then the rest by name.
pub fn limit_rank(name: &str) -> (u8, &str) {
    let rank = match name {
        "five_hour" => 0,
        "seven_day" => 1,
        _ => 2,
    };
    (rank, name)
}

/// The usage windows of the account a report came from, as the app shows
/// them: every entry of `rate_limits` that says how much is used, whatever
/// it is called, so that a window Claude Code starts reporting some day
/// needs nothing new here. A reset is given as seconds from now, as the
/// cache's expiry is. A window whose reset has passed is left out: its
/// figure is for a time that is over.
fn usage_windows(full: &Value, now: u64) -> Vec<Value> {
    let Some(limits) = full.get("rate_limits").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut windows: Vec<(&str, f64, Option<u64>)> = limits
        .iter()
        .filter(|(name, _)| limit_name_ok(name))
        .filter_map(|(name, window)| {
            let used = window.as_object()?.get("used_percentage")?.as_f64()?;
            let left = match window.get("resets_at").and_then(Value::as_f64) {
                Some(at) if at <= now as f64 => return None,
                Some(at) => Some(((at - now as f64) as u64).min(LIMIT_RESET_MAX)),
                None => None,
            };
            Some((name.as_str(), used.clamp(0.0, 100.0), left))
        })
        .collect();
    windows.sort_by_key(|(name, ..)| limit_rank(name));
    windows.truncate(LIMITS_MOST);
    windows
        .into_iter()
        .map(|(name, used, left)| {
            let mut window = serde_json::Map::new();
            window.insert("name".into(), json!(name));
            window.insert("used".into(), json!(used));
            if let Some(left) = left {
                window.insert("resets_in".into(), json!(left));
            }
            Value::Object(window)
        })
        .collect()
}

fn slim_status_at(payload: &[u8], now: u64, known: Known) -> Option<String> {
    let full: Value = serde_json::from_slice(payload).ok()?;
    full.as_object()?;
    let at = |path: &[&str]| {
        path.iter()
            .try_fold(&full, |v, key| v.get(*key))
            .filter(|v| !v.is_null())
            .cloned()
    };
    let mut slim = serde_json::Map::new();
    slim.insert("hook_event_name".into(), json!(STATUS_EVENT));
    for (name, path) in [
        ("session_id", &["session_id"][..]),
        ("session_name", &["session_name"]),
        ("model", &["model", "display_name"]),
        // And the name Claude Code itself takes for that model, which is
        // what another session is started with to have the same one (see
        // `agent::lateral`). An app from before this has no use for it.
        (MODEL_ID, &["model", "id"]),
        ("effort", &["effort", "level"]),
        ("context", &["context_window", "used_percentage"]),
        ("cost", &["cost", "total_cost_usd"]),
        // A worktree session works in its worktree, not where it started.
        ("dir", &["worktree", "path"]),
        ("dir", &["workspace", "project_dir"]),
    ] {
        if !slim.contains_key(name)
            && let Some(value) = at(path)
        {
            slim.insert(name.into(), value);
        }
    }
    // The model's whole window and the tokens in it now: the percentage
    // above is of the auto-compact window, which is said nowhere, and with
    // the tokens it gives that window away (see `cap`). Whole numbers
    // within bounds, or not passed on.
    for (name, path) in [
        (
            "context_size",
            &["context_window", "context_window_size"][..],
        ),
        ("context_tokens", &["context_window", "total_input_tokens"]),
    ] {
        if let Some(tokens) = at(path)
            .and_then(|v| v.as_f64())
            .filter(|tokens| (0.0..=crate::cap::MOST as f64).contains(tokens))
        {
            slim.insert(name.into(), json!(tokens as u64));
        }
    }
    // And what that window is set to, where it is set somewhere that
    // could be read: then it need not be worked out. Only what it comes
    // to and where it was found; an app from before this was said has no
    // use for the word and passes over it.
    if let Some(told) = known.told {
        slim.insert(WINDOW_SET.into(), told.to_json());
    }
    // The project the session belongs to: where it was started, or for a
    // session in a worktree, the directory the worktree was made in. As a
    // person would write it, so that it reads the same from any machine.
    let project = at(&["worktree", "original_cwd"])
        .or_else(|| at(&["workspace", "project_dir"]))
        .and_then(|dir| dir.as_str().map(str::to_owned));
    if let Some(dir) = project {
        let project = std::path::Path::new(crate::history::project_of(&dir));
        // (By the name it has on this disk, and whether the disk would take
        // it written with other capitals for the same: another Mac's app
        // has no other way to know which folders are one.)
        let real = crate::dirs::as_spelled(project);
        slim.insert("project".into(), json!(crate::dirs::display_path(&real)));
        if let Some(apart) = crate::dirs::tells_capitals_apart(&real) {
            slim.insert("capitals_apart".into(), json!(apart));
        }
    }
    // Who pays. Claude Code does not say outright, but two things give it
    // away. Usage windows are reported only to someone signed in with a
    // subscription; and on a subscription the main conversation's cache
    // lasts an hour while the plan covers the usage, five minutes once it
    // is drawing on paid usage credits. Nothing is said until the main
    // conversation has had an answer (when the cache figures appear):
    // before that there is nothing to go on.
    //
    // A user who has fixed the cache's lifetime themselves has taken that
    // second sign away. Then the windows have to do: credits are drawn on
    // only once one of them is used up.
    let subscribed = has_usage_windows(&full);
    let used_up = ["five_hour", "seven_day"].iter().any(|window| {
        at(&["rate_limits", window, "used_percentage"])
            .and_then(|v| v.as_f64())
            .is_some_and(|used| used >= 100.0)
    });
    let ttl = at(&["prompt_cache", "ttl"]);
    let answered = at(&["prompt_cache"]).is_some();
    let billing = match (subscribed, ttl.as_ref().and_then(Value::as_str)) {
        (true, _) if known.ttl_pinned && used_up => Some(BILLING_CREDITS),
        (true, _) if known.ttl_pinned => Some(BILLING_PLAN),
        (true, Some("5m")) => Some(BILLING_CREDITS),
        (true, _) => Some(BILLING_PLAN),
        // The windows are not in every report of a subscriber's session.
        (false, _) if answered && known.subscribed => Some(BILLING_PLAN),
        (false, _) if answered => Some(BILLING_API),
        (false, _) => None,
    };
    if let Some(billing) = billing {
        slim.insert("billing".into(), json!(billing));
    }
    // And how Claude Code says it is signed in, where it has been asked:
    // the app puts the two together (see `billing`). Said beside what was
    // worked out, not in its place, which an app that knows nothing of
    // this still reads as it always did.
    if let Some(auth) = known.auth {
        slim.insert("auth".into(), json!(auth.word));
        if auth.subscribed_before {
            slim.insert("subscribed_before".into(), json!(true));
        }
    }
    if let Some(rc) = known.rc {
        slim.insert("rc".into(), json!(rc));
    }
    // When the prompt cache expires, as seconds from now: this machine's
    // clock and the app's need not agree, but both can count seconds.
    if let Some(expires) = at(&["prompt_cache", "expires_at"]).and_then(|v| v.as_f64()) {
        let left = (expires - now as f64).clamp(0.0, CACHE_LEFT_MAX as f64);
        slim.insert("cache_left".into(), json!(left as u64));
    }
    // How much of the account's plan is used: the same for every session
    // signed in to it, and shown once for each machine.
    let limits = usage_windows(&full, now);
    if !limits.is_empty() {
        slim.insert("limits".into(), Value::Array(limits));
    }
    Some(Value::Object(slim).to_string())
}

/// The status-line command the user has set up for themselves, if any: ours
/// takes its place in the session, so ours runs theirs and shows its output.
/// Looked up on every run, so a change takes effect at once.
///
/// `files` is the settings that apply to the session, which are read once
/// for each report and for everything that goes by them (see
/// `window::Files`): only plain files of a settings file's size, so that
/// something else in a settings file's place cannot keep a status line
/// waiting.
fn user_status_command(files: &Files) -> Option<String> {
    files.own().find_map(|settings| {
        let line = settings.get("statusLine")?;
        (line.get("type").and_then(Value::as_str) == Some("command"))
            .then(|| {
                line.get("command")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .flatten()
            .filter(|command| !command.trim().is_empty())
    })
}

/// The body of the status-line command installed in each session: pass what
/// Claude Code reports on to the app with `send`, then print whatever the
/// user's own status line prints, so theirs still shows. `args` is what
/// the command was told of the session's arguments (see
/// `window::passed_on`), and `to` whom `send` sends it to; `send` says whether it could.
pub fn run_status_line(args: &[String], to: &str, send: impl FnOnce(&str) -> bool) {
    use std::{
        io::{Read, Seek, Write},
        os::unix::{fs::OpenOptionsExt, process::CommandExt},
    };
    // Run by ourselves (the user's status line turned out to be this very
    // command): stop here rather than go round for ever.
    if std::env::var_os(STATUS_GUARD).is_some() {
        return;
    }
    let mut payload = Vec::new();
    if std::io::stdin()
        .take(16 * 1024 * 1024)
        .read_to_end(&mut payload)
        .is_err()
    {
        return;
    }
    // Claude Code's settings for this session, read the once.
    let files = serde_json::from_slice::<Value>(&payload)
        .map(|full| Files::of(&full))
        .unwrap_or_default();
    let told = |full: &Value| crate::window::read(full, &files, args);
    let slim = slim_status_and_when(&payload, &files, ask_claude, told, bridge_named());
    if let Some((slim, now)) = slim {
        let full = serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null);
        match full.get("transcript_path").and_then(Value::as_str) {
            Some(transcript) => {
                let notes = notes_file("sent", transcript);
                let says = status_says(&slim, now, to, crate::whose::terminal_above());
                send_status(&notes, says, now, || send(&slim));
            }
            None => {
                send(&slim);
            }
        }
    }
    let Some(command) = user_status_command(&files) else {
        return;
    };
    // Become the user's command rather than run it as a child: Claude Code
    // stops a status line that is taking too long by killing this process,
    // and a child would be left running. It reads what Claude Code sent
    // from a file with no name.
    let path = std::env::temp_dir().join(format!("hexcode-status-{}", std::process::id()));
    let Ok(mut file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    if file.write_all(&payload).is_err() || file.rewind().is_err() {
        return;
    }
    // Only returns if it could not be run.
    let _ = std::process::Command::new("/bin/sh")
        .args(["-c", &command])
        .env(STATUS_GUARD, "1")
        .stdin(std::process::Stdio::from(file))
        .exec();
}

/// Settings for `claude --settings` that run `command` on every status
/// hook. The command receives the hook's JSON on standard input.
pub fn hook_settings(command: &str, status_command: &str) -> String {
    let entry = json!([{ "hooks": [{ "type": "command", "command": command, "timeout": 5 }] }]);
    let hooks: serde_json::Map<String, Value> = HOOK_EVENTS
        .iter()
        .map(|name| ((*name).to_owned(), entry.clone()))
        .collect();
    serde_json::to_string_pretty(&json!({
        "hooks": hooks,
        // Also run every few seconds: some of what it reports changes with
        // no event to prompt it (remote control connecting, a moment after
        // the session starts or after `/remote-control`).
        "statusLine": {
            "type": "command",
            "command": status_command,
            "refreshInterval": STATUS_REFRESH_SECS,
        },
    }))
    .unwrap_or_default()
}

/// A session's status-line command: `command`, and after it what the
/// command is told of the session's arguments, where any of them bear on
/// its auto-compact window (see `window::passed_on`). For a session none
/// of whose do, the command is as it was before anything was told.
pub fn status_command(command: String, args: &[String]) -> String {
    match crate::window::passed_on(args) {
        Some(passed) => format!("{command} {passed}"),
        None => command,
    }
}

/// Quote a string for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Reduce a hook's JSON payload to the fields in [`HOOK_FIELDS`]. Returns
/// `None` if the payload is not a JSON object.
pub fn slim_hook_payload(payload: &[u8]) -> Option<String> {
    slim_hook(payload, false)
}

/// The same; `last`: with the last that was said in a turn that has ended, as much of
/// it as is passed on.
pub fn slim_hook(payload: &[u8], last: bool) -> Option<String> {
    let Ok(Value::Object(full)) = serde_json::from_slice::<Value>(payload) else {
        return None;
    };
    session_started(&full);
    hook_saw(&full);
    let mut slim: serde_json::Map<String, Value> = HOOK_FIELDS
        .iter()
        .filter_map(|name| full.get(*name).map(|v| ((*name).to_owned(), v.clone())))
        .collect();
    // Of the background tasks, only the subagents still running, and only
    // their ids: the list can be long, and each task carries a description.
    if let Some(running) = running_subagents(&full) {
        let tasks: Vec<Value> = running
            .iter()
            .map(|id| json!({ "id": id, "type": SUBAGENT_TASK }))
            .collect();
        slim.insert(BACKGROUND_TASKS.into(), Value::Array(tasks));
    }
    let ended = full.get("hook_event_name").and_then(Value::as_str) == Some("Stop");
    if last
        && ended
        && let Some(said) = full.get(LAST_SAID).and_then(Value::as_str)
    {
        slim.insert(LAST_SAID.into(), Value::String(clip_said(said)));
    }
    Some(Value::Object(slim).to_string())
}

/// The end of what was said, where it is longer than is passed on: what it came to is
/// said last.
pub fn clip_said(said: &str) -> String {
    let said = said.trim();
    let count = said.chars().count();
    match count.checked_sub(LAST_SAID_MAX) {
        None | Some(0) => said.to_owned(),
        Some(over) => {
            let end: String = said.chars().skip(over + 1).collect();
            format!("…{end}")
        }
    }
}

/// Whether text is something a session may put on the clipboard: there is
/// some, and no more than [`CLIPBOARD_MAX`].
pub fn clipboard_fits(text: &str) -> bool {
    !text.is_empty() && text.len() <= CLIPBOARD_MAX
}

/// Word that a session's program copied `text`, shaped like a hook event so
/// that it can travel the same way: a build of the app that knows nothing of
/// it takes it for an event it has no use for. `None` for text that may not
/// be copied (see [`clipboard_fits`]).
///
/// The text is in hex, so that the event's length follows from the text's.
/// Written as JSON text, a quote or a control character takes several
/// bytes, and takes them twice over, an event being sent as JSON text
/// itself: the most that may be copied would not be sure to fit in a frame.
pub fn clipboard_event(text: &str) -> Option<String> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    if !clipboard_fits(text) {
        return None;
    }
    let mut event = String::with_capacity(CLIPBOARD_EVENT_MAX.min(text.len() * 2 + 64));
    event.push_str(CLIPBOARD_HEAD);
    for byte in text.bytes() {
        event.push(char::from(DIGITS[usize::from(byte >> 4)]));
        event.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    event.push_str(CLIPBOARD_TAIL);
    Some(event)
}

/// Whether an event is word of a copy, going by how it begins. It is not
/// read to find out: it can be megabytes long, and the agent asks this of
/// every event it holds.
pub fn is_clipboard_event(event: &[u8]) -> bool {
    event.starts_with(CLIPBOARD_HEAD.as_bytes())
}

/// The text an event says was copied. `None` if the event is not word of a
/// copy, is not all there, or holds what may not be copied.
pub fn clipboard_text(event: &str) -> Option<String> {
    let hex = event
        .strip_prefix(CLIPBOARD_HEAD)?
        .strip_suffix(CLIPBOARD_TAIL)?;
    if hex.len() > 2 * CLIPBOARD_MAX {
        return None;
    }
    String::from_utf8(from_hex(hex)?)
        .ok()
        .filter(|text| clipboard_fits(text))
}

/// The field of a `Stop` or `SubagentStop` hook that lists what the session
/// still has running in the background, and what a subagent is called there.
const BACKGROUND_TASKS: &str = "background_tasks";
const SUBAGENT_TASK: &str = "subagent";
/// What a listed task's status may say if it is over. Claude Code documents
/// only `running`, so these are guesses at the words it would use.
const TASK_OVER: [&str; 14] = [
    "completed",
    "complete",
    "done",
    "finished",
    "succeeded",
    "failed",
    "error",
    "killed",
    "cancelled",
    "canceled",
    "stopped",
    "interrupted",
    "aborted",
    "timeout",
];
/// A kind of subagent whose start and end Claude Code does not report to
/// hooks like ours (it fetches a web page, and is waited for). Its tool
/// calls are no reason to start counting it, and nor is its being listed:
/// it would never be seen to end.
pub const UNREPORTED_AGENT: &str = "web-fetch";

/// A subagent's id or kind as it is kept: no longer than [`AGENT_ID_MAX`].
pub fn clip_agent_id(id: &str) -> String {
    id.chars().take(AGENT_ID_MAX).collect()
}

/// The subagents a hook's list of background tasks shows as still running,
/// by id (empty for one listed without). `None` if the hook has no such
/// list, which is not the same as a list with no subagents in it. Reads a
/// hook's own JSON and what [`slim_hook_payload`] makes of it alike.
pub fn running_subagents(payload: &serde_json::Map<String, Value>) -> Option<Vec<String>> {
    let tasks = payload.get(BACKGROUND_TASKS)?.as_array()?;
    let text = |task: &Value, name: &str| -> String {
        let value = task.get(name).and_then(Value::as_str).unwrap_or("");
        clip_agent_id(value)
    };
    let mut running: Vec<String> = Vec::new();
    for task in tasks.iter().take(TASKS_READ_MAX) {
        // The list is of tasks in flight; one that says it is over all the
        // same is not counted.
        let over = TASK_OVER.contains(&text(task, "status").to_ascii_lowercase().as_str());
        let unreported = text(task, "agent_type") == UNREPORTED_AGENT;
        if !text(task, "type").eq_ignore_ascii_case(SUBAGENT_TASK) || over || unreported {
            continue;
        }
        let id = text(task, "id");
        // One subagent is not counted twice for being listed twice.
        if !id.is_empty() && running.contains(&id) {
            continue;
        }
        running.push(id);
        if running.len() == AGENT_TASKS_MAX {
            break;
        }
    }
    Some(running)
}

/// Whether text could be the agent's name for a session: it is put in the
/// names of files and in command lines.
pub fn session_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Word that a session was started on a machine by something other than
/// the app: by a command there, at the asking of another session (see
/// `agent::lateral`). The command hands it to the daemon of every other
/// session on the machine, as a helper hands over a hook event, and each
/// passes it on to the app that is connected to it, which then looks at
/// the machine for sessions it does not have. It says only which session:
/// what the session is, the app asks the machine. (It has none of the
/// fields a hook event has, so an app from before this takes it for an
/// event it has no use for.)
pub fn added_event(id: &str) -> String {
    json!({ "hook_event_name": ADDED_EVENT, "id": id }).to_string()
}

/// The session an event says was started, if the event is such word.
pub fn added_id(event: &str) -> Option<String> {
    // Looked for before it is read: nearly every event is something else.
    if !event.contains(ADDED_EVENT) {
        return None;
    }
    let v: Value = serde_json::from_str(event).ok()?;
    (v.get("hook_event_name")?.as_str()? == ADDED_EVENT).then_some(())?;
    v.get("id")?
        .as_str()
        .filter(|id| session_id_ok(id))
        .map(str::to_owned)
}

/// A name is one short line that could not be taken for an option.
pub fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 64
        && name.trim() == name
        && !name.starts_with('-')
        && !name.chars().any(char::is_control)
}

/// A model as Claude Code names them: a word of letters, figures and the
/// few marks its names have (`opus[1m]`, `claude-opus-5-5`).
pub fn model_ok(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:[]/@".contains(c))
}

/// An effort is one small word.
pub fn effort_ok(effort: &str) -> bool {
    !effort.is_empty() && effort.len() <= 16 && effort.chars().all(|c| c.is_ascii_lowercase())
}

/// An auto-compact window as Claude Code takes one: `auto`, or a number
/// of tokens it would go by.
pub fn autocompact_ok(value: &str) -> bool {
    value.len() <= 16
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._,+".contains(c))
        && crate::cap::Asked::read(value).is_some()
}

/// A folder as a session's description may name one: some text, not too
/// long, with nothing in it that is not for showing.
pub fn folder_ok(dir: &str) -> bool {
    !dir.trim().is_empty() && dir.len() <= 4096 && !dir.chars().any(char::is_control)
}

/// Something a session or a machine said, as one line fit to print: what
/// is not for showing is taken out, and it is cut where a title is.
pub fn one_line(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.trim().chars().take(160).collect::<String>()
}

/// What a session started from its own machine is run with: the whole of
/// it. Such a session is given these and no other word (see `lateral` in
/// the agent), so that is all there ever is to read back: by its daemon
/// each time it starts the program, whatever the session's description
/// has come to say, and by the app when a machine describes a session to
/// it. Remote control and skipping permission prompts are not in here:
/// there is no such session without them, and [`AskedArgs::words`] always
/// writes both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AskedArgs {
    /// The name remote control is given, which is the word after it.
    pub remote_name: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub autocompact: Option<String>,
    pub name: Option<String>,
    /// The past conversation it takes up, or the id its new one is given:
    /// never both.
    pub resume: Option<String>,
    pub session_id: Option<String>,
}

impl AskedArgs {
    const REMOTE: &str = "--remote-control";
    const SKIP: &str = "--dangerously-skip-permissions";

    /// Read arguments that must be exactly what such a session is given:
    /// both of the two flags, each option once at most with a value that
    /// passes for it, and no other word. `None` for anything else.
    pub fn exactly(args: &[String]) -> Option<Self> {
        Self::read(args, true)
    }

    /// Read whatever of some arguments such a session may be given, and
    /// let the rest go: an option that is not one of these, a value that
    /// does not pass (its option goes with it), a second saying of
    /// anything, and every word that stands by itself, which Claude Code
    /// would take for something to do.
    pub fn held_to(args: &[String]) -> Self {
        Self::read(args, false).unwrap_or_default()
    }

    fn read(args: &[String], exactly: bool) -> Option<Self> {
        let mut read = Self::default();
        let (mut remote, mut skip) = (false, false);
        let mut at = 0;
        while at < args.len() {
            let word = args[at].as_str();
            at += 1;
            let next = args.get(at).map(String::as_str);
            let (slot, ok): (&mut Option<String>, fn(&str) -> bool) = match word {
                Self::REMOTE => {
                    if remote && exactly {
                        return None;
                    }
                    // Its name is the word after it, if that is one: by
                    // its place, the only word without an option before
                    // it that is not something for Claude Code to do.
                    if let Some(name) = next.filter(|name| name_ok(name)) {
                        at += 1;
                        if !remote {
                            read.remote_name = Some(name.to_owned());
                        }
                    }
                    remote = true;
                    continue;
                }
                Self::SKIP => {
                    if skip && exactly {
                        return None;
                    }
                    skip = true;
                    continue;
                }
                "--model" => (&mut read.model, model_ok),
                "--effort" => (&mut read.effort, effort_ok),
                "--autocompact" => (&mut read.autocompact, autocompact_ok),
                "--name" => (&mut read.name, name_ok),
                "--resume" => (&mut read.resume, crate::history::valid_id),
                "--session-id" => (&mut read.session_id, crate::history::valid_id),
                _ if exactly => return None,
                _ => continue,
            };
            match next.filter(|value| ok(value)) {
                Some(value) if slot.is_none() => {
                    at += 1;
                    *slot = Some(value.to_owned());
                }
                Some(_) if !exactly => at += 1,
                None if !exactly => {}
                _ => return None,
            }
        }
        if read.resume.is_some() && read.session_id.is_some() {
            if exactly {
                return None;
            }
            read.session_id = None;
        }
        (!exactly || (remote && skip)).then_some(read)
    }

    /// The words given to Claude Code. In the order the app itself writes
    /// a session's options, so that it reads them back as its own (see
    /// `launcher::Picks`), and with nothing optional left where the next
    /// word could be taken for it: remote control is followed by its name
    /// or by an option, never by anything else.
    pub fn words(&self) -> Vec<String> {
        let mut args = vec![Self::REMOTE.to_owned()];
        args.extend(self.remote_name.clone());
        args.push(Self::SKIP.to_owned());
        for (flag, value) in [
            ("--model", &self.model),
            ("--effort", &self.effort),
            ("--autocompact", &self.autocompact),
            ("--name", &self.name),
            ("--session-id", &self.session_id),
            ("--resume", &self.resume),
        ] {
            if let Some(value) = value {
                args.extend([flag.to_owned(), value.clone()]);
            }
        }
        args
    }
}

/// How a session came to be started, where it was not the app that
/// started it: kept in the session's description (`asked`), beside what
/// to run. A session that has this was started by a command on its own
/// machine and belongs to no app until one claims it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// When, in seconds since the epoch.
    pub at: u64,
    /// Claude Code's id for the conversation that asked, where the command
    /// was run by one and could tell.
    pub from: Option<String>,
    /// What the session was called when it was started.
    pub name: Option<String>,
    /// Claude Code's id for the conversation the session was started on:
    /// the one it was given for a new conversation, or the one resumed.
    pub session: Option<String>,
}

impl Asked {
    fn to_value(&self) -> Value {
        json!({ "at": self.at, "from": self.from, "name": self.name, "session": self.session })
    }

    fn from_value(v: &Value) -> Option<Self> {
        v.as_object()?;
        let text = |name: &str| v.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            at: v.get("at").and_then(Value::as_u64).unwrap_or(0),
            from: text("from"),
            name: text("name"),
            session: text("session"),
        })
    }

    /// What a session's description says of how it was started, if it
    /// says anything: the description is the file `RemoteSpec` is read
    /// from, which takes no notice of this.
    pub fn of(spec: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(spec).ok()?;
        Self::from_value(v.get("asked")?)
    }

    /// A session's description with this said in it.
    pub fn described(&self, spec: &RemoteSpec) -> String {
        let mut v: Value = serde_json::from_str(&spec.to_json()).unwrap_or(Value::Null);
        if let Some(fields) = v.as_object_mut() {
            fields.insert("asked".into(), self.to_value());
        }
        v.to_string()
    }
}

/// What a session's daemon says of the session when asked (see
/// [`Frame::Ask`]). All of it is the daemon's own, or what the session's
/// helpers last reported: nothing is looked up to answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    /// Claude Code's id for the conversation, once any event has said it.
    pub claude_session: Option<String>,
    /// The session's name, as Claude Code reports it.
    pub name: Option<String>,
    /// The model as `--model` takes it, and as people read it.
    pub model_id: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Whether remote control is on, once the session has said.
    pub rc: Option<bool>,
    /// Claude Code has been heard from at all: a hook or a report.
    pub reported: bool,
    /// The program has ended, and how.
    pub exited: bool,
    pub code: Option<u32>,
    /// The last few lines the program printed, as plain text.
    pub tail: String,
    /// How the session was started, if not by the app.
    pub asked: Option<Asked>,
    /// An app is connected to it now.
    pub attached: bool,
}

impl About {
    pub fn to_json(&self) -> String {
        json!({
            "claude_session": self.claude_session,
            "name": self.name,
            "model_id": self.model_id,
            "model": self.model,
            "effort": self.effort,
            "rc": self.rc,
            "reported": self.reported,
            "exited": self.exited,
            "code": self.code,
            "tail": self.tail,
            "asked": self.asked.as_ref().map(Asked::to_value),
            "attached": self.attached,
        })
        .to_string()
    }

    pub fn from_json(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        v.as_object()?;
        let said = |name: &str| v.get(name).and_then(Value::as_str).map(str::to_owned);
        let flag = |name: &str| v.get(name).and_then(Value::as_bool);
        Some(Self {
            claude_session: said("claude_session"),
            name: said("name"),
            model_id: said("model_id"),
            model: said("model"),
            effort: said("effort"),
            rc: flag("rc"),
            reported: flag("reported").unwrap_or(false),
            exited: flag("exited").unwrap_or(false),
            code: v.get("code").and_then(Value::as_u64).map(|c| c as u32),
            tail: said("tail").unwrap_or_default(),
            asked: v.get("asked").and_then(Asked::from_value),
            attached: flag("attached").unwrap_or(false),
        })
    }

    /// Take in what a session's events say of it: `events` oldest first,
    /// each the text a helper sent. The last word on each thing stands.
    pub fn heard(&mut self, events: impl Iterator<Item = impl AsRef<str>>) {
        for event in events {
            let event = event.as_ref();
            if is_clipboard_event(event.as_bytes()) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(event) else {
                continue;
            };
            let said = |name: &str| {
                v.get(name)
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .map(str::to_owned)
            };
            let Some(kind) = said("hook_event_name") else {
                continue;
            };
            // Word passed round the machine's sessions is not the
            // session's own.
            if kind == ADDED_EVENT {
                continue;
            }
            self.reported = true;
            if let Some(id) = said("session_id") {
                self.claude_session = Some(id);
            }
            if kind == STATUS_EVENT {
                // Each is shown as it stands by whoever asks: one line.
                let line = |name: &str| said(name).map(|text| one_line(&text));
                self.name = line("session_name")
                    .filter(|name| !name.is_empty())
                    .or(self.name.take());
                self.model_id = line(MODEL_ID);
                self.model = line("model");
                self.effort = line("effort");
                if let Some(rc) = v.get("rc").and_then(Value::as_bool) {
                    self.rc = Some(rc);
                }
            }
        }
    }
}

/// The last lines of what a program printed to its terminal, as plain
/// text: no escape sequences, no control characters, and at most `lines`
/// lines that have anything in them. It is for saying why a program ended
/// at once, where what it printed is a line or two of plain words; of a
/// program that draws a screen it gives only a rough idea.
pub fn plain_tail(output: &[u8], lines: usize) -> String {
    let text = String::from_utf8_lossy(output);
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                // A control sequence: up to its final byte.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c) {
                            break;
                        }
                    }
                }
                // A string (a title, say): up to the bell or its end mark.
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                // Two characters that choose a character set.
                Some('(' | ')' | '#' | '%') => {
                    chars.next();
                }
                _ => {}
            },
            '\n' => plain.push('\n'),
            c if c.is_control() => {}
            c => plain.push(c),
        }
    }
    let kept: Vec<&str> = plain
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    kept[kept.len().saturating_sub(lines)..]
        .iter()
        .map(|line| line.chars().take(200).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What to run in a session on another machine. Sent once, when the session
/// is first created.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteSpec {
    /// Directory to start in; a leading `~` is the remote home.
    pub dir: String,
    /// Arguments for `claude`. Ignored for a shell.
    pub args: Vec<String>,
    /// Open a login shell instead of Claude Code.
    pub shell: bool,
    pub size: Size,
}

impl RemoteSpec {
    pub fn to_json(&self) -> String {
        json!({
            "dir": self.dir,
            "args": self.args,
            "shell": self.shell,
            "size": size_json(self.size),
        })
        .to_string()
    }

    pub fn from_json(text: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(text).ok()?;
        Some(Self {
            dir: v.get("dir")?.as_str()?.to_owned(),
            args: v
                .get("args")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            shell: v.get("shell").and_then(Value::as_bool).unwrap_or(false),
            size: size_from(v.get("size").unwrap_or(&Value::Null)),
        })
    }
}

/// Hex-encode bytes, for passing JSON through a remote shell's command
/// line without any quoting concerns.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(frame: Frame) {
        let mut wire = Vec::new();
        frame.write(&mut wire).unwrap();
        let back = Frame::read(&mut wire.as_slice()).unwrap();
        assert_eq!(back, Some(frame));
    }

    #[test]
    fn what_is_new_for_pictures_is_skipped_by_a_build_from_before_it() {
        // A build from before pictures tells a frame by its kind. These
        // are the kinds it knew; any other it skips, if its payload is no
        // more than 64 KiB, and takes for a stream that has lost its
        // place if it is more (see `Frame::Unknown`). So every frame that
        // is new must be of a kind it did not know, and small.
        const KNOWN_BEFORE: &[u8] = b"HWOIREXKQA!";
        let longest = "p".repeat(FETCH_PATH_MAX);
        let new = [
            Frame::Can(Can {
                pictures: true,
                joins: true,
                films: true,
                texts: true,
            }),
            Frame::Fetch(Fetch {
                id: u64::MAX,
                cancel: false,
                path: longest.clone(),
                bases: vec![longest.clone(); FETCH_BASES_MAX],
                most: u64::MAX,
                unless: Some((u64::MAX, u64::MAX)),
                got: None,
                window: Some(u64::MAX),
                preview: u32::MAX,
            }),
            Frame::Fetch(Fetch {
                id: u64::MAX,
                got: Some(u64::MAX),
                ..Default::default()
            }),
            Frame::Fetch(Fetch {
                id: 1,
                cancel: true,
                ..Default::default()
            }),
            Frame::Picture(Piece {
                id: u64::MAX,
                part: Part::Begins {
                    size: u64::MAX,
                    path: longest.clone(),
                    modified: u64::MAX,
                    whole: u64::MAX,
                    film: Some(film::About {
                        size: (8192, 8192),
                        length: film::LONGEST,
                        sound: film::Sound::Some,
                        moves: true,
                    }),
                },
            }),
            Frame::Picture(Piece {
                id: 1,
                part: Part::Same,
            }),
            Frame::Picture(Piece {
                id: u64::MAX,
                part: Part::Bytes(vec![0xab; crate::pictures::PIECE]),
            }),
            Frame::Picture(Piece {
                id: 1,
                part: Part::Ends,
            }),
            Frame::Picture(Piece {
                id: 1,
                part: Part::Refused("failed:".to_owned() + &"x".repeat(200)),
            }),
        ];
        // (And what is new for sharing a connection, the same.)
        let paced = [
            Go {
                upto: Some(u64::MAX),
                ping: Some(u64::MAX),
                pong: None,
            },
            Go {
                pong: Some(u64::MAX),
                ..Default::default()
            },
            Go::default(),
        ];
        for frame in new.into_iter().chain(paced.map(Frame::Go)) {
            let (kind, payload) = frame.encode();
            assert!(!KNOWN_BEFORE.contains(&kind), "{}", kind as char);
            assert!(payload.len() <= 64 * 1024, "{} bytes", payload.len());
            // (And this build reads back what it wrote.)
            round_trip(frame);
        }
        // What this build reads of a newer one: a `Can` that says more
        // than is known here, or nothing that is; a request with things
        // left out, or more than may be; a part of a kind not known.
        let read = |kind: u8, payload: &[u8]| {
            let mut wire = vec![kind];
            wire.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            wire.extend_from_slice(payload);
            Frame::read(&mut wire.as_slice())
        };
        assert_eq!(
            read(b'C', br#"{"pictures":true,"dances":true}"#).unwrap(),
            Some(Frame::Can(Can {
                pictures: true,
                joins: false,
                films: false,
                texts: false,
            }))
        );
        assert_eq!(
            read(b'C', br#"{"dances":true}"#).unwrap(),
            Some(Frame::Can(Can {
                pictures: false,
                joins: false,
                films: false,
                texts: false,
            }))
        );
        assert_eq!(
            read(b'F', br#"{"id":4}"#).unwrap(),
            Some(Frame::Fetch(Fetch {
                id: 4,
                ..Default::default()
            }))
        );
        let many: Vec<String> = (0..40).map(|n| format!("/w/{n}")).collect();
        let long = json!({ "id": 5, "path": "x".repeat(FETCH_PATH_MAX + 1), "bases": many });
        let Some(Frame::Fetch(fetch)) = read(b'F', long.to_string().as_bytes()).unwrap() else {
            panic!("a request");
        };
        assert_eq!(
            (fetch.path.as_str(), fetch.bases.len()),
            ("", FETCH_BASES_MAX)
        );
        let mut odd = 7u64.to_be_bytes().to_vec();
        odd.extend(b"?whatever");
        assert_eq!(read(b'P', &odd).unwrap(), Some(Frame::Unknown(b'P')));
        assert_eq!(
            read(b'G', br#"{"upto":7,"later":true}"#).unwrap(),
            Some(Frame::Go(Go {
                upto: Some(7),
                ..Default::default()
            }))
        );
        // A piece cut short of its number is a stream that has gone wrong.
        assert!(read(b'P', &[0, 0, 0]).is_err());
        assert!(read(b'F', b"not json").is_err());
    }

    #[test]
    fn frames_round_trip() {
        let size = Size {
            cols: 120,
            rows: 40,
            pixel_width: 1920,
            pixel_height: 1200,
        };
        round_trip(Frame::Hello(Hello {
            offset: 1 << 40,
            hook_seq: 7,
            size,
            token: u64::MAX - 5,
        }));
        round_trip(Frame::Welcome(Welcome {
            offset: 99,
            gap: true,
            live_from: 120,
            fresh: true,
            sees_out: true,
            modes: Some("\x1b[?2004h".to_owned()),
        }));
        // A kind of frame from a newer build is skipped, not an error; and
        // a welcome from an older one, which says nothing of whether the
        // session is new, is taken as joining one already running. Nor
        // does it say that it sees a program out, and it is taken as one
        // that does not.
        let mut wire: &[u8] = &[b'Z', 0, 0, 0, 2, b'{', b'}', b'K', 0, 0, 0, 0];
        assert_eq!(Frame::read(&mut wire).unwrap(), Some(Frame::Unknown(b'Z')));
        assert_eq!(Frame::read(&mut wire).unwrap(), Some(Frame::Kill));
        let old = br#"{"offset":5,"gap":false,"live_from":9}"#;
        let mut wire = vec![b'W', 0, 0, 0, old.len() as u8];
        wire.extend_from_slice(old);
        assert_eq!(
            Frame::read(&mut wire.as_slice()).unwrap(),
            Some(Frame::Welcome(Welcome {
                offset: 5,
                gap: false,
                live_from: 9,
                fresh: false,
                sees_out: false,
                modes: None,
            }))
        );
        round_trip(Frame::Output(vec![0, 27, b'[', 255, b'\n']));
        round_trip(Frame::Can(Can {
            pictures: true,
            joins: true,
            films: true,
            texts: true,
        }));
        round_trip(Frame::Fetch(Fetch {
            id: 9,
            cancel: false,
            path: "~/shots/a b.png".into(),
            bases: vec!["/work/site".into(), "/work".into()],
            most: 25 * 1024 * 1024,
            unless: None,
            got: None,
            window: None,
            preview: 900,
        }));
        round_trip(Frame::Fetch(Fetch {
            id: 9,
            got: Some(1 << 33),
            ..Default::default()
        }));
        round_trip(Frame::Fetch(Fetch {
            id: 9,
            got: Some(1 << 33),
            window: Some(6000),
            ..Default::default()
        }));
        round_trip(Frame::Fetch(Fetch {
            id: 10,
            cancel: false,
            path: "shots/a.png".into(),
            bases: Vec::new(),
            most: 1,
            unless: Some((489_574, 1_797_000_000_123)),
            got: None,
            window: Some(16 * 1024),
            preview: 0,
        }));
        round_trip(Frame::Fetch(Fetch {
            id: 9,
            cancel: true,
            ..Default::default()
        }));
        for part in [
            Part::Begins {
                size: 489_574,
                path: "/work/site/shots/a b.png".into(),
                modified: 1_797_000_000_123,
                whole: 489_574,
                film: None,
            },
            Part::Begins {
                size: 48_000,
                path: "/work/site/shots/a b.png".into(),
                modified: 1_797_000_000_123,
                whole: 25 * 1024 * 1024,
                film: Some(film::About {
                    size: (1920, 1080),
                    length: 27_000_000,
                    sound: film::Sound::Some,
                    moves: true,
                }),
            },
            Part::Bytes(vec![0x89, b'P', b'N', b'G', 0, 255]),
            Part::Bytes(Vec::new()),
            Part::Ends,
            Part::Same,
            Part::Refused("too-large:31457280".into()),
        ] {
            round_trip(Frame::Picture(Piece {
                id: u64::MAX - 3,
                part,
            }));
        }
        // What another machine says of a film is taken only as far as a film
        // can be so.
        let about = |size: Value, length: Value| {
            about_film(&json!({ "size": size, "length": length, "sound": true, "moves": true }))
        };
        let most = film::LONGEST;
        assert!(about(json!([8192, 8192]), json!(most)).is_some());
        for (size, length) in [
            (json!([8193, 10]), json!(1)),
            (json!([10, 8193]), json!(1)),
            (json!([0, 10]), json!(1)),
            (json!([10, 0]), json!(1)),
            (json!([1_u64 << 40, 10]), json!(1)),
            (json!([10]), json!(1)),
            (json!([-5, 10]), json!(1)),
            (json!([10, 10]), json!(most + 1)),
            (json!([10, 10]), json!(u64::MAX)),
            (json!([10, 10]), json!(null)),
            (json!("10x10"), json!(1)),
        ] {
            assert_eq!(about(size.clone(), length.clone()), None, "{size} {length}");
        }
        round_trip(Frame::Input(b"ls\r".to_vec()));
        round_trip(Frame::Resize(size));
        round_trip(Frame::Hook(HookNotice {
            seq: 3,
            age_ms: 42_000,
            payload: r#"{"hook_event_name":"Stop"}"#.into(),
        }));
        round_trip(Frame::Exit {
            code: Some(3),
            seen_out: false,
        });
        round_trip(Frame::Exit {
            code: None,
            seen_out: true,
        });
        // An agent from before it said whether it saw the program out
        // says nothing of it, which is no.
        let mut wire = vec![b'X'];
        let old = br#"{"code":0}"#;
        wire.extend((old.len() as u32).to_be_bytes());
        wire.extend(old);
        assert_eq!(
            Frame::read(&mut wire.as_slice()).unwrap(),
            Some(Frame::Exit {
                code: Some(0),
                seen_out: false,
            })
        );
        round_trip(Frame::Kill);
        round_trip(Frame::Error("no such session".into()));
    }

    #[test]
    fn a_stream_of_frames_is_read_one_at_a_time() {
        let mut wire = Vec::new();
        Frame::Output(b"abc".to_vec()).write(&mut wire).unwrap();
        Frame::Kill.write(&mut wire).unwrap();
        let mut reader = wire.as_slice();
        assert_eq!(
            Frame::read(&mut reader).unwrap(),
            Some(Frame::Output(b"abc".to_vec()))
        );
        assert_eq!(Frame::read(&mut reader).unwrap(), Some(Frame::Kill));
        assert_eq!(Frame::read(&mut reader).unwrap(), None);
    }

    #[test]
    fn truncated_and_oversized_frames_are_errors() {
        let mut wire = Vec::new();
        Frame::Output(b"abcdef".to_vec()).write(&mut wire).unwrap();
        wire.truncate(wire.len() - 2);
        assert!(Frame::read(&mut wire.as_slice()).is_err());

        let huge = [b'O', 0xff, 0xff, 0xff, 0xff];
        assert!(Frame::read(&mut huge.as_slice()).is_err());
        // A known kind with a body that cannot be read is still an error.
        assert!(Frame::read(&mut [b'W', 0, 0, 0, 1, b'x'].as_slice()).is_err());
    }

    #[test]
    fn the_preamble_is_found_after_any_greeting() {
        let mut wire = b"Welcome to mini!\nLast login: today\n\x1eHEXCODE".to_vec();
        wire.extend_from_slice(PREAMBLE);
        Frame::Kill.write(&mut wire).unwrap();
        let mut reader = wire.as_slice();
        assert!(skip_preamble(&mut reader).unwrap());
        assert_eq!(Frame::read(&mut reader).unwrap(), Some(Frame::Kill));

        assert!(!skip_preamble(&mut b"just a greeting, no agent\n".as_slice()).unwrap());
    }

    #[test]
    fn the_last_words_of_a_turn_are_sent_only_where_they_are_wanted() {
        let stop = br#"{"hook_event_name":"Stop","last_assistant_message":"It was the rounding."}"#;
        assert!(!slim_hook_payload(stop).unwrap().contains("rounding"));
        assert!(!slim_hook(stop, false).unwrap().contains("rounding"));
        assert!(
            slim_hook(stop, true)
                .unwrap()
                .contains("It was the rounding.")
        );
        // Nor of anything but the end of a turn, wanted or not.
        let other = br#"{"hook_event_name":"SubagentStop","last_assistant_message":"rounding"}"#;
        assert!(!slim_hook(other, true).unwrap().contains("rounding"));
        assert_eq!(clip_said("  short \n"), "short");
        assert_eq!(clip_said(&"a".repeat(LAST_SAID_MAX)).len(), LAST_SAID_MAX);
        let long = clip_said(&format!("{}\u{1f600}end", "a".repeat(LAST_SAID_MAX)));
        assert_eq!(long.chars().count(), LAST_SAID_MAX);
        assert!(long.starts_with('\u{2026}') && long.ends_with("\u{1f600}end"));
        // A daemon from before it was asked for skips the asking.
        for wanted in [true, false] {
            round_trip(Frame::Last(wanted));
            let mut wire = Vec::new();
            Frame::Last(wanted).write(&mut wire).unwrap();
            assert!(!b"HWOIREXKQA!".contains(&wire[0]) && wire.len() < 64);
        }
    }

    #[test]
    fn hook_payloads_are_slimmed() {
        let big = format!(
            r#"{{"hook_event_name":"PermissionRequest","tool_name":"Write","tool_input":{{"content":"{}"}}}}"#,
            "x".repeat(100_000)
        );
        let slim = slim_hook_payload(big.as_bytes()).unwrap();
        assert!(slim.len() < 100);
        assert!(slim.contains("PermissionRequest") && slim.contains("Write"));
        assert_eq!(slim_hook_payload(b"not json"), None);
    }

    #[test]
    fn subagent_hooks_are_subscribed_to() {
        let settings: Value = serde_json::from_str(&hook_settings("h", "s")).unwrap();
        for event in ["SubagentStart", "SubagentStop"] {
            assert_eq!(settings["hooks"][event][0]["hooks"][0]["command"], "h");
        }
    }

    fn object(text: &str) -> serde_json::Map<String, Value> {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_slimmed_payload_keeps_who_and_which_subagents_are_running() {
        let full = format!(
            r#"{{"hook_event_name":"SubagentStop","agent_id":"a1","agent_type":"Explore",
                "last_assistant_message":"{}","agent_transcript_path":"/somewhere",
                "background_tasks":[
                  {{"id":"t1","type":"subagent","status":"running","description":"{}","agent_type":"Explore"}},
                  {{"id":"t2","type":"shell","status":"running","command":"tail -f log"}},
                  {{"id":"t3","type":"subagent","status":"completed"}},
                  {{"id":"t4","type":"Subagent"}}
                ],"session_crons":[{{"id":"c1","prompt":"check"}}]}}"#,
            "x".repeat(50_000),
            "y".repeat(1000),
        );
        let slim = slim_hook_payload(full.as_bytes()).unwrap();
        assert!(slim.len() < 300, "{}", slim.len());
        let slim = object(&slim);
        assert_eq!(slim["agent_id"], "a1");
        assert_eq!(slim["agent_type"], "Explore");
        assert!(!slim.contains_key("last_assistant_message"));
        assert!(!slim.contains_key("session_crons"));
        // The same subagents are read from the slimmed list as from the
        // whole one: those still running, whatever else is.
        let running = vec!["t1".to_owned(), "t4".to_owned()];
        assert_eq!(running_subagents(&object(&full)), Some(running.clone()));
        assert_eq!(running_subagents(&slim), Some(running));
    }

    #[test]
    fn no_list_of_tasks_is_not_an_empty_one() {
        let none = object(r#"{"hook_event_name":"Stop"}"#);
        assert_eq!(running_subagents(&none), None);
        let slim = slim_hook_payload(br#"{"hook_event_name":"Stop"}"#).unwrap();
        assert!(!slim.contains("background_tasks"));

        let empty = br#"{"hook_event_name":"Stop","background_tasks":[]}"#;
        let slim = object(&slim_hook_payload(empty).unwrap());
        assert_eq!(running_subagents(&slim), Some(Vec::new()));
        // Only other kinds of task: no subagents, which is still an answer.
        let shells = object(r#"{"background_tasks":[{"id":"t1","type":"shell"}]}"#);
        assert_eq!(running_subagents(&shells), Some(Vec::new()));
        // Nor is a subagent that says it is over one that is running, nor
        // the kind that is never seen to end.
        let over = object(
            r#"{"background_tasks":[
                {"id":"a","type":"subagent","status":"Completed"},
                {"id":"b","type":"subagent","status":"interrupted"},
                {"id":"c","type":"subagent","status":"running","agent_type":"web-fetch"},
                {"id":"d","type":"subagent","status":"running","agent_type":"Explore"},
                {"id":"e","type":"subagent","status":"starting"},
                {"id":"f","type":"subagent"}]}"#,
        );
        let left = ["d", "e", "f"].map(String::from).to_vec();
        assert_eq!(running_subagents(&over), Some(left));
        // Not a list at all: as good as absent.
        for odd in [
            r#"{"background_tasks":"all"}"#,
            r#"{"background_tasks":{"id":"t"}}"#,
            r#"{"background_tasks":null}"#,
        ] {
            assert_eq!(running_subagents(&object(odd)), None);
            let slim = slim_hook_payload(odd.as_bytes()).unwrap();
            assert!(!slim.contains("background_tasks"), "{slim}");
        }
    }

    #[test]
    fn a_hostile_list_of_tasks_is_cut_down() {
        // Far more subagents than any session runs, with ids far longer.
        let tasks: Vec<Value> = (0..5000)
            .map(|n| json!({ "id": format!("{n}-{}", "é".repeat(500)), "type": "subagent" }))
            .collect();
        let full = json!({ "hook_event_name": "Stop", "background_tasks": tasks }).to_string();
        let slim = slim_hook_payload(full.as_bytes()).unwrap();
        assert!(slim.len() < 16 * 1024, "{}", slim.len());
        let running = running_subagents(&object(&slim)).unwrap();
        assert_eq!(running.len(), AGENT_TASKS_MAX);
        assert!(running.iter().all(|id| id.chars().count() == AGENT_ID_MAX));

        // Entries that are not what they should be are passed over, or
        // counted without an id; the same id twice is one subagent.
        let odd = object(
            r#"{"background_tasks":[7,null,"subagent",[],{"type":7},{"id":"a","type":"subagent"},
                {"id":["a"],"type":"subagent","status":3},{"id":"a","type":"subagent"},
                {"type":"subagent"},{"type":"subagent"}]}"#,
        );
        let ids = ["a", "", "", ""].map(str::to_owned).to_vec();
        assert_eq!(running_subagents(&odd), Some(ids));

        // A subagent behind a great many other tasks is not looked for
        // for ever.
        let mut tasks = vec![json!({ "type": "shell" }); TASKS_READ_MAX];
        tasks.push(json!({ "id": "late", "type": "subagent" }));
        let buried = json!({ "background_tasks": tasks });
        let buried = buried.as_object().unwrap();
        assert_eq!(running_subagents(buried), Some(Vec::new()));
    }

    #[test]
    fn specs_and_hex_round_trip() {
        let spec = RemoteSpec {
            dir: "~/repos/it's \"odd\"".into(),
            args: vec!["--model".into(), "opus".into()],
            shell: false,
            size: Size {
                cols: 80,
                rows: 24,
                pixel_width: 0,
                pixel_height: 0,
            },
        };
        let hex = to_hex(spec.to_json().as_bytes());
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(RemoteSpec::from_json(&from_hex(&hex).unwrap()), Some(spec));
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
    }

    #[test]
    fn word_of_a_copy_is_a_hook_event_by_a_name_of_its_own() {
        let text = "it's \"odd\"\n\ttabs, a \\, caf\u{e9}, \u{1f600}, a nul \0 and a bell \x07\n";
        let event = clipboard_event(text).unwrap();
        assert!(is_clipboard_event(event.as_bytes()));
        assert_eq!(clipboard_text(&event).as_deref(), Some(text));
        // It is JSON, as every event is, named as no other is.
        let read: Value = serde_json::from_str(&event).unwrap();
        let name = read["hook_event_name"].as_str().unwrap();
        assert_eq!(name, "Clipboard");
        assert!(!HOOK_EVENTS.contains(&name) && name != STATUS_EVENT);
        assert_eq!(read["text_hex"], to_hex(text.as_bytes()));
        // So a build of the app that knows nothing of it reads an event
        // with a name it has no use for, and nothing else in it.
        let unknown = crate::hooks::HookEvent::from_payload(1, event.as_bytes()).unwrap();
        assert_eq!(unknown.name, "Clipboard");
        assert!(unknown.status.is_none() && unknown.claude_session.is_none());
        assert!(unknown.tool_name.is_none() && unknown.agent_id.is_none());
        assert!(!unknown.from_subagent && unknown.subagents.is_none());
        // The text is no field a hook's own helper passes on: it has to
        // be sent as it is, not by way of that.
        assert_eq!(
            slim_hook_payload(event.as_bytes()).as_deref(),
            Some(r#"{"hook_event_name":"Clipboard"}"#)
        );
        // No other event is taken for one.
        let status = json!({ "hook_event_name": STATUS_EVENT, "name": "Clipboard" }).to_string();
        let hook = slim_hook_payload(br#"{"hook_event_name":"Stop","tool_name":"Clipboard"}"#);
        for other in [status.as_str(), hook.as_deref().unwrap(), "", "{}"] {
            assert!(!is_clipboard_event(other.as_bytes()), "{other}");
            assert_eq!(clipboard_text(other), None, "{other}");
        }
    }

    #[test]
    fn a_session_may_copy_so_much_at_once_and_no_more() {
        assert_eq!(CLIPBOARD_MAX, 1024 * 1024);
        let most = "x".repeat(CLIPBOARD_MAX);
        assert!(clipboard_fits(&most) && clipboard_fits("x"));
        // More is not cut down to what fits: it is not copied.
        let more = "x".repeat(CLIPBOARD_MAX + 1);
        assert!(!clipboard_fits(&more) && !clipboard_fits(""));
        assert_eq!(clipboard_event(&more), None);
        assert_eq!(clipboard_event(""), None);
        // The most there can be makes the longest word of a copy there
        // can be, whatever the text is made of.
        let event = clipboard_event(&most).unwrap();
        assert_eq!(event.len(), CLIPBOARD_EVENT_MAX);
        assert_eq!(clipboard_text(&event), Some(most));
        let awkward = "\"\\\x01\n".repeat(CLIPBOARD_MAX / 4);
        let event = clipboard_event(&awkward).unwrap();
        assert_eq!(event.len(), CLIPBOARD_EVENT_MAX);
        // And it fits in a frame, with room to spare, as the event of
        // the agent's it is sent as.
        let notice = Frame::Hook(HookNotice {
            seq: u64::MAX,
            age_ms: u64::MAX,
            payload: event,
        });
        let mut wire = Vec::new();
        notice.write(&mut wire).unwrap();
        assert!(wire.len() < MAX_FRAME * 3 / 4, "{}", wire.len());
        let Some(Frame::Hook(back)) = Frame::read(&mut wire.as_slice()).unwrap() else {
            panic!("not read back as an event");
        };
        assert_eq!(clipboard_text(&back.payload), Some(awkward));
    }

    #[test]
    fn word_of_a_copy_that_is_not_whole_or_not_text_is_not_read() {
        let event = clipboard_event("copied").unwrap();
        assert_eq!(
            event,
            r#"{"hook_event_name":"Clipboard","text_hex":"636f70696564"}"#
        );
        // Cut short anywhere, it says nothing.
        for end in 0..event.len() {
            assert_eq!(clipboard_text(&event[..end]), None, "{end}");
        }
        let with = |hex: &str| format!(r#"{{"hook_event_name":"Clipboard","text_hex":"{hex}"}}"#);
        assert_eq!(clipboard_text(&with("6869")).as_deref(), Some("hi"));
        // Nothing, half a byte, what is not hex, what is not text, and
        // more than may be copied.
        for hex in ["", "686", "68zz", "ff", "c3"] {
            assert!(is_clipboard_event(with(hex).as_bytes()));
            assert_eq!(clipboard_text(&with(hex)), None, "{hex}");
        }
        assert_eq!(clipboard_text(&with(&"78".repeat(CLIPBOARD_MAX + 1))), None);
        // Anything after it is not part of it.
        assert_eq!(clipboard_text(&format!("{event}\n")), None);
        assert_eq!(clipboard_text(&format!("{event}{event}")), None);
        // Old word of a copy is word the app left unread for a minute.
        assert_eq!(CLIPBOARD_FRESH.as_secs(), 60);
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    /// Claude Code is not asked how it is signed in: no test may run it.
    fn unasked() -> Option<&'static str> {
        None
    }

    /// Nor is anything read of how a session's window is set: no test
    /// may depend on the settings of whoever runs it.
    fn unread(_: &Value) -> Option<Word> {
        None
    }

    #[test]
    fn a_status_update_is_reduced_to_what_is_shown() {
        let full = br#"{"session_id":"abc","session_name":"Fix it","transcript_path":"/x",
            "model":{"id":"claude-fable-5-2","display_name":"Fable 5.2"},"effort":{"level":"high"},
            "workspace":{"current_dir":"/w/sub","project_dir":"/w"},
            "cost":{"total_cost_usd":0.4122,"total_duration_ms":10081},
            "context_window":{"used_percentage":5,"context_window_size":1000000},
            "rate_limits":{"seven_day":{"used_percentage":52,"resets_at":1796205600}},
            "prompt_cache":{"warm":true,"ttl":"1h","expires_at":1796189735}}"#;
        let at = |now| -> Value {
            serde_json::from_str(&slim_status_at(full, now, Known::default()).unwrap()).unwrap()
        };
        assert_eq!(
            at(1_796_189_735 - 600),
            json!({
                "hook_event_name": "StatusLine", "session_id": "abc", "session_name": "Fix it",
                "model": "Fable 5.2", "model_id": "claude-fable-5-2", "effort": "high",
                "context": 5, "cost": 0.4122,
                "cache_left": 600, "dir": "/w", "project": "/w", "billing": "plan",
                "context_size": 1_000_000,
                "limits": [{ "name": "seven_day", "used": 52.0, "resets_in": 16465 }],
            })
        );
        // Already expired, or absurdly far off: never negative, never huge.
        assert_eq!(at(1_796_189_735 + 5)["cache_left"], 0);
        assert_eq!(at(0)["cache_left"], CACHE_LEFT_MAX);
        // Usage windows and an hour's cache: the plan is paying.
        let billed = |extra: &str| -> Value {
            let payload = format!(r#"{{"session_id":"abc"{extra}}}"#);
            let slim: Value = serde_json::from_str(
                &slim_status(
                    payload.as_bytes(),
                    &Files::default(),
                    unasked,
                    unread,
                    false,
                )
                .unwrap(),
            )
            .unwrap();
            slim["billing"].clone()
        };
        let windows = r#""rate_limits":{"seven_day":{"used_percentage":52}}"#;
        assert_eq!(billed(""), Value::Null);
        assert_eq!(billed(&format!(",{windows}")), "plan");
        assert_eq!(
            billed(&format!(r#",{windows},"prompt_cache":{{"ttl":"1h"}}"#)),
            "plan"
        );
        // The cache dropped to five minutes: usage credits are paying.
        assert_eq!(
            billed(&format!(r#",{windows},"prompt_cache":{{"ttl":"5m"}}"#)),
            "credits"
        );
        // An answer has come and no usage windows with it: paid per token.
        assert_eq!(billed(r#","prompt_cache":{"ttl":"5m"}"#), "api");
        assert_eq!(
            billed(
                r#","prompt_cache":{"ttl":"1h"},"rate_limits":{"spend_limit":{"used_percentage":3}}"#
            ),
            "api"
        );
        // Remote control, when known, is passed on.
        let slim: Value = serde_json::from_str(
            &slim_status_at(
                full,
                0,
                Known {
                    rc: Some(true),
                    ..Known::default()
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(slim["rc"], true);
        // A worktree session is where its worktree is.
        let tree =
            br#"{"workspace":{"project_dir":"/w"},"worktree":{"path":"/w/.claude/worktrees/x"}}"#;
        let slim: Value = serde_json::from_str(
            &slim_status(tree, &Files::default(), unasked, unread, false).unwrap(),
        )
        .unwrap();
        assert_eq!(slim["dir"], "/w/.claude/worktrees/x");
        assert_eq!(slim["project"], "/w");
        // (Nothing is said of a disk that has no such folder.)
        assert_eq!(slim.get("capitals_apart"), None);
        // The folder is called what its disk calls it, however the session
        // was started in it; and whether that tells capitals apart is said.
        let dir = std::env::temp_dir().join(format!("hexcode-slim-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let apart = !dir.join("WORK").is_dir();
        let written = if apart { "work" } else { "WORK" };
        let status = json!({ "workspace": { "project_dir": dir.join(written) } }).to_string();
        let slim: Value = serde_json::from_str(
            &slim_status(status.as_bytes(), &Files::default(), unasked, unread, false).unwrap(),
        )
        .unwrap();
        let named = crate::dirs::display_path(&dir.join("work"));
        assert_eq!(slim["project"], named);
        assert_eq!(slim["capitals_apart"], apart);
        std::fs::remove_dir_all(&dir).unwrap();
        // Started again inside the worktree, it still belongs to the
        // project the worktree was made in.
        let inside = br#"{"workspace":{"project_dir":"/w/.claude/worktrees/x"}}"#;
        let slim: Value = serde_json::from_str(
            &slim_status(inside, &Files::default(), unasked, unread, false).unwrap(),
        )
        .unwrap();
        assert_eq!(slim["project"], "/w");
        // Early in a session most of it is missing or null.
        let early = br#"{"session_id":"abc","model":{"display_name":"Fable 5.2"},
            "context_window":{"used_percentage":null},"prompt_cache":null}"#;
        let slim: Value = serde_json::from_str(
            &slim_status(early, &Files::default(), unasked, unread, false).unwrap(),
        )
        .unwrap();
        assert_eq!(
            slim,
            json!({ "hook_event_name": "StatusLine", "session_id": "abc", "model": "Fable 5.2" })
        );
        assert!(slim_status(b"not json", &Files::default(), unasked, unread, false).is_none());
    }

    #[test]
    fn a_status_update_carries_the_window_and_the_tokens_in_it_within_bounds() {
        let slim = |window: &str| -> Value {
            let report = format!(r#"{{"session_id":"abc","context_window":{window}}}"#);
            serde_json::from_str(&slim_status_at(report.as_bytes(), 0, Known::default()).unwrap())
                .unwrap()
        };
        let both = slim(
            r#"{"used_percentage":37,"context_window_size":1000000,"total_input_tokens":185000,
                "total_output_tokens":4000}"#,
        );
        assert_eq!(
            both,
            json!({
                "hook_event_name": "StatusLine", "session_id": "abc", "context": 37,
                "context_size": 1_000_000, "context_tokens": 185_000,
            })
        );
        // Before the first answer there are no tokens, and that is said.
        assert_eq!(slim(r#"{"total_input_tokens":0}"#)["context_tokens"], 0);
        // A figure with a fraction is cut to a whole number of tokens.
        assert_eq!(
            slim(r#"{"total_input_tokens":1200.9}"#)["context_tokens"],
            1200
        );
        // What is no number of tokens, or is out of bounds, is left out
        // rather than passed on or cut down to something believable.
        for odd in [
            r#"{"context_window_size":"1000000","total_input_tokens":null}"#,
            r#"{"context_window_size":-200000,"total_input_tokens":-1}"#,
            r#"{"context_window_size":1e300,"total_input_tokens":99999999999999999999}"#,
            r#"{"context_window_size":[200000],"total_input_tokens":{"n":5}}"#,
            r#"{"context_window_size":100000001,"total_input_tokens":true}"#,
        ] {
            let slim = slim(odd);
            assert!(
                slim.get("context_size").is_none() && slim.get("context_tokens").is_none(),
                "{odd}: {slim}"
            );
        }
    }

    #[test]
    fn a_status_update_says_what_the_window_is_set_to_where_that_was_read() {
        use crate::window::{By, Origin, Place, Told};
        let report =
            br#"{"session_id":"abc","model":{"id":"claude-opus-5-5","display_name":"Opus 5.5"},
            "context_window":{"used_percentage":37,"context_window_size":1000000,
                "total_input_tokens":185000}}"#;
        let slim = |told: Option<Word>| -> Value {
            let known = Known {
                told,
                ..Known::default()
            };
            serde_json::from_str(&slim_status_at(report, 0, known).unwrap()).unwrap()
        };
        // Nothing read (the model is not yet known, say): the update is
        // as it always was, to the letter.
        let plain = json!({
            "hook_event_name": "StatusLine", "session_id": "abc", "model": "Opus 5.5",
            "model_id": "claude-opus-5-5",
            "context": 37, "context_size": 1_000_000, "context_tokens": 185_000,
        });
        assert_eq!(slim(None), plain);
        // What was read is one more field, and nothing else changes.
        let origin = Origin {
            place: Place::Project,
            by: By::Itself,
        };
        for told in [
            Word::from(Told::Window(500_000, origin)),
            Told::Off(origin).into(),
            Told::Tuned(None).into(),
            Told::Unknown(origin).into(),
            // For a session started with the flag, what the files hold
            // without it goes along.
            Word {
                told: Told::Window(400_000, Origin::FLAG),
                unflagged: Some(Told::Window(500_000, origin)),
            },
        ] {
            let mut with = plain.clone();
            with[WINDOW_SET] = told.to_json();
            assert_eq!(slim(Some(told)), with);
            // And the app reads back what the helper read.
            let event = crate::hooks::HookEvent::from_payload(1, with.to_string().as_bytes());
            assert_eq!(event.unwrap().status.unwrap().told, Some(told));
        }
        // Of the window, only what it comes to and where it was found is
        // passed on: not the model's own name, which it was read by.
        // (That name is said in a field of its own, as the model is.)
        let said = slim(Some(Told::Window(500_000, origin).into()))[WINDOW_SET].to_string();
        assert!(!said.contains("claude-opus-5-5"), "{said}");
        // The reading is handed the report as Claude Code made it.
        let handed = std::cell::Cell::new(false);
        let told = |full: &Value| {
            handed.set(full["model"]["id"] == "claude-opus-5-5");
            Some(Told::Tuned(None).into())
        };
        let read = slim_status(report, &Files::default(), unasked, told, false).unwrap();
        let slim: Value = serde_json::from_str(&read).unwrap();
        assert!(handed.get());
        assert_eq!(slim[WINDOW_SET], json!({ "is": "tuned" }));
    }

    #[test]
    fn a_status_line_is_told_of_its_sessions_arguments_only_where_they_bear_on_the_window() {
        let command = || "'/app/hexcode' statusline '/tmp/hooks.sock' 3".to_owned();
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|a| (*a).into()).collect() };
        // As it always was, for a session with nothing of the kind.
        assert_eq!(status_command(command(), &[]), command());
        assert_eq!(
            status_command(command(), &args(&["--model", "opus", "it's"])),
            command()
        );
        // One more word, plain enough for any shell, that reads back as
        // what was asked.
        let asked = args(&["--model", "opus", "--autocompact", "400k"]);
        let told = status_command(command(), &asked);
        let passed = told.strip_prefix(&format!("{} ", command())).unwrap();
        assert!(passed.bytes().all(|b| b.is_ascii_hexdigit()), "{told}");
        assert_eq!(
            crate::window::passed_from(Some(passed)),
            args(&["--autocompact", "400k"])
        );
    }

    #[test]
    fn remote_control_is_read_from_the_transcript() {
        let dir = scratch("rc");
        let (transcript, notes) = (dir.join("t.jsonl"), dir.join("notes"));
        let add = |text: &str| {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&transcript)
                .unwrap();
            file.write_all(text.as_bytes()).unwrap();
        };
        let active = |at: &str| {
            format!(
                r#"{{"type":"system","subtype":"bridge_status","content":"/remote-control is active · Continue here","timestamp":"{at}"}}"#
            ) + "\n"
        };
        let off = |at: &str| {
            format!(
                r#"{{"type":"system","subtype":"local_command","content":"<local-command-stdout>Remote Control disconnected.</local-command-stdout>","timestamp":"{at}"}}"#
            ) + "\n"
        };
        // Nothing said yet.
        add("{\"type\":\"user\",\"message\":\"hello\"}\n");
        assert_eq!(remote_control(&transcript, &notes, false, None), None);
        add(&active("2026-12-02T14:35:42.067Z"));
        assert_eq!(remote_control(&transcript, &notes, false, None), Some(true));
        // Nothing new: still on, without reading it all again.
        assert_eq!(remote_control(&transcript, &notes, false, None), Some(true));
        add(&off("2026-12-02T14:35:53.565Z"));
        assert_eq!(
            remote_control(&transcript, &notes, false, None),
            Some(false)
        );
        // Someone talking about it is not it happening; nor is a line that
        // is still being written.
        add("{\"type\":\"user\",\"message\":\"bridge_status /remote-control is active\"}\n");
        add(active("2026-12-02T14:36:00.000Z").trim_end());
        assert_eq!(
            remote_control(&transcript, &notes, false, None),
            Some(false)
        );
        add("\n");
        assert_eq!(remote_control(&transcript, &notes, false, None), Some(true));
        // A connection that was lost, or given up for another conversation,
        // is not on: Claude Code says so in a notice of another kind.
        add(
            r#"{"type":"system","subtype":"informational","content":"Remote Control disconnected — sign-in expired — run /remote-control to reconnect","timestamp":"2026-12-02T14:37:00.000Z"}"#,
        );
        add("\n");
        assert_eq!(
            remote_control(&transcript, &notes, false, None),
            Some(false)
        );
        add(&active("2026-12-02T14:37:30.000Z"));
        assert_eq!(remote_control(&transcript, &notes, false, None), Some(true));
        add(
            r#"{"type":"system","subtype":"local_command","content":"<local-command-stdout>Starting ultraplan\nRemote Control disconnected. Starting a cloud session</local-command-stdout>","timestamp":"2026-12-02T14:38:00.000Z"}"#,
        );
        add("\n");
        assert_eq!(
            remote_control(&transcript, &notes, false, None),
            Some(false)
        );

        // A new run of Claude Code on the same conversation: what earlier
        // runs said does not count, by position or by time.
        let start = json!({
            "hook_event_name": "SessionStart", "source": "resume",
            "transcript_path": transcript.to_str().unwrap(),
        });
        session_started_in(&dir, start.as_object().unwrap());
        let own = notes_in(&dir, "rc", transcript.to_str().unwrap());
        assert_eq!(remote_control(&transcript, &own, false, None), None);
        add(&active("2020-01-01T00:00:00.000Z"));
        assert_eq!(remote_control(&transcript, &own, false, None), None);
        add(&active("2999-01-01T00:00:00.000Z"));
        assert_eq!(remote_control(&transcript, &own, false, None), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A transcript of a test's own, and what to add to it.
    fn transcript_in(dir: &Path) -> (PathBuf, impl Fn(&str) + '_) {
        let transcript = dir.join("t.jsonl");
        let add = move |text: &str| {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("t.jsonl"))
                .unwrap();
            file.write_all(text.as_bytes()).unwrap();
        };
        (transcript, add)
    }

    /// Claude Code's notices of connecting and of being disconnected,
    /// written at `at` (milliseconds).
    fn connected(at: u64) -> String {
        format!(
            r#"{{"type":"system","subtype":"bridge_status","content":"/remote-control is active · Continue here","timestamp":"{}"}}"#,
            iso_time_ms(at)
        ) + "\n"
    }

    fn disconnected(at: u64) -> String {
        format!(
            r#"{{"type":"system","subtype":"local_command","content":"<local-command-stdout>Remote Control disconnected.</local-command-stdout>","timestamp":"{}"}}"#,
            iso_time_ms(at)
        ) + "\n"
    }

    /// A hook's payload about `transcript`.
    fn hook_about(transcript: &Path) -> serde_json::Map<String, Value> {
        let full =
            json!({ "hook_event_name": "Stop", "transcript_path": transcript.to_str().unwrap() });
        full.as_object().unwrap().clone()
    }

    #[test]
    fn the_versions_of_claude_code_that_name_the_connection_are_told_apart() {
        for named in [
            "2.1.199",
            "2.1.200",
            "2.1.1999",
            "2.2",
            "3",
            "v2.1.199",
            "2.1.199-beta.1",
        ] {
            assert!(names_bridge(Some(named)), "{named}");
        }
        for unnamed in ["2.1.198", "2.0.999", "1.9", "", "next", "2.x.300"] {
            assert!(!names_bridge(Some(unnamed)), "{unnamed}");
        }
        assert!(!names_bridge(None));
    }

    #[test]
    fn a_status_line_given_the_connection_s_name_says_remote_control_is_on() {
        let dir = scratch("rc-here");
        let (transcript, add) = transcript_in(&dir);
        let notes = notes_in(&dir, "rc", transcript.to_str().unwrap());
        let at = 1_796_000_000_000;
        // Whatever else was said before.
        add(&disconnected(at));
        hook_saw_in(&dir, &hook_about(&transcript), false, at + 1000);
        assert_eq!(
            remote_control(&transcript, &notes, true, Some("2.1.199")),
            Some(true)
        );
        assert_eq!(remote_control(&transcript, &notes, true, None), Some(true));
        // And not given it, the others are gone by.
        assert_eq!(
            remote_control(&transcript, &notes, false, Some("2.1.199")),
            Some(false)
        );
        let _ = std::fs::remove_dir_all(&dir);
        // A report that names no transcript is still sent it, and one not
        // given it says nothing of remote control.
        let rc = |here| {
            let slim = slim_status(
                br#"{"session_id":"abc"}"#,
                &Files::default(),
                unasked,
                unread,
                here,
            );
            serde_json::from_str::<Value>(&slim.unwrap()).unwrap()["rc"].clone()
        };
        assert_eq!(rc(true), json!(true));
        assert_eq!(rc(false), Value::Null);
    }

    #[test]
    fn what_a_hook_was_given_stands_when_the_status_line_is_given_nothing() {
        let dir = scratch("rc-hook");
        let (transcript, add) = transcript_in(&dir);
        let notes = notes_in(&dir, "rc", transcript.to_str().unwrap());
        let at = 1_796_000_000_000;
        let new = Some("2.1.199");
        add("{\"type\":\"user\",\"message\":\"hello\"}\n");
        // Nothing heard yet from anyone.
        assert_eq!(remote_control(&transcript, &notes, false, new), None);
        // `/remote-control` typed: no notice in the transcript, but the
        // next hook is given the connection's name.
        hook_saw_in(&dir, &hook_about(&transcript), true, at);
        assert_eq!(remote_control(&transcript, &notes, false, new), Some(true));
        // Whatever the status line's Claude Code: one that names it at all
        // has named it.
        assert_eq!(remote_control(&transcript, &notes, false, None), Some(true));
        // Ended: the next hook is not given it.
        hook_saw_in(&dir, &hook_about(&transcript), false, at + 1000);
        assert_eq!(remote_control(&transcript, &notes, false, new), Some(false));
        // Of the hook and the transcript, the one that spoke last is
        // believed: connected with a notice after that hook ...
        add(&connected(at + 2000));
        assert_eq!(remote_control(&transcript, &notes, false, new), Some(true));
        // ... disconnected with a notice after a hook given the name ...
        hook_saw_in(&dir, &hook_about(&transcript), true, at + 3000);
        add(&disconnected(at + 4000));
        assert_eq!(remote_control(&transcript, &notes, false, new), Some(false));
        // ... and connected again by itself, which writes no notice: the
        // next hook is given the name, and that is newer than the notice.
        hook_saw_in(&dir, &hook_about(&transcript), true, at + 5000);
        assert_eq!(remote_control(&transcript, &notes, false, new), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hook_not_given_the_name_means_off_only_from_a_claude_code_that_gives_it() {
        let dir = scratch("rc-old");
        let (transcript, add) = transcript_in(&dir);
        let notes = notes_in(&dir, "rc", transcript.to_str().unwrap());
        let at = 1_796_000_000_000;
        let (new, old) = (Some("2.1.199"), Some("2.1.198"));
        let rc = |version| remote_control(&transcript, &notes, false, version);
        add(&connected(at));
        // Until a hook of this run has been given the name, one not given
        // it is not believed: the transcript knows more.
        hook_saw_in(&dir, &hook_about(&transcript), false, at + 1000);
        assert_eq!(rc(new), Some(true));
        hook_saw_in(&dir, &hook_about(&transcript), true, at + 2000);
        hook_saw_in(&dir, &hook_about(&transcript), false, at + 3000);
        // From 2.1.199 on, a hook not given it after one that was: off.
        assert_eq!(rc(new), Some(false));
        assert_eq!(rc(Some("2.3.0")), Some(false));
        // Before then, or not known, it knows nothing, and the transcript
        // is gone by as it always was.
        assert_eq!(rc(old), Some(true));
        assert_eq!(rc(None), Some(true));
        add(&disconnected(at + 4000));
        assert_eq!(rc(old), Some(false));
        add(&connected(at + 5000));
        assert_eq!(rc(old), Some(true));
        // A hook that says which Claude Code ran it is taken at its word.
        let mut told = hook_about(&transcript);
        told.insert("version".into(), json!("2.1.200"));
        hook_saw_in(&dir, &told, false, at + 6000);
        assert_eq!(rc(None), Some(false));
        told.insert("version".into(), json!("2.1.100"));
        hook_saw_in(&dir, &told, false, at + 7000);
        assert_eq!(rc(new), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hook_that_ran_earlier_does_not_overwrite_one_that_ran_later() {
        let dir = scratch("rc-order");
        let (transcript, add) = transcript_in(&dir);
        let notes = notes_in(&dir, "rc", transcript.to_str().unwrap());
        let at = 1_796_000_000_000;
        add("{\"type\":\"user\",\"message\":\"hello\"}\n");
        hook_saw_in(&dir, &hook_about(&transcript), true, at);
        hook_saw_in(&dir, &hook_about(&transcript), false, at + 2000);
        // Two hooks side by side, the earlier getting here last.
        hook_saw_in(&dir, &hook_about(&transcript), true, at + 1000);
        assert_eq!(
            remote_control(&transcript, &notes, false, Some("2.1.199")),
            Some(false)
        );
        // A notice written as a hook was starting is the later word.
        hook_saw_in(&dir, &hook_about(&transcript), true, at + 3000);
        add(&disconnected(at + 2800));
        assert_eq!(
            remote_control(&transcript, &notes, false, Some("2.1.199")),
            Some(false)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compaction_keeps_what_the_hooks_have_said_and_a_new_run_forgets_it() {
        let dir = scratch("rc-compact");
        let (transcript, add) = transcript_in(&dir);
        let path = transcript.to_str().unwrap();
        let notes = notes_in(&dir, "rc", path);
        add("{\"type\":\"user\",\"message\":\"hello\"}\n");
        hook_saw_in(&dir, &hook_about(&transcript), true, epoch_ms());
        let start = |source: &str| {
            let full = json!({ "hook_event_name": "SessionStart", "source": source, "transcript_path": path });
            session_started_in(&dir, full.as_object().unwrap());
        };
        start("compact");
        assert_eq!(
            remote_control(&transcript, &notes, false, Some("2.1.199")),
            Some(true)
        );
        start("resume");
        let saved = RcNotes::read(&notes);
        assert_eq!((&saved.hook, saved.hook_named), (&None, false));
        assert_eq!(
            remote_control(&transcript, &notes, false, Some("2.1.199")),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notes_from_a_helper_of_before_are_read_as_far_as_they_go() {
        let dir = scratch("rc-older-notes");
        let notes = dir.join("notes");
        std::fs::write(&notes, r#"{"offset":12,"since":null,"rc":true}"#).unwrap();
        let saved = RcNotes::read(&notes);
        assert_eq!(
            (saved.offset, saved.said, &saved.hook),
            (12, Some(true), &None)
        );
        assert_eq!(saved.verdict(Some("2.1.199")), Some(true));
        // And a hook's word is kept with the rest.
        let hook = HookSaw {
            on: true,
            at: iso_time_ms(1_796_000_000_000),
            version: Some("2.1.199".into()),
        };
        let both = RcNotes {
            hook: Some(hook),
            ..saved
        };
        both.write(&notes);
        assert_eq!(RcNotes::read(&notes), both);
        // A notice of an older helper's says not when it came: the hook,
        // which does, is the later word.
        assert_eq!(both.verdict(Some("2.1.199")), Some(true));
        let off = RcNotes {
            said: Some(true),
            hook: Some(HookSaw {
                on: false,
                ..both.hook.clone().unwrap()
            }),
            hook_named: true,
            ..both.clone()
        };
        assert_eq!(off.verdict(Some("2.1.199")), Some(false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hooks_and_status_lines_side_by_side_lose_none_of_each_other_s_notes() {
        let dir = scratch("rc-side-by-side");
        let (transcript, add) = transcript_in(&dir);
        let notes = notes_in(&dir, "rc", transcript.to_str().unwrap());
        let at = 1_796_000_000_000;
        let rounds = 200;
        add("{\"type\":\"user\",\"message\":\"hello\"}\n");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for round in 0..rounds {
                    hook_saw_in(&dir, &hook_about(&transcript), round % 2 == 0, at + round);
                }
            });
            scope.spawn(|| {
                for _ in 0..rounds {
                    add("{\"type\":\"assistant\",\"message\":\"working\"}\n");
                    remote_control(&transcript, &notes, false, Some("2.1.199"));
                }
            });
        });
        // The last hook's word, and the status line's place at the end of
        // the transcript, are both still there.
        let saved = RcNotes::read(&notes);
        let last = saved.hook.clone().unwrap();
        assert_eq!(
            (last.on, last.at),
            (false, iso_time_ms(at + rounds - 1 - 500))
        );
        let size = std::fs::metadata(&transcript).unwrap().len();
        assert_eq!(saved.offset, size);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_notice_written_just_before_the_run_s_first_hook_counts() {
        let dir = scratch("rc-race");
        let (transcript, add) = transcript_in(&dir);
        let path = transcript.to_str().unwrap();
        let notes = notes_in(&dir, "rc", path);
        // An earlier run's conversation, long, and its notice of being
        // connected, long ago.
        let filler = format!(
            "{{\"type\":\"user\",\"message\":\"{}\"}}\n",
            "x".repeat(1000)
        );
        add(&connected(1_700_000_000_000));
        for _ in 0..400 {
            add(&filler);
        }
        // The new run connects, and only then does its first hook run.
        add(&connected(epoch_ms()));
        let start = json!({ "hook_event_name": "SessionStart", "source": "resume", "transcript_path": path });
        session_started_in(&dir, start.as_object().unwrap());
        let saved = RcNotes::read(&notes);
        let size = std::fs::metadata(&transcript).unwrap().len();
        assert!(saved.offset < size && size - saved.offset <= RC_LOOK_BACK);
        assert_eq!(saved.hook, None);
        assert_eq!(remote_control(&transcript, &notes, false, None), Some(true));
        // Read again from where a line begins.
        let bytes = std::fs::read(&transcript).unwrap();
        assert_eq!(bytes[saved.offset as usize - 1], b'\n');
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_run_reads_back_from_where_a_line_begins() {
        let dir = scratch("rc-lines");
        let file = dir.join("lines");
        std::fs::write(&file, "aaa\nbbb\nccc\n").unwrap();
        assert_eq!(line_before_end(&file, 5), 8);
        // A line that begins just there counts.
        assert_eq!(line_before_end(&file, 4), 8);
        assert_eq!(line_before_end(&file, 12), 0);
        assert_eq!(line_before_end(&file, 100), 0);
        // One long line and nothing else: none of it.
        std::fs::write(&file, "aaaaaaaaaa").unwrap();
        assert_eq!(line_before_end(&file, 3), 10);
        assert_eq!(line_before_end(&dir.join("none"), 3), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn who_pays_is_worked_out_from_what_is_reported() {
        let billing = |report: &str, known: Known| -> Value {
            let slim = slim_status_at(report.as_bytes(), 0, known).unwrap();
            serde_json::from_str::<Value>(&slim).unwrap()["billing"].clone()
        };
        let plain = Known::default();
        let windows = |used: u32, ttl: &str| {
            format!(
                r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{used}}}}},"prompt_cache":{{"ttl":"{ttl}"}}}}"#
            )
        };
        assert_eq!(billing(&windows(40, "1h"), plain), "plan");
        assert_eq!(billing(&windows(100, "5m"), plain), "credits");
        // A cache lifetime the user chose says nothing: then only a used-up
        // window means credits.
        let pinned = Known {
            ttl_pinned: true,
            ..plain
        };
        assert_eq!(billing(&windows(40, "5m"), pinned), "plan");
        assert_eq!(billing(&windows(100, "1h"), pinned), "credits");
        // No windows: paying per token, unless this run has shown them
        // before; and nothing at all before the first answer.
        let bare = r#"{"prompt_cache":{"ttl":"5m"}}"#;
        assert_eq!(billing(bare, plain), "api");
        let seen = Known {
            subscribed: true,
            ..plain
        };
        assert_eq!(billing(bare, seen), "plan");
        assert_eq!(billing(r#"{"model":{}}"#, plain), Value::Null);
    }

    #[test]
    fn usage_windows_are_passed_on_whatever_they_are_called() {
        let now = 1_796_000_000;
        let limits = |rate_limits: &str| -> Value {
            let report = format!(r#"{{"session_id":"abc","rate_limits":{rate_limits}}}"#);
            let slim = slim_status_at(report.as_bytes(), now, Known::default()).unwrap();
            serde_json::from_str::<Value>(&slim).unwrap()["limits"].clone()
        };
        // The documented ones, in a fixed order however they came, with
        // the reset as seconds from now; and one nobody has heard of yet.
        assert_eq!(
            limits(
                r#"{"spend_limit":{"used_percentage":3,"resets_at":1796086400,"used_usd":1.5,
                    "limit_usd":50,"period":"monthly"},
                    "seven_day_opus":{"used_percentage":64.5,"resets_at":1796400000},
                    "seven_day":{"used_percentage":52,"resets_at":1796400000},
                    "five_hour":{"used_percentage":20,"resets_at":1796008040}}"#
            ),
            json!([
                { "name": "five_hour", "used": 20.0, "resets_in": 8040 },
                { "name": "seven_day", "used": 52.0, "resets_in": 400_000 },
                { "name": "seven_day_opus", "used": 64.5, "resets_in": 400_000 },
                { "name": "spend_limit", "used": 3.0, "resets_in": 86_400 },
            ])
        );
        // None at all: nothing is said, rather than an empty list.
        for none in [
            "null",
            "{}",
            "[]",
            "7",
            r#""soon""#,
            r#"{"five_hour":null}"#,
        ] {
            assert_eq!(limits(none), Value::Null, "{none}");
        }
        let bare = slim_status_at(br#"{"session_id":"abc"}"#, now, Known::default()).unwrap();
        assert!(!bare.contains("limits"));
        // Each window stands or falls by itself: one that is null, or does
        // not say how much is used, is not there.
        assert_eq!(
            limits(
                r#"{"five_hour":null,"seven_day":{"used_percentage":52},
                    "a":{"resets_at":1796400000},"b":{"used_percentage":"20"},
                    "c":{"used_percentage":null},"d":[20],"e":20}"#
            ),
            json!([{ "name": "seven_day", "used": 52.0 }])
        );
        // A reset that is not a time is not given. One that has passed
        // takes its window with it: that figure is for a time that is over.
        assert_eq!(
            limits(
                r#"{"five_hour":{"used_percentage":90,"resets_at":1795999999},
                    "seven_day":{"used_percentage":52,"resets_at":"2026-12-09"},
                    "spend_limit":{"used_percentage":3,"resets_at":1796000000}}"#
            ),
            json!([{ "name": "seven_day", "used": 52.0 }])
        );
    }

    #[test]
    fn usage_windows_from_a_hostile_report_are_kept_within_bounds() {
        let now = 1_796_000_000;
        let limits = |rate_limits: &str| -> Value {
            let report = format!(r#"{{"rate_limits":{rate_limits}}}"#);
            let slim = slim_status_at(report.as_bytes(), now, Known::default()).unwrap();
            serde_json::from_str::<Value>(&slim).unwrap()["limits"].clone()
        };
        // Figures out of range, and a reset absurdly far off.
        assert_eq!(
            limits(
                r#"{"five_hour":{"used_percentage":1e300,"resets_at":1e300},
                    "seven_day":{"used_percentage":-40,"resets_at":99999999999999999999},
                    "x":{"used_percentage":100.5,"resets_at":-1}}"#
            ),
            json!([
                { "name": "five_hour", "used": 100.0, "resets_in": LIMIT_RESET_MAX },
                { "name": "seven_day", "used": 0.0, "resets_in": LIMIT_RESET_MAX },
            ])
        );
        // Names that are too long, empty, or not plain: escapes, spaces,
        // other scripts, something that would pass for markup, nothing
        // but punctuation.
        let long = "w".repeat(LIMIT_NAME_MAX + 1);
        let most = "w".repeat(LIMIT_NAME_MAX);
        let named = limits(&format!(
            r#"{{"{long}":{{"used_percentage":1}},"{most}":{{"used_percentage":2}},
                "":{{"used_percentage":3}},"a\u001b[31mb":{{"used_percentage":4}},
                "two words":{{"used_percentage":5}},"line\nbreak":{{"used_percentage":6}},
                "semaine":{{"used_percentage":7}},"sémaine":{{"used_percentage":8}},
                "<b>":{{"used_percentage":9}},"v2.opus-4":{{"used_percentage":10}},
                "___":{{"used_percentage":11}},"-x":{{"used_percentage":12}}}}"#
        ));
        let names: Vec<&str> = named
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["semaine", "v2.opus-4", most.as_str()]);
        // A thousand windows: the two everyone has, and the first few of
        // the rest.
        let many: String = (0..1000)
            .map(|i| format!(r#""w{i:04}":{{"used_percentage":{}}},"#, i % 100))
            .collect();
        let crowd = limits(&format!(
            r#"{{{many}"seven_day":{{"used_percentage":52}},"five_hour":{{"used_percentage":20}}}}"#
        ));
        let crowd = crowd.as_array().unwrap();
        assert_eq!(crowd.len(), LIMITS_MOST);
        assert_eq!(crowd[0]["name"], "five_hour");
        assert_eq!(crowd[1]["name"], "seven_day");
        assert_eq!(crowd[2]["name"], "w0000");
    }

    /// What `claude auth status` prints, for someone signed in that way.
    fn printed(method: &str) -> Vec<u8> {
        json!({
            "loggedIn": method != "none", "authMethod": method, "apiProvider": "firstParty",
            "email": "an address", "orgName": "an organisation", "subscriptionType": "max",
            "loginExpiresAt": "2027-01-01T00:00:00.000Z",
        })
        .to_string()
        .into_bytes()
    }

    /// The word for what it prints, with no API key in the environment.
    fn said(method: &str) -> Option<&'static str> {
        auth_said(&printed(method), None, || panic!("the settings were read"))
    }

    /// A folder of one test's own, for the helper's notes and whatever
    /// else it makes: nothing of a test goes in the folder everyone shares.
    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hexcode-{test}-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn how_claude_code_is_signed_in_is_read_from_what_it_prints() {
        for method in AUTH_METHODS {
            assert_eq!(said(method), Some(method));
        }
        // With a line of something else before and after, as a program
        // may print.
        let mut noisy = b"warning: something\n".to_vec();
        noisy.extend(printed("api_key"));
        noisy.extend(b"\n\n");
        assert_eq!(auth_said(&noisy, None, || None), Some("api_key"));
        // A word nobody has heard of, a word of the wrong kind, no word,
        // and no JSON at all: not known, and never an API key. Nor is the
        // helper's own word taken from Claude Code.
        for odd in [
            printed("sso"),
            printed("API_KEY"),
            printed("key_declined"),
            br#"{"authMethod":7}"#.to_vec(),
            br#"{"authMethod":null,"loggedIn":true}"#.to_vec(),
            br#"{"loggedIn":true}"#.to_vec(),
            br#"["api_key"]"#.to_vec(),
            b"Logged in with an API key".to_vec(),
            b"{".to_vec(),
            Vec::new(),
        ] {
            let read = auth_said(&odd, Some("a key"), || None);
            assert_eq!(read, None, "{}", String::from_utf8_lossy(&odd));
        }
    }

    #[test]
    fn nobody_is_signed_in_only_if_claude_code_says_so_twice_over() {
        let none = |logged_in: &str| {
            let printed = format!(r#"{{"authMethod":"none"{logged_in}}}"#);
            auth_said(printed.as_bytes(), None, || None)
        };
        assert_eq!(none(r#","loggedIn":false"#), Some("none"));
        // A setup that reaches Claude some other way may be called `none`
        // and be working: it is not told to log in. Nor is one that does
        // not say, or says it in some way not understood.
        assert_eq!(none(r#","loggedIn":true"#), None);
        assert_eq!(none(""), None);
        assert_eq!(none(r#","loggedIn":"false""#), None);
        assert_eq!(none(r#","loggedIn":null"#), None);
    }

    #[test]
    fn an_api_key_the_user_declined_is_not_called_an_api_key() {
        let key = "sk-test-0123456789-abcdefghijklmnopqrst";
        let tail = "abcdefghijklmnopqrst";
        let from_env =
            br#"{"loggedIn":true,"authMethod":"api_key","apiKeySource":"ANTHROPIC_API_KEY"}"#;
        let config = |responses: Value| -> Option<Vec<u8>> {
            let whole = json!({ "numStartups": 7, "customApiKeyResponses": responses });
            Some(whole.to_string().into_bytes())
        };
        let with = |responses: Value| auth_said(from_env, Some(key), || config(responses));
        // Declined: kept by its last twenty characters.
        assert_eq!(
            with(json!({ "approved": [], "rejected": ["other", tail] })),
            Some(AUTH_KEY_DECLINED)
        );
        // Approved, never asked about, or another key declined: an API
        // key, and so is one in both lists.
        assert_eq!(
            with(json!({ "approved": [tail], "rejected": [] })),
            Some("api_key")
        );
        assert_eq!(
            with(json!({ "approved": [], "rejected": [] })),
            Some("api_key")
        );
        assert_eq!(
            with(json!({ "rejected": ["not this key at all 1"] })),
            Some("api_key")
        );
        assert_eq!(
            with(json!({ "approved": [tail], "rejected": [tail] })),
            Some("api_key")
        );
        // The whole key is not what is kept, nor a part of another length.
        assert_eq!(with(json!({ "rejected": [key] })), Some("api_key"));
        assert_eq!(with(json!({ "rejected": [&tail[1..]] })), Some("api_key"));
        // Settings that are not there, cannot be read, or hold something
        // else: the key stands, since warning is the safe way to be wrong.
        assert_eq!(auth_said(from_env, Some(key), || None), Some("api_key"));
        for odd in [
            &b"not json"[..],
            b"{}",
            b"[]",
            br#"{"customApiKeyResponses":null}"#,
            br#"{"customApiKeyResponses":{"rejected":"abcdefghijklmnopqrst"}}"#,
            br#"{"customApiKeyResponses":{"rejected":[7,null,{}]}}"#,
        ] {
            let read = auth_said(from_env, Some(key), || Some(odd.to_vec()));
            assert_eq!(read, Some("api_key"), "{}", String::from_utf8_lossy(odd));
        }
        // No key in the environment after all, or an empty one: nothing
        // to look up.
        assert_eq!(
            auth_said(from_env, None, || panic!("read")),
            Some("api_key")
        );
        let empty = json!({ "rejected": [""] });
        assert_eq!(
            auth_said(from_env, Some(""), || config(empty)),
            Some("api_key")
        );
        // A key shorter than twenty characters is kept whole.
        let short = json!({ "rejected": ["short-key"] });
        assert_eq!(
            auth_said(from_env, Some("short-key"), || config(short)),
            Some(AUTH_KEY_DECLINED)
        );
        // Only a key from the environment is looked up: one from a
        // helper, from a login, or from who knows where is as reported,
        // and the settings are not read at all.
        for source in [r#""/login managed key""#, r#""apiKeyHelper""#, "null", "7"] {
            let printed = format!(r#"{{"authMethod":"api_key","apiKeySource":{source}}}"#);
            let read = auth_said(printed.as_bytes(), Some(key), || panic!("read"));
            assert_eq!(read, Some("api_key"), "{source}");
        }
        let unsaid = br#"{"authMethod":"api_key"}"#;
        assert_eq!(
            auth_said(unsaid, Some(key), || panic!("read")),
            Some("api_key")
        );
        let helper = br#"{"authMethod":"api_key_helper","apiKeySource":"ANTHROPIC_API_KEY"}"#;
        assert_eq!(
            auth_said(helper, Some(key), || panic!("read")),
            Some("api_key_helper")
        );
    }

    #[test]
    fn claude_codes_settings_are_looked_for_where_it_keeps_them() {
        let (dir, home) = (Path::new("/somewhere/else"), Path::new("/home/someone"));
        assert_eq!(
            claude_config(Some(dir), Some(home)),
            Some(PathBuf::from("/somewhere/else/.claude.json"))
        );
        assert_eq!(
            claude_config(None, Some(home)),
            Some(PathBuf::from("/home/someone/.claude.json"))
        );
        // A variable that is set to nothing names no folder.
        assert_eq!(
            claude_config(Some(Path::new("")), Some(home)),
            Some(PathBuf::from("/home/someone/.claude.json"))
        );
        assert_eq!(claude_config(None, None), None);
    }

    #[test]
    fn a_status_update_says_how_the_session_is_signed_in_and_nothing_else_of_it() {
        let report = br#"{"session_id":"abc","prompt_cache":{"ttl":"5m"}}"#;
        let slim = |auth| -> Value {
            let known = Known {
                auth,
                ..Known::default()
            };
            serde_json::from_str(&slim_status_at(report, 0, known).unwrap()).unwrap()
        };
        let sign_in = |word, subscribed_before| {
            Some(SignIn {
                word,
                subscribed_before,
            })
        };
        // Beside what was worked out, which is as it always was: an app
        // that knows nothing of the new word reads the old one.
        assert_eq!(
            slim(sign_in(AUTH_CLAUDE_AI, false)),
            json!({
                "hook_event_name": "StatusLine", "session_id": "abc",
                "billing": "api", "auth": "claude.ai",
            })
        );
        // That it was a subscription before, when it is something else
        // now.
        assert_eq!(
            slim(sign_in(AUTH_API_KEY, true)),
            json!({
                "hook_event_name": "StatusLine", "session_id": "abc",
                "billing": "api", "auth": "api_key", "subscribed_before": true,
            })
        );
        assert!(
            slim(sign_in(AUTH_API_KEY, false))
                .get("subscribed_before")
                .is_none()
        );
        // Not asked, or not answered: nothing is said, as an older helper
        // says nothing.
        let bare = slim(None);
        assert_eq!(bare["billing"], "api");
        assert!(bare.get("auth").is_none() && bare.get("subscribed_before").is_none());
    }

    #[test]
    fn claude_code_is_asked_at_the_first_status_line_and_then_every_few_minutes() {
        let dir = scratch("asked");
        let notes = dir.join("notes");
        let asked = std::cell::Cell::new(0);
        let ask = |method: &'static str| {
            let asked = &asked;
            move || {
                asked.set(asked.get() + 1);
                said(method)
            }
        };
        let word = |sign_in: Option<SignIn>| sign_in.map(|sign_in| sign_in.word);
        let start = 1_796_000_000;
        // The first status line of a session carries the answer.
        assert_eq!(
            word(signed_in(&notes, start, ask("claude.ai"))),
            Some("claude.ai")
        );
        assert_eq!(asked.get(), 1);
        // For a few minutes the answer is the one kept, whatever asking
        // would say: a status line is made every five seconds.
        for later in (5..AUTH_ASK_EVERY).step_by(5) {
            let now = start + later;
            assert_eq!(
                word(signed_in(&notes, now, ask("api_key"))),
                Some("claude.ai")
            );
        }
        assert_eq!(asked.get(), 1);
        // Then it is asked again, and a change is taken up: with it, that
        // the session was on a subscription before.
        let now = start + AUTH_ASK_EVERY;
        let changed = signed_in(&notes, now, ask("api_key"));
        assert_eq!(
            changed,
            Some(SignIn {
                word: "api_key",
                subscribed_before: true
            })
        );
        assert_eq!(signed_in(&notes, now + 5, ask("none")), changed);
        assert_eq!(asked.get(), 2);
        // Back on the subscription, nothing is said of before.
        let back = signed_in(&notes, now + AUTH_ASK_EVERY, ask("oauth_token")).unwrap();
        assert_eq!((back.word, back.subscribed_before), ("oauth_token", false));
        // Only the word is kept: nothing of whose account it is.
        let kept = std::fs::read_to_string(&notes).unwrap();
        assert!(
            kept.contains("oauth_token") && !kept.contains("address"),
            "{kept}"
        );
        // One that had an API key from the start was on nothing before.
        let fresh = dir.join("fresh");
        let first = signed_in(&fresh, now, ask("api_key")).unwrap();
        assert_eq!((first.word, first.subscribed_before), ("api_key", false));
        // A new run of Claude Code on the conversation is asked afresh,
        // and what an earlier run was signed in with is forgotten.
        let transcript = dir.join("t.jsonl");
        let transcript = transcript.to_str().unwrap();
        let own = notes_in(&dir, "auth", transcript);
        assert_eq!(
            word(signed_in(&own, now, ask("claude.ai"))),
            Some("claude.ai")
        );
        let begun = json!({
            "hook_event_name": "SessionStart", "source": "resume", "transcript_path": transcript,
        });
        session_started_in(&dir, begun.as_object().unwrap());
        let again = signed_in(&own, now + 1, ask("api_key")).unwrap();
        assert_eq!((again.word, again.subscribed_before), ("api_key", false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn asking_is_due_by_how_long_ago_it_was_done_and_whether_it_ended() {
        let now = 1_796_000_000;
        let asked = |asked| AuthNotes {
            asked,
            ..AuthNotes::default()
        };
        assert!(asked(None).due(now));
        // Answered, or failed: again in a few minutes, and no sooner.
        assert!(!asked(Some((now, true))).due(now));
        assert!(!asked(Some((now - AUTH_ASK_EVERY + 1, true))).due(now));
        assert!(asked(Some((now - AUTH_ASK_EVERY, true))).due(now));
        assert_eq!(AUTH_ASK_EVERY / 60, 3);
        // Still being asked by a helper beside this one: left to it. One
        // that never said how it went was stopped half way: asked again
        // once it has had more time than it is ever given.
        assert!(!asked(Some((now, false))).due(now));
        assert!(!asked(Some((now - AUTH_ASK_AGAIN + 1, false))).due(now));
        assert!(asked(Some((now - AUTH_ASK_AGAIN, false))).due(now));
        assert!(AUTH_ASK_AGAIN > AUTH_ASK_WAIT.as_secs());
        // Stopped half way again and again, it waits twice as long each
        // time, and never longer than it would after an answer.
        let stopped = |unended, ago| AuthNotes {
            asked: Some((now - ago, false)),
            unended,
            ..AuthNotes::default()
        };
        assert!(!stopped(1, 2 * AUTH_ASK_AGAIN - 1).due(now));
        assert!(stopped(1, 2 * AUTH_ASK_AGAIN).due(now));
        assert!(!stopped(2, 4 * AUTH_ASK_AGAIN - 1).due(now));
        assert!(stopped(2, 4 * AUTH_ASK_AGAIN).due(now));
        for often in [8, 9, 40, u32::MAX] {
            assert!(!stopped(often, AUTH_ASK_EVERY - 1).due(now));
            assert!(stopped(often, AUTH_ASK_EVERY).due(now));
        }
        // The clock was put back.
        assert!(asked(Some((now + 1, true))).due(now));
    }

    #[test]
    fn asking_that_fails_is_not_knowing_and_never_an_api_key() {
        let dir = scratch("fails");
        let notes = dir.join("notes");
        let word = |sign_in: Option<SignIn>| sign_in.map(|sign_in| sign_in.word);
        let start = 1_796_000_000;
        // It could not be run, or took too long; or what it printed
        // cannot be read.
        assert_eq!(signed_in(&notes, start, || None), None);
        // (And it is not tried again with every status line.)
        let again = || panic!("asked again five seconds after failing");
        assert_eq!(signed_in(&notes, start + 5, again), None);
        let garbled = || auth_said(b"Segmentation fault", None, || None);
        assert_eq!(signed_in(&notes, start + AUTH_ASK_EVERY, garbled), None);
        // A word that is none of those kept is not kept.
        assert_eq!(
            signed_in(&notes, start + 2 * AUTH_ASK_EVERY, || Some("root")),
            None
        );
        // An answer, and then asking fails: the answer stands for a
        // while, and is then let go.
        let t = start + 3 * AUTH_ASK_EVERY;
        assert_eq!(
            word(signed_in(&notes, t, || said("api_key"))),
            Some("api_key")
        );
        let mut at = t;
        while at + AUTH_ASK_EVERY <= t + AUTH_BELIEVED {
            at += AUTH_ASK_EVERY;
            assert_eq!(word(signed_in(&notes, at, || None)), Some("api_key"));
        }
        assert!(at > t, "an answer outlasts one asking that fails");
        assert_eq!(signed_in(&notes, at + AUTH_ASK_EVERY, || None), None);
        // A helper stopped while it was asking leaves word that it asked
        // and none of how it went: the next asks, and counts.
        let stopped = AuthNotes {
            asked: Some((at, false)),
            ..AuthNotes::default()
        };
        stopped.write(&notes);
        let soon = at + AUTH_ASK_AGAIN;
        assert_eq!(
            signed_in(&notes, soon - 1, || panic!("asked too soon")),
            None
        );
        let mut counted = AuthNotes::default();
        let seen = |counted: &mut AuthNotes| {
            *counted = AuthNotes::read(&notes);
            None
        };
        assert_eq!(signed_in(&notes, soon, || seen(&mut counted)), None);
        assert_eq!((counted.asked, counted.unended), (Some((soon, false)), 1));
        assert_eq!(AuthNotes::read(&notes).unended, 0);
        // Notes that cannot be read are no notes; a word in them that is
        // not one of those kept is no word.
        std::fs::write(&notes, b"not json").unwrap();
        assert_eq!(AuthNotes::read(&notes), AuthNotes::default());
        std::fs::write(
            &notes,
            br#"{"auth":"root","at":5,"asked":5,"answered":true}"#,
        )
        .unwrap();
        assert_eq!(AuthNotes::read(&notes).known(5), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_is_looked_for_on_the_path_and_where_it_is_installed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("find");
        let program = |folder: &str, mode: u32| -> PathBuf {
            let folder = dir.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join("claude");
            std::fs::write(&file, b"#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            file
        };
        let first = program("first", 0o755);
        let second = program("second", 0o755);
        let unrunnable = program("plain", 0o644);
        std::fs::create_dir_all(dir.join("folder/claude")).unwrap();
        let installed = program("home/.local/bin", 0o755);
        let home = dir.join("home");
        let path = |folders: &[&str]| -> std::ffi::OsString {
            std::env::join_paths(folders.iter().map(|folder| match *folder {
                "." | "" | "bin" => PathBuf::from(folder),
                folder => dir.join(folder),
            }))
            .unwrap()
        };
        let find = |folders: &[&str]| find_claude(Some(&path(folders)), Some(&home));
        // The first on the PATH, as a shell would have it.
        assert_eq!(find(&["first", "second"]), Some(first));
        // A file that cannot be run, a folder of that name and a folder
        // without one are passed over.
        assert_eq!(
            find(&["missing", "plain", "folder", "second"]),
            Some(second)
        );
        assert!(unrunnable.is_file());
        // Not on the PATH: where its installer puts it.
        assert_eq!(find(&["missing"]), Some(installed.clone()));
        assert_eq!(find_claude(None, Some(&home)), Some(installed.clone()));
        // A folder not named in full is never looked in: here that would
        // be wherever the session happens to be working.
        let here = std::env::current_dir().unwrap();
        for found in [find(&[".", "", "bin"]), find(&[])] {
            assert_eq!(found.as_ref(), Some(&installed));
            assert!(!found.unwrap().starts_with(&here));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stand-in for a program, in `dir`: a shell script.
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let file = dir.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// Whether the process whose number a script wrote into `file` is
    /// gone, looked for until it is or a few seconds have passed. Only
    /// that one process is asked after.
    fn gone(file: &Path) -> bool {
        let pid: libc::pid_t = std::fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("{}: {e}", file.display()))
            .trim()
            .parse()
            .unwrap();
        assert!(pid > 1);
        let give_up = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            // SAFETY: signal 0 delivers nothing; it only reports whether
            // the process exists.
            if unsafe { libc::kill(pid, 0) } != 0 {
                return true;
            }
            if std::time::Instant::now() >= give_up {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn a_program_that_is_asked_is_given_only_so_long_and_leaves_nothing_running() {
        use std::time::{Duration, Instant};
        let dir = scratch("bounded");
        let wait = Duration::from_millis(700);
        let at = |name: &str| dir.join(name);
        let pids = |name: &str| format!("{}", at(name).display());
        let timed = |program: &Path| {
            let begun = Instant::now();
            let printed = run_bounded(program, &["auth", "status"], wait);
            (printed, begun.elapsed())
        };

        // It answers, and ends: the answer, at once.
        let plain = script(&dir, "plain", r#"echo '{"authMethod":"claude.ai"}'"#);
        let (printed, took) = timed(&plain);
        assert_eq!(
            auth_said(&printed.unwrap(), None, || None),
            Some("claude.ai")
        );
        assert!(took < wait, "{took:?}");

        // It says nobody is signed in and fails, having said so.
        let failing = script(
            &dir,
            "failing",
            r#"echo '{"authMethod":"none","loggedIn":false}'; exit 1"#,
        );
        let (printed, _) = timed(&failing);
        assert_eq!(auth_said(&printed.unwrap(), None, || None), Some("none"));

        // It prints something that is no answer.
        let garbled = script(&dir, "garbled", "echo 'Segmentation fault'; exit 139");
        let (printed, _) = timed(&garbled);
        let printed = printed.unwrap();
        assert_eq!(printed, b"Segmentation fault\n");
        assert_eq!(auth_said(&printed, None, || None), None);

        // It answers and ends, leaving something of its own running that
        // still holds what it printed to: the answer is had at once, not
        // when that ends, and that is ended with it.
        let leaving = script(
            &dir,
            "leaving",
            &format!(
                "echo '{{\"authMethod\":\"api_key\"}}'\nsleep 30 &\necho $! > {}",
                pids("left.pid")
            ),
        );
        let (printed, took) = timed(&leaving);
        assert_eq!(auth_said(&printed.unwrap(), None, || None), Some("api_key"));
        assert!(took < wait, "{took:?}");
        assert!(gone(&at("left.pid")), "what it started was left running");

        // It never ends, and nor does what it started: given up on in
        // time, and both are ended.
        let hanging = script(
            &dir,
            "hanging",
            &format!(
                "echo $$ > {}\nsleep 30 &\necho $! > {}\necho '{{\"authMethod\":\"api_key\"}}'\nwait",
                pids("hung.pid"),
                pids("hung-child.pid")
            ),
        );
        let (printed, took) = timed(&hanging);
        assert_eq!(printed, None);
        assert!(
            took >= wait && took < wait + Duration::from_secs(1),
            "{took:?}"
        );
        assert!(gone(&at("hung.pid")), "the program was left running");
        assert!(
            gone(&at("hung-child.pid")),
            "what it started was left running"
        );

        // It prints without end: no more is kept than a little, and it
        // is not waited for.
        let endless = script(
            &dir,
            "endless",
            &format!("echo $$ > {}\nyes", pids("endless.pid")),
        );
        let (printed, took) = timed(&endless);
        assert_eq!(printed, None);
        assert!(took < wait + Duration::from_secs(1), "{took:?}");
        assert!(gone(&at("endless.pid")));

        // A program that is not there, or cannot be run, is no answer.
        assert_eq!(run_bounded(&at("missing"), &[], wait), None);
        std::fs::write(at("text"), b"not a program").unwrap();
        assert_eq!(run_bounded(&at("text"), &[], wait), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn times_are_written_as_transcripts_write_them() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00");
        assert_eq!(iso_time(1_796_222_142), "2026-12-02T14:35:42");
        assert_eq!(iso_time(951_782_400), "2000-02-29T00:00:00");
    }

    #[test]
    fn session_settings_install_hooks_and_a_status_line() {
        let settings: Value = serde_json::from_str(&hook_settings("h", "s")).unwrap();
        assert_eq!(settings["statusLine"]["command"], "s");
        assert_eq!(settings["statusLine"]["refreshInterval"], 5);
        assert_eq!(settings["hooks"]["Stop"][0]["hooks"][0]["command"], "h");
    }
}

#[cfg(test)]
mod asked_tests {
    use super::*;

    #[test]
    fn a_question_and_its_answer_round_trip_and_an_older_build_skips_them() {
        let mut wire = Vec::new();
        Frame::Ask.write(&mut wire).unwrap();
        let about = About {
            claude_session: Some("7bdbdd9c-999e".into()),
            name: Some("storefront".into()),
            model_id: Some("claude-opus-5-5".into()),
            model: Some("Opus 5.5".into()),
            effort: Some("high".into()),
            rc: Some(true),
            reported: true,
            exited: false,
            code: None,
            tail: "one\ntwo".into(),
            asked: Some(Asked {
                at: 1_800_000_000,
                from: Some("aaaa-bbbb".into()),
                name: Some("storefront".into()),
                session: Some("7bdbdd9c-999e".into()),
            }),
            attached: false,
        };
        Frame::About(about.to_json()).write(&mut wire).unwrap();
        let mut read = wire.as_slice();
        assert_eq!(Frame::read(&mut read).unwrap(), Some(Frame::Ask));
        let Some(Frame::About(said)) = Frame::read(&mut read).unwrap() else {
            panic!("no answer");
        };
        assert_eq!(About::from_json(&said), Some(about));
        // What a build from before these has for a frame it does not know
        // is what this one has for `Z`: skipped, and the stream goes on.
        // Both are small, as what is skipped must be.
        assert_eq!(wire[0], b'Q');
        assert_eq!(&wire[1..5], &[0, 0, 0, 0]);
        // An answer with nothing in it that is known is an answer still.
        assert_eq!(About::from_json("{}"), Some(About::default()));
        assert_eq!(About::from_json("[]"), None);
    }

    #[test]
    fn how_a_session_was_started_is_said_in_its_description_and_nowhere_it_was_not() {
        let spec = RemoteSpec {
            dir: "~/work/storefront".into(),
            args: vec!["--remote-control".into(), "storefront".into()],
            shell: false,
            size: Size {
                cols: 120,
                rows: 40,
                pixel_width: 0,
                pixel_height: 0,
            },
        };
        // The app's own description says nothing of it, as ever.
        assert_eq!(Asked::of(spec.to_json().as_bytes()), None);
        assert!(!spec.to_json().contains("asked"));
        let asked = Asked {
            at: 1_800_000_000,
            from: None,
            name: Some("storefront".into()),
            session: None,
        };
        let described = asked.described(&spec);
        assert_eq!(Asked::of(described.as_bytes()), Some(asked));
        // And what is to be run reads the same with it there: a daemon
        // from any build starts the same session.
        assert_eq!(RemoteSpec::from_json(described.as_bytes()), Some(spec));
        // Something else in its place is not how a session was started.
        assert_eq!(Asked::of(br#"{"dir":"~","asked":true}"#), None);
        assert_eq!(Asked::of(b"not json"), None);
    }

    #[test]
    fn word_that_a_session_was_started_names_it_and_is_no_hook_event() {
        let event = added_event("18ee3da9b2229280");
        assert_eq!(added_id(&event).as_deref(), Some("18ee3da9b2229280"));
        // Nothing in it is a field a hook event's status is told by.
        let v: Value = serde_json::from_str(&event).unwrap();
        for field in HOOK_FIELDS.iter().filter(|f| **f != "hook_event_name") {
            assert!(v.get(*field).is_none(), "{field}");
        }
        assert!(!is_clipboard_event(event.as_bytes()));
        // A name that could not be a session's is no word of one: it
        // would end up in a command line.
        assert_eq!(added_id(&added_event("a; rm -rf ~")), None);
        assert_eq!(added_id(&added_event("")), None);
        assert_eq!(added_id(&added_event(&"a".repeat(65))), None);
        // Nor is a hook event that happens to mention the name.
        assert_eq!(
            added_id(r#"{"hook_event_name":"Stop","id":"abc","tool_name":"SessionAdded"}"#),
            None
        );
        assert_eq!(added_id("SessionAdded"), None);
    }

    #[test]
    fn what_a_daemon_says_of_its_session_is_the_last_word_of_its_events() {
        let mut about = About::default();
        about.heard(std::iter::empty::<&str>());
        assert!(!about.reported);
        let events = [
            r#"{"hook_event_name":"SessionStart","source":"startup","session_id":"old-1"}"#.to_owned(),
            added_event("18ee3da9b2229280"),
            clipboard_event("copied").unwrap(),
            r#"{"hook_event_name":"StatusLine","session_id":"new-2","session_name":"storefront","model":"Opus 5.5","model_id":"claude-opus-5-5","effort":"high"}"#.to_owned(),
            r#"{"hook_event_name":"UserPromptSubmit","session_id":"new-2"}"#.to_owned(),
        ];
        about.heard(events.iter());
        assert!(about.reported);
        assert_eq!(about.claude_session.as_deref(), Some("new-2"));
        assert_eq!(about.name.as_deref(), Some("storefront"));
        assert_eq!(about.model_id.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(about.effort.as_deref(), Some("high"));
        assert_eq!(about.rc, None);
        // A report from a helper of an older build names no model that
        // could be passed on: then none is known, not the one before.
        about.heard([r#"{"hook_event_name":"StatusLine","model":"Sonnet 5.5","rc":true}"#].iter());
        assert_eq!(about.model_id, None);
        assert_eq!(about.model.as_deref(), Some("Sonnet 5.5"));
        assert_eq!(about.rc, Some(true));
        // Word passed round alone is not Claude Code having said anything.
        let mut quiet = About::default();
        quiet.heard([added_event("18ee3da9b2229280")].iter());
        assert!(!quiet.reported);
    }

    #[test]
    fn a_report_names_the_model_as_claude_code_takes_it() {
        let payload = br#"{"session_id":"s","model":{"id":"claude-opus-5-5","display_name":"Opus 5.5"},"effort":{"level":"high"}}"#;
        let slim = slim_status_at(payload, 0, Known::default()).unwrap();
        let v: Value = serde_json::from_str(&slim).unwrap();
        assert_eq!(v["model_id"], "claude-opus-5-5");
        assert_eq!(v["model"], "Opus 5.5");
        // And says nothing of it where Claude Code did not.
        let slim = slim_status_at(
            br#"{"model":{"display_name":"Opus 5.5"}}"#,
            0,
            Known::default(),
        );
        let v: Value = serde_json::from_str(&slim.unwrap()).unwrap();
        assert!(v.get("model_id").is_none());
    }

    #[test]
    fn the_last_lines_a_program_printed_are_given_as_plain_text() {
        let printed =
            b"\x1b]0;a title\x07\x1b[1mzsh:\x1b[0m command not found: claude\r\n\r\n\x1b(B\x1b[2K";
        assert_eq!(plain_tail(printed, 6), "zsh: command not found: claude");
        let many = b"one\ntwo\n\nthree\nfour\n";
        assert_eq!(plain_tail(many, 2), "three\nfour");
        assert_eq!(plain_tail(b"", 6), "");
        // A string with no end takes the rest with it, and no more.
        assert_eq!(plain_tail(b"said\n\x1b]0;never ended", 6), "said");
    }

    #[test]
    fn a_report_that_says_nothing_new_is_sent_again_only_after_a_while() {
        let dir = std::env::temp_dir().join(format!("hexcode-sent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("sent");
        // As Claude Code reports: times are moments, and are passed on as how long it is.
        let report = |now: u64, cost: f64, expires: f64| {
            let full = json!({
                "session_id": "abc",
                "cost": { "total_cost_usd": cost },
                "prompt_cache": { "ttl": "1h", "expires_at": expires },
                "rate_limits": {
                    "five_hour": { "used_percentage": 20.0, "resets_at": 9_000.5 },
                    "seven_day": { "used_percentage": 3.0 },
                },
            });
            slim_status_at(full.to_string().as_bytes(), now, Known::default()).unwrap()
        };
        let sent = std::cell::Cell::new(0);
        let tell = |now: u64, cost: f64, expires: f64, to: &str, could: bool| {
            let before = sent.get();
            let slim = report(now, cost, expires);
            send_status(&notes, status_says(&slim, now, to, 7), now, || {
                sent.set(sent.get() + 1);
                could
            });
            sent.get() > before
        };
        // Every five seconds nothing new: one in four.
        let said: Vec<u64> = (0..13)
            .map(|n| 1_000 + 5 * n)
            .filter(|now| tell(*now, 0.5, 4_000.25, "app", true))
            .collect();
        assert_eq!(said, [1_000, 1_020, 1_040, 1_060]);
        // Whatever is new is said at once: a cost, a cache that lasts longer, one that is
        // over, a window that was reset; and all of it to somebody else.
        assert!(tell(1_061, 0.6, 4_000.25, "app", true));
        assert!(!tell(1_062, 0.6, 4_000.25, "app", true));
        assert!(tell(1_063, 0.6, 5_000.25, "app", true));
        assert!(tell(1_064, 0.6, 5_000.25, "another", true));
        assert!(tell(4_999, 0.6, 5_000.25, "another", true));
        // (Less than a second is none.)
        assert!(tell(5_000, 0.6, 5_000.25, "another", true));
        assert!(!tell(5_001, 0.6, 5_000.25, "another", true));
        // Over, it is as much so later.
        assert!(!tell(5_006, 0.6, 5_000.25, "another", true));
        assert!(tell(9_001, 0.6, 5_000.25, "another", true));
        // What could not be handed over is not said: the next is sent, new or not. So it is
        // after the clock was put back, and with notes that nobody can read.
        assert!(tell(9_002, 0.7, 5_000.25, "another", false));
        assert!(tell(9_003, 0.7, 5_000.25, "another", true));
        assert!(!tell(9_004, 0.7, 5_000.25, "another", true));
        assert!(tell(8_000, 0.7, 5_000.25, "another", true));
        std::fs::write(&notes, "what is this").unwrap();
        assert!(tell(8_001, 0.7, 5_000.25, "another", true));
        std::fs::remove_dir_all(&dir).unwrap();
        // It is never so long that the app takes the session for a silent one.
        let most = std::time::Duration::from_secs(STATUS_SAME_EVERY + STATUS_REFRESH_SECS);
        assert!(most + most / 2 < crate::whose::QUIET && most * 2 < crate::usage::STALE);
    }

    /// How many of a day's reports of a session nothing happens in go out, with
    /// what Claude Code reports as numbers that are whole.
    #[test]
    fn one_in_four_of_a_days_idle_reports_goes_out() {
        let dir = std::env::temp_dir().join(format!("hexcode-day-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("sent");
        let start = 1_798_250_000u64;
        // A cache that ends after 50 minutes, and windows that are reset in the day.
        let full = |now: u64| {
            json!({
                "session_id": "abc", "cost": { "total_cost_usd": 1.25, "total_duration_ms": now },
                "context_window": { "used_percentage": 22, "context_window_size": 200_000 },
                "prompt_cache": { "warm": true, "ttl": "1h", "expires_at": start + 3000 },
                "rate_limits": {
                    "five_hour": { "used_percentage": 12, "resets_at": start + 9_001 },
                    "seven_day": { "used_percentage": 40, "resets_at": start + 200_000 },
                },
            })
            .to_string()
        };
        for (every, name) in [
            (5.0, "on time"),
            (5.05, "a little late"),
            (4.99, "a little early"),
        ] {
            let _ = std::fs::remove_file(&notes);
            let (mut all, mut sent, mut last, mut longest) = (0u32, 0u32, start, 0);
            loop {
                let now = start + (f64::from(all) * every) as u64;
                if now >= start + 86_400 {
                    break;
                }
                all += 1;
                let slim = slim_status_at(full(now).as_bytes(), now, Known::default()).unwrap();
                send_status(&notes, status_says(&slim, now, "app", 7), now, || {
                    sent += 1;
                    longest = longest.max(now - last);
                    last = now;
                    true
                });
            }
            assert!(sent * 100 <= all * 26, "{name}: {sent} of {all}");
            assert!(longest <= 26, "{name}: {longest} s apart");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A conversation that goes on in the background too has the session's own
    /// settings, and so its socket, and here its transcript. Whoever reported first goes on
    /// being the one who does; if that is the one in the background, nothing comes from the
    /// session's own, and after `QUIET` the other is believed.
    #[test]
    fn the_sessions_own_is_heard_though_another_says_the_same() {
        use crate::whose::{Own, Said};
        let dir = std::env::temp_dir().join(format!("hexcode-two-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("sent");
        let slim = r#"{"hook_event_name":"StatusLine","session_id":"abc","cost":1.5}"#;
        let start = std::time::Instant::now();
        let at = |secs: u64| start + std::time::Duration::from_secs(secs);
        let mut own = Own::default();
        let said = |outside: bool| Said {
            outside,
            conversation: Some("abc"),
            begins: false,
        };
        // (The session's own has been heard before that.)
        assert!(own.heeds(said(false), false, at(0)));
        let (mut from_own, mut believed) = (0, 0);
        for secs in 1..200u64 {
            // Each every five seconds, the one in the background a little before.
            let outside = match secs % 5 {
                1 => true,
                3 => false,
                _ => continue,
            };
            // (Both are given the same socket: `to` is the same.)
            let by = if outside { 9 } else { 7 };
            send_status(&notes, status_says(slim, secs, "socket", by), secs, || {
                let heard = own.heeds(said(outside), false, at(secs));
                from_own += u32::from(!outside);
                believed += u32::from(outside && heard);
                true
            });
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            from_own > 0 && believed == 0,
            "the session's own was heard {from_own} times, the other believed {believed} times"
        );
    }

    #[test]
    fn a_lock_that_nobody_lets_go_of_is_not_waited_for_long() {
        let dir = std::env::temp_dir().join(format!("hexcode-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("sent");
        let held = lock_notes(&notes, SENT_WAIT).unwrap();
        let began = std::time::Instant::now();
        assert!(lock_notes(&notes, SENT_WAIT).is_none());
        // What is to be sent is sent all the same.
        let mut sent = false;
        send_status(&notes, 1, 1, || {
            sent = true;
            true
        });
        assert!(sent && began.elapsed() < std::time::Duration::from_secs(3));
        drop(held);
        assert!(lock_notes(&notes, SENT_WAIT).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
