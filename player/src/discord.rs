//! Tells the local Discord client what plays. The window never waits for it.
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::discovery::now;
use crate::work;

#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    id: String,
    title: String,
    artist: String,
    start: i64,
    end: i64,
}

#[derive(Default)]
struct Shared {
    desired: Mutex<Option<Track>>,
    status: Mutex<&'static str>,
}

#[derive(Default)]
pub struct Discord {
    shared: Arc<Shared>,
    bell: Option<mpsc::Sender<()>>,
}

pub fn valid_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && !id.starts_with('0') && id.parse::<u64>().is_ok() && !id.starts_with('+')
}

impl Discord {
    pub fn status(&self) -> &'static str {
        *self.shared.status.lock().unwrap()
    }

    /// `None` clears the profile.
    pub fn update(&mut self, id: &str, track: Option<(&str, &str)>, position_ms: i64, length_ms: i64) {
        let next = track.filter(|t| valid_id(id) && !t.0.trim().is_empty()).map(|(title, artist)| {
            let start = now() as i64 - position_ms.max(0) / 1000;
            Track { id: id.into(), title: title.into(), artist: artist.into(), start, end: if length_ms > 0 { start + length_ms / 1000 } else { 0 } }
        });
        {
            let mut desired = self.shared.desired.lock().unwrap();
            let same = match (&*desired, &next) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    (&a.id, &a.title, &a.artist) == (&b.id, &b.title, &b.artist) && (a.start - b.start).abs() <= 2 && (a.end - a.start - (b.end - b.start)).abs() <= 2
                }
                _ => false,
            };
            if same {
                return;
            }
            *desired = next.clone();
        }
        if self.bell.as_ref().is_some_and(|b| b.send(()).is_ok()) || next.is_none() {
            return;
        }
        let (bell, rings) = mpsc::channel();
        self.bell = Some(bell);
        let shared = self.shared.clone();
        work::thread("discord", move || run(&shared, &rings));
    }
}

fn run(shared: &Shared, rings: &mpsc::Receiver<()>) {
    let say = |text| *shared.status.lock().unwrap() = text;
    loop {
        let track = shared.desired.lock().unwrap().clone();
        let wait = if let Some(track) = track {
            match connect().and_then(|pipe| session(pipe, &track.id, shared, rings)) {
                Ok(()) => continue,
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe && e.get_ref().is_some_and(|e| e.to_string() == "quit") => return,
                Err(e) => say(if e.kind() == io::ErrorKind::InvalidData { "Sprawdź Application ID" } else { "Oczekiwanie na Discord" }),
            }
            Duration::from_secs(6)
        } else {
            say("Włącz odtwarzanie");
            Duration::from_secs(3600)
        };
        if rings.recv_timeout(wait) == Err(RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

/// Messages come on their own thread, because the pipe has no way to wait with a limit.
fn session(mut pipe: Pipe, id: &str, shared: &Shared, rings: &mpsc::Receiver<()>) -> io::Result<()> {
    let say = |text| *shared.status.lock().unwrap() = text;
    say("Łączenie…");
    send(&mut pipe, 0, &json!({"v": 1, "client_id": id}))?;
    let mut ear = pipe.try_clone()?;
    let (tell, heard) = mpsc::channel();
    work::thread("discord-in", move || {
        while let Ok(message) = receive(&mut ear) {
            if tell.send(message).is_err() {
                break;
            }
        }
    });
    let mut ready = false;
    let mut deadline = Some(Instant::now() + Duration::from_secs(5));
    let mut pending = String::new();
    let mut sent: Option<Track> = None;
    let mut next_send = Instant::now();
    let mut count = 0;
    loop {
        let track = shared.desired.lock().unwrap().clone();
        let Some(track) = track.filter(|t| t.id == id) else {
            if sent.is_some() {
                publish(&mut pipe, None, "bye")?;
                // Closing at once could lose the last message.
                let _ = heard.recv_timeout(Duration::from_millis(300));
            }
            say("Włącz odtwarzanie");
            return Ok(());
        };
        if deadline.is_some_and(|d| Instant::now() > d) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if ready && pending.is_empty() && sent.as_ref() != Some(&track) && Instant::now() >= next_send {
            count += 1;
            pending = format!("lunora{count}");
            publish(&mut pipe, Some(&track), &pending)?;
            sent = Some(track);
            next_send = Instant::now() + Duration::from_secs(1);
            deadline = Some(Instant::now() + Duration::from_secs(5));
        }
        match heard.recv_timeout(Duration::from_millis(if pending.is_empty() && ready { 1000 } else { 200 })) {
            Ok((3, body)) => frame(&mut pipe, 4, &body)?,
            Ok((2, _)) => return Err(io::ErrorKind::InvalidData.into()),
            Ok((1, body)) => {
                let message: Value = serde_json::from_slice(&body).unwrap_or_default();
                match message["evt"].as_str() {
                    Some("ERROR") => return Err(io::ErrorKind::InvalidData.into()),
                    Some("READY") => (ready, deadline) = (true, None),
                    _ => {}
                }
                if !pending.is_empty() && message["nonce"] == pending.as_str() {
                    say("Połączono");
                    pending.clear();
                    deadline = None;
                }
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::UnexpectedEof.into()),
        }
        loop {
            match rings.try_recv() {
                Ok(()) => {}
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = publish(&mut pipe, None, "bye");
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "quit"));
                }
            }
        }
    }
}

