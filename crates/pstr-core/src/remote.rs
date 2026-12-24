//! A phone as the TV's remote, in the phone's browser.
//!
//! The TV listens on its local network address at a secret path and shows
//! that address as a QR code. The phone's camera opens it, and the page it
//! gets is a remote: a D-pad, play and pause, a seek bar, the audio and
//! subtitle tracks, the volume, and what a TV remote is worst at, typing. The
//! text box searches the library and lists what was found, and while a text
//! field on the TV has the focus it types into that. What there is to go on
//! watching starts from the phone too. Nothing is installed on the phone, so an
//! iPhone is as good a remote as an Android phone.
//!
//! The front end tells the server what is playing and on offer
//! ([`Remote::set_state`]), which the page polls, and takes what the phone asks
//! for from [`Remote::next`].
//!
//! ## What protects it
//!
//! The same as [`crate::handoff`]: the path is the key (60 bits, drawn fresh
//! each time the remote is turned on), the listener is bound to the one
//! address shown, and every other path is a 404. Unlike the hand-off it lasts
//! as long as the front end keeps it, because a remote that stops working in
//! the middle of an episode is no remote. Turning it off and on again draws a
//! new key, which is how a phone is shut out.
//!
//! The page runs a script, its own and nothing else: the CSP allows scripts
//! from this origin only, and the page has no inline script, takes no input
//! it echoes back, and loads nothing from anywhere else.
//!
//! Plain HTTP, for the reason the hand-off gives.

use crate::error::Result;
use crate::handoff::{READ_TIMEOUT, Request, WRITE_TIMEOUT, read_request, same, token};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// The longest search the phone may send: a search, not a document.
const TEXT_LIMIT: usize = 200;

/// The longest text the phone may type into a field: a share link with its
/// password fits many times over.
const FIELD_LIMIT: usize = 2_000;

/// How long after its last poll a phone still counts as connected. The page
/// polls every second, and a phone in a pocket stops.
const CONNECTED_FOR: Duration = Duration::from_secs(5);

/// A key on the remote, as a TV remote has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Menu,
}

/// What a volume button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Volume {
    Up,
    Down,
    Mute,
}

/// What the phone asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Command {
    /// A key, pressed and released.
    Key {
        key: Key,
    },
    PlayPause,
    /// Seconds forward, or back when negative.
    SeekBy {
        seconds: f64,
    },
    /// To this many seconds from the start.
    SeekTo {
        seconds: f64,
    },
    NextEpisode,
    PreviousEpisode,
    /// Take the offer in [`State::skip`].
    Skip,
    Volume {
        change: Volume,
    },
    /// A track id from [`State::audio`]; the front end's own numbering.
    Audio {
        id: i64,
    },
    /// A track id from [`State::subtitles`], or 0 for none.
    Subtitle {
        id: i64,
    },
    /// Search for this, as if typed into the TV's search.
    Search {
        text: String,
    },
    /// Put this into the text field of [`State::field`], in place of what it
    /// holds. `field` is the label it was typed for: the focus can have moved
    /// on before it arrives.
    Type {
        field: String,
        text: String,
    },
    /// Play an episode of a [`Card`].
    Play {
        title: String,
        episode: String,
    },
    /// Show the page of a [`Card`]'s title on the TV.
    Open {
        title: String,
    },
}

impl Command {
    /// The command with its numbers and text made safe to act on, or `None`
    /// for one that cannot be.
    fn sanitized(self) -> Option<Self> {
        match self {
            Self::SeekBy { seconds } if seconds.is_finite() => Some(Self::SeekBy {
                seconds: seconds.clamp(-600.0, 600.0),
            }),
            Self::SeekTo { seconds } if seconds.is_finite() && seconds >= 0.0 => {
                Some(Self::SeekTo { seconds })
            }
            Self::SeekBy { .. } | Self::SeekTo { .. } => None,
            Self::Search { text } => Some(Self::Search {
                text: one_line(&text, TEXT_LIMIT),
            }),
            Self::Type { field, text } => Some(Self::Type {
                field,
                text: one_line(&text, FIELD_LIMIT),
            }),
            other => Some(other),
        }
    }
}

