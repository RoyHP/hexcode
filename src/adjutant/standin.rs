//! A server on this Mac that stands in for the real ones in tests. It answers as it is
//! told, and as wrongly as it is told: slowly, half, not at all.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use serde_json::Value;

/// What it was asked.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub method: String,
    /// With its query.
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Asked {
    pub fn header(&self, name: &str) -> &str {
        let is_it = |(its, _): &&(String, String)| its.eq_ignore_ascii_case(name);
        self.headers
            .iter()
            .find(is_it)
            .map_or("", |(_, value)| value)
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }

    /// A field of a form that was sent, or of the query.
    pub fn field(&self, name: &str) -> String {
        let query = self.path.split_once('?').map_or("", |(_, query)| query);
        let fields = query.split('&').chain(self.body.split('&'));
        let value = fields
            .filter_map(|f| f.split_once('='))
            .find(|(its, _)| *its == name);
        value.map_or(String::new(), |(_, value)| super::gmail::unescaped(value))
    }

    pub fn is(&self, method: &str, start: &str) -> bool {
        self.method == method && self.path.starts_with(start)
    }
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Before anything is said, and between the pieces (events) of the body.
    pub after: Duration,
    pub between: Option<(&'static str, Duration)>,
    /// The connection ends when so many bytes of the body were sent.
    pub breaks_off: Option<usize>,
}

impl Reply {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.into(),
            after: Duration::ZERO,
            between: None,
            breaks_off: None,
        }
    }

    pub fn json(body: Value) -> Self {
        Self::new(200, body.to_string())
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers
            .retain(|(its, _)| !its.eq_ignore_ascii_case(name));
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn after(mut self, wait: Duration) -> Self {
        self.after = wait;
        self
    }

    pub fn breaks_off(mut self, at: usize) -> Self {
        self.breaks_off = Some(at);
        self
    }
}

type Answers = dyn Fn(&Asked) -> Reply + Send + Sync;

pub struct Standin {
    pub url: String,
    pub port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
    over: Arc<AtomicBool>,
    listens: Option<std::thread::JoinHandle<()>>,
}

impl Standin {
    pub fn new(answers: impl Fn(&Asked) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (asked, over) = (
            Arc::<Mutex<Vec<Asked>>>::default(),
            Arc::<AtomicBool>::default(),
        );
        let answers: Arc<Answers> = Arc::new(answers);
        let (heard, ended) = (asked.clone(), over.clone());
        let listens = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if ended.load(Relaxed) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let (heard, answers) = (heard.clone(), answers.clone());
                std::thread::spawn(move || {
                    let _ = serve(stream, &heard, &*answers);
                });
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}"),
            port,
            asked,
            over,
            listens: Some(listens),
        }
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    pub fn count(&self, method: &str, start: &str) -> usize {
        self.asked()
            .iter()
            .filter(|asked| asked.is(method, start))
            .count()
    }
}

impl Drop for Standin {
    fn drop(&mut self) {
        self.over.store(true, Relaxed);
        // (Gone is gone: whoever asks after this finds nobody, and not a door that is
        // just being shut.)
        if TcpStream::connect(("127.0.0.1", self.port)).is_ok()
            && let Some(listens) = self.listens.take()
        {
            let _ = listens.join();
        }
    }
}

fn serve(stream: TcpStream, heard: &Mutex<Vec<Asked>>, answers: &Answers) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut stream = stream;
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace().map(str::to_owned);
    let mut asked = Asked {
        method: words.next().unwrap_or_default(),
        path: words.next().unwrap_or_default(),
        ..Asked::default()
    };
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.trim_end().split_once(':') else {
            break;
        };
        asked
            .headers
            .push((name.to_owned(), value.trim().to_owned()));
    }
    if asked.method.is_empty() {
        return Ok(());
    }
    let length = asked.header("content-length").parse().unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    asked.body = String::from_utf8_lossy(&body).into_owned();
    heard.lock().unwrap().push(asked.clone());

    let reply = answers(&asked);
    std::thread::sleep(reply.after);
    // (Zero: it hangs up and says nothing.)
    if reply.status == 0 {
        return Ok(());
    }
    let mut head = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", reply.status);
    if reply.between.is_none() {
        head += &format!("content-length: {}\r\n", reply.body.len());
    }
    for (name, value) in &reply.headers {
        head += &format!("{name}: {value}\r\n");
    }
    stream.write_all((head + "\r\n").as_bytes())?;
    let body = &reply.body[..reply
        .breaks_off
        .unwrap_or(reply.body.len())
        .min(reply.body.len())];
    match reply.between {
        None => stream.write_all(body)?,
        Some((end, wait)) => {
            for piece in String::from_utf8_lossy(body).split_inclusive(end) {
                stream.write_all(piece.as_bytes())?;
                stream.flush()?;
                std::thread::sleep(wait);
            }
        }
    }
    stream.flush()
}

/// Have something done as the engine's thread would do it.
pub fn block<T>(work: impl Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    runtime.unwrap().block_on(work)
}