fn frame(pipe: &mut impl Write, op: u32, body: &[u8]) -> io::Result<()> {
    let mut data = op.to_le_bytes().to_vec();
    data.extend((body.len() as u32).to_le_bytes());
    data.extend(body);
    pipe.write_all(&data)
}

fn send(pipe: &mut impl Write, op: u32, body: &Value) -> io::Result<()> {
    frame(pipe, op, body.to_string().as_bytes())
}

fn receive(pipe: &mut impl Read) -> io::Result<(u32, Vec<u8>)> {
    let mut header = [0; 8];
    pipe.read_exact(&mut header)?;
    let [op, size] = [0, 4].map(|i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()));
    if size > 1 << 20 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; size as usize];
    pipe.read_exact(&mut body)?;
    Ok((op, body))
}

fn activity(track: &Track) -> Value {
    let clip = |text: &str| text.trim().chars().take(100).collect::<String>();
    let mut times = json!({"start": track.start});
    if track.end > track.start {
        times["end"] = track.end.into();
    }
    // Type 2 is "listening".
    let mut activity = json!({"type": 2, "details": clip(&track.title), "timestamps": times});
    if !track.artist.trim().is_empty() {
        activity["state"] = clip(&track.artist).into();
    }
    activity
}

fn publish(pipe: &mut impl Write, track: Option<&Track>, nonce: &str) -> io::Result<()> {
    let activity = track.map(activity);
    send(pipe, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": activity}, "nonce": nonce}))
}

#[cfg(windows)]
type Pipe = std::fs::File;
#[cfg(not(windows))]
type Pipe = std::os::unix::net::UnixStream;

#[cfg(windows)]
fn connect() -> io::Result<Pipe> {
    use std::os::windows::fs::OpenOptionsExt;
    let open = |i| {
        // The other side may not act in our name.
        const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
        std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_SQOS_PRESENT).open(format!(r"\\.\pipe\discord-ipc-{i}"))
    };
    (0..10).find_map(|i| open(i).ok()).ok_or_else(|| io::ErrorKind::NotFound.into())
}

#[cfg(not(windows))]
fn connect() -> io::Result<Pipe> {
    let roots = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(std::env::var_os).chain(["/tmp".into()]);
    for root in roots {
        for place in ["", "app/com.discordapp.Discord", "app/dev.vencord.Vesktop", "snap.discord"] {
            for i in 0..10 {
                if let Ok(pipe) = Pipe::connect(std::path::Path::new(&root).join(place).join(format!("discord-ipc-{i}"))) {
                    return Ok(pipe);
                }
            }
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn profile_is_set_and_cleared() {
        let dir = std::env::temp_dir().join(format!("lunora-discord-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let server = std::os::unix::net::UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &dir) };
        let mut discord = Discord::default();
        let id = "123456789012345678";
        discord.update(id, Some(("Tytuł", "Kto")), 5000, 65000);
        let (mut pipe, _) = server.accept().unwrap();
        let (op, hello) = receive(&mut pipe).unwrap();
        assert_eq!((op, serde_json::from_slice::<Value>(&hello).unwrap()["client_id"].as_str()), (0, Some(id)));
        send(&mut pipe, 1, &json!({"evt": "READY"})).unwrap();
        let set: Value = serde_json::from_slice(&receive(&mut pipe).unwrap().1).unwrap();
        let shown = &set["args"]["activity"];
        assert_eq!((shown["details"].as_str(), shown["state"].as_str(), shown["type"].as_i64()), (Some("Tytuł"), Some("Kto"), Some(2)));
        assert_eq!(shown["timestamps"]["end"].as_i64().unwrap() - shown["timestamps"]["start"].as_i64().unwrap(), 65);
        send(&mut pipe, 1, &json!({"nonce": set["nonce"]})).unwrap();
        for _ in 0..40 {
            if discord.status() == "Połączono" {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(discord.status(), "Połączono");
        discord.update(id, None, 0, 0);
        let clear: Value = serde_json::from_slice(&receive(&mut pipe).unwrap().1).unwrap();
        assert!(clear["args"]["activity"].is_null());
        assert!(valid_id(id) && !valid_id("12345") && !valid_id("+2345678901234567") && !valid_id("0123456789012345678"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