/// `text` without control characters or space around it, `limit` characters
/// at most.
fn one_line(text: &str, limit: usize) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    let text: String = text.trim().chars().take(limit).collect();
    text.trim_end().to_owned()
}

/// One audio or subtitle track, as the page lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: i64,
    pub label: String,
    pub selected: bool,
}

/// A title the phone can start or open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// The title's key, for [`Command::Open`] and [`Command::Play`].
    pub title: String,
    /// The episode to go on with, where there is one.
    pub episode: Option<String>,
    pub name: String,
    /// What tells it from another of its name: an episode, a year.
    pub line: String,
    /// How far through the episode is, from 0 to 1.
    pub progress: Option<f64>,
}

/// The text field on the TV that has the focus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub label: String,
    /// A password: the page does not offer to type it, because what it sends
    /// is not encrypted.
    pub secret: bool,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub query: String,
    pub cards: Vec<Card>,
}

/// What the TV is showing, as the page draws it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The show or film playing; `None` when nothing plays.
    pub title: Option<String>,
    /// The episode's own line under the title, such as "S1 E3 · The Box".
    pub subtitle: Option<String>,
    pub paused: bool,
    pub position: f64,
    /// `None` until the file says how long it is.
    pub duration: Option<f64>,
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
    pub has_next: bool,
    pub has_previous: bool,
    /// What can be skipped now, as its button on the TV says: "Skip opening".
    pub skip: Option<String>,
    /// Whether the TV lets an app change its volume.
    pub volume: bool,
    pub field: Option<Field>,
    /// Continue watching, the most recent first.
    pub shelf: Vec<Card>,
    /// `None` while nothing is searched for.
    pub found: Option<Found>,
}

/// A running remote. Dropping it stops the listener.
pub struct Remote {
    url: String,
    commands: Mutex<mpsc::Receiver<Command>>,
    state: Arc<watch::Sender<State>>,
    seen: Arc<parking_lot::Mutex<Option<Instant>>>,
    closed: watch::Sender<bool>,
    accept: JoinHandle<()>,
}

struct Shared {
    token: String,
    commands: mpsc::Sender<Command>,
    state: Arc<watch::Sender<State>>,
    /// When a phone last asked for the state.
    seen: Arc<parking_lot::Mutex<Option<Instant>>>,
}

impl Remote {
    /// Listen on `host`, the TV's own address on its home network.
    ///
    /// Must be called within a tokio runtime: the listener runs on it.
    pub fn start(host: IpAddr) -> Result<Self> {
        let listener = std::net::TcpListener::bind(SocketAddr::new(host, 0))?;
        listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(listener)?;
        let address = listener.local_addr()?;
        let token = token()?;
        let url = format!("http://{address}/{token}");
        // A phone that taps faster than the TV acts loses the oldest taps
        // rather than queueing a minute of them.
        let (commands, receiver) = mpsc::channel(16);
        let state = Arc::new(watch::Sender::new(State::default()));
        let seen = Arc::new(parking_lot::Mutex::new(None));
        let shared = Arc::new(Shared {
            token,
            commands,
            state: Arc::clone(&state),
            seen: Arc::clone(&seen),
        });
        let accept = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, Arc::clone(&shared)));
            }
        });
        Ok(Self {
            url,
            commands: Mutex::new(receiver),
            state,
            seen,
            closed: watch::Sender::new(false),
            accept,
        })
    }

    /// The address the QR code carries.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The QR code for [`Self::url`].
    pub fn qr(&self) -> Result<crate::handoff::Qr> {
        crate::handoff::Qr::encode(&self.url)
    }

    /// What is playing now, for the page's next poll.
    pub fn set_state(&self, state: State) {
        self.state.send_replace(state);
    }

    /// Whether a phone has the page open now.
    pub fn connected(&self) -> bool {
        self.seen
            .lock()
            .is_some_and(|seen| seen.elapsed() < CONNECTED_FOR)
    }

    /// The next thing a phone asks for, or `None` once the remote is closed.
    pub async fn next(&self) -> Option<Command> {
        let mut closed = self.closed.subscribe();
        if *closed.borrow_and_update() {
            return None;
        }
        let mut commands = self.commands.lock().await;
        tokio::select! {
            command = commands.recv() => command,
            _ = closed.wait_for(|closed| *closed) => None,
        }
    }

    /// Stop answering; every phone is shut out.
    pub fn close(&self) {
        self.accept.abort();
        self.closed.send_replace(true);
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.accept.abort();
    }
}

