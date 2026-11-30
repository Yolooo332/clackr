//! The sound server's own protocol over its socket, as spoken by PulseAudio and
//! by PipeWire. No library is linked, so a static build can play too.

use super::{FADE, Feed, Shared};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ERROR: u32 = 0;
const REPLY: u32 = 2;
const CREATE_PLAYBACK_STREAM: u32 = 3;
const AUTH: u32 = 8;
const SET_CLIENT_NAME: u32 = 9;
const GET_PLAYBACK_LATENCY: u32 = 14;
const REQUEST: u32 = 61;
const PLAYBACK_STREAM_KILLED: u32 = 64;

/// Old enough to be short, new enough for every server in use.
const VERSION: u32 = 13;
const NONE: u32 = u32::MAX;
const FULL_VOLUME: u32 = 0x10000;
/// Bytes before every message.
const HEAD: usize = 20;
const MAX_MESSAGE: usize = 1 << 16;

/// A message made of tagged values.
struct Out(Vec<u8>);

impl Out {
    fn new(command: u32, tag: u32) -> Self {
        Self(vec![0; HEAD]).u32(command).u32(tag)
    }
    fn raw(mut self, b: &[u8]) -> Self {
        self.0.extend_from_slice(b);
        self
    }
    fn u32(self, v: u32) -> Self {
        self.raw(b"L").raw(&v.to_be_bytes())
    }
    fn flag(self, v: bool) -> Self {
        self.raw(if v { b"1" } else { b"0" })
    }
    fn str(self, s: &str) -> Self {
        self.raw(b"t").raw(s.as_bytes()).raw(&[0])
    }
    fn blob(self, b: &[u8]) -> Self {
        self.raw(b"x").raw(&(b.len() as u32).to_be_bytes()).raw(b)
    }
    fn props(mut self, list: &[(&str, &str)]) -> Self {
        self = self.raw(b"P");
        for (k, v) in list {
            let v = [v.as_bytes(), &[0]].concat();
            self = self.str(k).u32(v.len() as u32).blob(&v);
        }
        self.raw(b"N")
    }
    fn send(mut self, s: &mut UnixStream) -> io::Result<()> {
        let n = (self.0.len() - HEAD) as u32;
        header(&mut self.0, n, NONE);
        s.write_all(&self.0)
    }
}

fn header(b: &mut [u8], len: u32, channel: u32) {
    b[..4].copy_from_slice(&len.to_be_bytes());
    b[4..8].copy_from_slice(&channel.to_be_bytes());
    b[8..HEAD].fill(0);
}

/// Reads tagged values back.
struct In<'a>(&'a [u8]);

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn tag(&mut self, t: u8) -> Option<()> {
        (self.take(1)?[0] == t).then_some(())
    }
    fn u32(&mut self) -> Option<u32> {
        self.tag(b'L')?;
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self, tag: u8) -> Option<u64> {
        self.tag(tag)?;
        Some(u64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }
    fn flag(&mut self) -> Option<bool> {
        Some(self.take(1)?[0] == b'1')
    }
}

/// How far the sound that is heard now has got, if it plays.
fn latency(mut r: In, rate: u32) -> Option<Duration> {
    let sink = r.u64(b'U')?;
    r.u64(b'U')?;
    let playing = r.flag()?;
    r.u64(b'T')?;
    r.u64(b'T')?;
    r.u64(b'r')?;
    let read = r.u64(b'r')? as i64;
    let at = read.max(0) as f64 / (rate as f64 * 4.0) - sink as f64 / 1e6;
    (playing && at > 0.0).then(|| Duration::from_secs_f64(at))
}

fn socket() -> Result<UnixStream, String> {
    let env = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(s) = env("PULSE_SERVER") {
        paths.push(s.strip_prefix("unix:").unwrap_or(&s).into());
    }
    if let Some(d) = env("PULSE_RUNTIME_PATH") {
        paths.push(PathBuf::from(d).join("native"));
    }
    if let Some(d) = env("XDG_RUNTIME_DIR") {
        paths.push(PathBuf::from(d).join("pulse/native"));
    }
    paths.push(format!("/run/user/{}/pulse/native", rustix::process::getuid().as_raw()).into());
    paths.iter().find_map(|p| UnixStream::connect(p).ok()).ok_or("no sound server".into())
}

fn cookie() -> Vec<u8> {
    let env = |k| std::env::var_os(k).map(PathBuf::from);
    let home = |p| env("HOME").map(|h| h.join(p));
    [
        env("PULSE_COOKIE"),
        env("XDG_CONFIG_HOME").map(|d| d.join("pulse/cookie")),
        home(".config/pulse/cookie"),
        home(".pulse-cookie"),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| std::fs::read(p).ok().filter(|c| c.len() == 256))
    .unwrap_or_else(|| vec![0; 256])
}

/// A connection with whatever of the next message has come in.
struct Link {
    s: UnixStream,
    got: Vec<u8>,
}

impl Link {
    /// The next whole message, or `None` if it has not come yet.
    fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            if let Some(head) = self.got.first_chunk::<4>() {
                let n = u32::from_be_bytes(*head) as usize;
                if n > MAX_MESSAGE {
                    return Err(ErrorKind::InvalidData.into());
                }
                if self.got.len() >= n + HEAD {
                    let rest = self.got.split_off(n + HEAD);
                    let mut m = std::mem::replace(&mut self.got, rest);
                    let control = m[4..8] == NONE.to_be_bytes();
                    m.drain(..HEAD);
                    if control {
                        return Ok(Some(m));
                    }
                    continue;
                }
            }
            let mut b = [0; 4096];
            match self.s.read(&mut b) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.got.extend_from_slice(&b[..n]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Send and wait for the answer.
    fn ask(&mut self, m: Out, tag: u32) -> Result<Vec<u8>, String> {
        m.send(&mut self.s).map_err(|e| e.to_string())?;
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            let Some(m) = self.next().map_err(|e| e.to_string())? else { continue };
            let mut r = In(&m);
            match (r.u32(), r.u32()) {
                (Some(REPLY), Some(t)) if t == tag => return Ok(r.0.to_vec()),
                (Some(ERROR), Some(t)) if t == tag => {
                    return Err(format!("the sound server said no ({})", r.u32().unwrap_or(0)));
                }
                _ => {}
            }
        }
        Err("the sound server does not answer".into())
    }
}

pub fn play(mut feed: Feed, shared: &Shared) -> Result<(), String> {
    let s = socket()?;
    let text = |e: io::Error| format!("sound stopped: {e}");
    s.set_read_timeout(Some(Duration::from_millis(20))).map_err(text)?;
    s.set_write_timeout(Some(Duration::from_secs(2))).map_err(text)?;
    let mut link = Link { s, got: Vec::new() };
    link.ask(Out::new(AUTH, 0).u32(VERSION).blob(&cookie()), 0)?;
    let name = [("application.name", "clackr")];
    link.ask(Out::new(SET_CLIENT_NAME, 1).props(&name), 1)?;

    let rate = feed.rate();
    let bytes = |ms: u32| rate / 1000 * ms * 4;
    let mut m = Out::new(CREATE_PLAYBACK_STREAM, 2)
        .raw(&[b'a', 3, 2]) // signed 16 bit little endian, stereo
        .raw(&rate.to_be_bytes())
        .raw(&[b'm', 2, 1, 2]) // left, right
        .u32(NONE) // any sink
        .raw(b"N")
        .u32(bytes(400))
        .flag(false)
        .u32(bytes(80)) // how much is kept ready
        .u32(bytes(40)) // before it starts
        .u32(bytes(20)) // least it asks for
        .u32(0)
        .raw(&[b'v', 2])
        .raw(&FULL_VOLUME.to_be_bytes())
        .raw(&FULL_VOLUME.to_be_bytes());
    // No remapping, fixing, moving, muting or such; but the latency asked for.
    for _ in 0..8 {
        m = m.flag(false);
    }
    let m = m.flag(true).props(&[("media.name", "cadence"), ("media.role", "game")]);
    let reply = link.ask(m, 2)?;
    let mut r = In(&reply);
    let (channel, _, mut wanted) =
        (|| Some((r.u32()?, r.u32()?, r.u32()?)))().ok_or("the sound server gave an odd answer")?;

    let mut pcm = Vec::new();
    let mut packet = Vec::new();
    let (mut tag, mut asked) = (3, Instant::now());
    let mut until = None;
    loop {
        // Whole frames only.
        let n = wanted.min(bytes(400)) as usize / 4 * 2;
        if n > 0 {
            pcm.resize(n, 0);
            feed.fill(&mut pcm);
            packet.clear();
            packet.resize(HEAD, 0);
            header(&mut packet, n as u32 * 2, channel);
            packet.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
            link.s.write_all(&packet).map_err(text)?;
            wanted = 0;
        }
        if shared.stopping() && Instant::now() > *until.get_or_insert(Instant::now() + FADE * 2) {
            return Ok(());
        }
        if asked.elapsed() > Duration::from_millis(60) {
            asked = Instant::now();
            tag += 1;
            let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            Out::new(GET_PLAYBACK_LATENCY, tag)
                .u32(channel)
                .raw(b"T")
                .raw(&(t.as_secs() as u32).to_be_bytes())
                .raw(&t.subsec_micros().to_be_bytes())
                .send(&mut link.s)
                .map_err(text)?;
        }
        while let Some(m) = link.next().map_err(text)? {
            let mut r = In(&m);
            match (r.u32(), r.u32()) {
                (Some(REQUEST), _) => {
                    if r.u32() == Some(channel) {
                        wanted = wanted.saturating_add(r.u32().unwrap_or(0));
                    }
                    break;
                }
                (Some(REPLY), Some(t)) if t == tag => {
                    // Half the round trip ago.
                    let at = asked + asked.elapsed() / 2;
                    if let Some(pos) = latency(r, rate) {
                        shared.heard(at, pos);
                    }
                }
                (Some(PLAYBACK_STREAM_KILLED), _) => return Err("sound was cut off".into()),
                _ => {}
            }
        }
    }
}