impl fmt::Debug for Remote {
    // The URL is the key; it is not for logs.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Remote").finish_non_exhaustive()
    }
}

async fn serve(mut stream: TcpStream, shared: Arc<Shared>) {
    let Ok(Ok(Some(request))) = timeout(READ_TIMEOUT, read_request(&mut stream)).await else {
        return;
    };
    let response = respond(&shared, request).await;
    let _ = timeout(WRITE_TIMEOUT, async {
        stream.write_all(&response).await?;
        stream.shutdown().await
    })
    .await;
}

async fn respond(shared: &Shared, request: Request) -> Vec<u8> {
    let path = request.path.strip_prefix('/').unwrap_or_default();
    let (key, rest) = path.split_once('/').unwrap_or((path, ""));
    if !same(key, &shared.token) {
        return reply("404 Not Found", "text/plain; charset=utf-8", b"Not found");
    }
    if !path.contains('/') {
        // The page's own requests are relative, so it has to be served from
        // the directory the key names, not from a file of that name.
        let mut response = reply("308 Permanent Redirect", "text/plain; charset=utf-8", b"");
        let location = format!("Location: /{key}/\r\n");
        let at = response
            .windows(2)
            .position(|pair| pair == b"\r\n")
            .unwrap_or(0)
            + 2;
        response.splice(at..at, location.into_bytes());
        return response;
    }
    match (request.method.as_str(), rest) {
        ("GET" | "HEAD", "") => reply("200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
        ("GET" | "HEAD", "remote.js") => reply(
            "200 OK",
            "text/javascript; charset=utf-8",
            SCRIPT.as_bytes(),
        ),
        ("GET", "state") => {
            *shared.seen.lock() = Some(Instant::now());
            let state = shared.state.borrow().clone();
            let body = serde_json::to_vec(&state).unwrap_or_default();
            reply("200 OK", "application/json", &body)
        }
        ("POST", "command") => command(shared, &request.body).await,
        _ => reply("404 Not Found", "text/plain; charset=utf-8", b"Not found"),
    }
}

async fn command(shared: &Shared, body: &[u8]) -> Vec<u8> {
    let Some(command) = serde_json::from_slice::<Command>(body)
        .ok()
        .and_then(Command::sanitized)
    else {
        return reply(
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Not a command",
        );
    };
    match shared.commands.try_send(command) {
        Ok(()) => reply("204 No Content", "text/plain; charset=utf-8", b""),
        Err(mpsc::error::TrySendError::Full(_)) => reply(
            "429 Too Many Requests",
            "text/plain; charset=utf-8",
            b"Busy",
        ),
        Err(mpsc::error::TrySendError::Closed(_)) => reply(
            "503 Service Unavailable",
            "text/plain; charset=utf-8",
            b"The TV stopped listening",
        ),
    }
}

fn reply(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

const PAGE: &str = include_str!("remote/page.html");
const SCRIPT: &str = include_str!("remote/remote.js");

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::io::AsyncReadExt;

    async fn send(url: &str, method: &str, rest: &str, body: &str) -> String {
        let address = url
            .strip_prefix("http://")
            .and_then(|rest| rest.split_once('/'))
            .map(|(address, _)| address.to_owned())
            .unwrap();
        let path = url.split_once(&address).unwrap().1;
        let mut stream = TcpStream::connect(&address).await.unwrap();
        let request = format!(
            "{method} {path}{rest} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }

    #[tokio::test]
    async fn a_command_from_the_page_reaches_the_front_end() {
        let remote = Remote::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        let response = send(remote.url(), "GET", "", "").await;
        assert!(response.starts_with("HTTP/1.1 308"), "{response}");
        let page = send(remote.url(), "GET", "/", "").await;
        assert!(
            page.starts_with("HTTP/1.1 200") && page.contains("remote.js"),
            "{page}"
        );

        let response = send(
            remote.url(),
            "POST",
            "/command",
            r#"{"do":"key","key":"up"}"#,
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 204"), "{response}");
        assert_eq!(remote.next().await, Some(Command::Key { key: Key::Up }));

        send(
            remote.url(),
            "POST",
            "/command",
            r#"{"do":"seek-by","seconds":-10}"#,
        )
        .await;
        assert_eq!(
            remote.next().await,
            Some(Command::SeekBy { seconds: -10.0 })
        );
    }

    #[tokio::test]
    async fn the_page_reads_what_the_tv_says_is_playing() {
        let remote = Remote::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        remote.set_state(State {
            title: Some("Drag Race".into()),
            position: 42.0,
            ..State::default()
        });
        let response = send(remote.url(), "GET", "/state", "").await;
        let body = response.split_once("\r\n\r\n").unwrap().1;
        let state: State = serde_json::from_str(body).unwrap();
        assert_eq!(state.title.as_deref(), Some("Drag Race"));
        assert_eq!(state.position, 42.0);
    }

    #[tokio::test]
    async fn a_wrong_key_or_a_bad_command_gets_nothing() {
        let remote = Remote::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        let wrong = remote.url().rsplit_once('/').unwrap().0.to_owned() + "/aaaaaaaaaaaa";
        let response = send(&wrong, "POST", "/command", r#"{"do":"play-pause"}"#).await;
        assert!(response.starts_with("HTTP/1.1 404"), "{response}");

        let response = send(
            remote.url(),
            "POST",
            "/command",
            r#"{"do":"seek-to","seconds":-1}"#,
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 400"), "{response}");
        let response = send(remote.url(), "POST", "/command", "rm -rf").await;
        assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    }

    #[tokio::test]
    async fn a_phone_counts_as_connected_once_its_page_asks_for_the_state() {
        let remote = Remote::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        send(remote.url(), "GET", "/", "").await;
        assert!(!remote.connected());
        send(remote.url(), "GET", "/state", "").await;
        assert!(remote.connected());
    }

    #[tokio::test]
    async fn an_episode_can_be_started_and_a_field_filled_from_the_phone() {
        let remote = Remote::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        for (body, wanted) in [
            (
                r#"{"do":"play","title":"t","episode":"e"}"#,
                Command::Play {
                    title: "t".into(),
                    episode: "e".into(),
                },
            ),
            (
                r#"{"do":"type","field":"Address","text":" https://example.org/x \n"}"#,
                Command::Type {
                    field: "Address".into(),
                    text: "https://example.org/x".into(),
                },
            ),
            (
                r#"{"do":"volume","change":"mute"}"#,
                Command::Volume {
                    change: Volume::Mute,
                },
            ),
            (r#"{"do":"skip"}"#, Command::Skip),
        ] {
            let response = send(remote.url(), "POST", "/command", body).await;
            assert!(response.starts_with("HTTP/1.1 204"), "{body}: {response}");
            assert_eq!(remote.next().await, Some(wanted));
        }
    }

    /// Some phones draw characters such as the play triangle as emoji, so the
    /// page draws its own icons.
    #[test]
    fn the_page_has_no_character_a_phone_could_draw_as_an_emoji() {
        for c in PAGE.chars().chain(SCRIPT.chars()) {
            assert!(
                !matches!(c, '\u{2190}'..='\u{21ff}' | '\u{2300}'..='\u{2bff}' | '\u{fe0f}' | '\u{1f000}'..),
                "{c:?}"
            );
        }
    }

    #[test]
    fn typed_text_is_trimmed_of_control_characters_and_capped() {
        let long = "a".repeat(500);
        let Some(Command::Search { text }) = (Command::Search {
            text: format!(" \u{7}{long}\n"),
        })
        .sanitized() else {
            panic!("a search stays a search");
        };
        assert_eq!(text.len(), TEXT_LIMIT);
        assert!(text.chars().all(|c| c == 'a'));
    }

    #[tokio::test]
    async fn closing_shuts_the_front_end_out_too() {
        let remote = Remote::start(IpAddr::V4(Ipv4Addr::LOCALHOST)).unwrap();
        remote.close();
        assert_eq!(remote.next().await, None);
    }
}
