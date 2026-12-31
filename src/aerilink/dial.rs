//! The phone's end of Aeri Link, which the iPhone app has: it finds the computers, types the
//! code that one shows, and keeps a line to each it's paired with. Once a line is up, both ends
//! say and ask the same things, so all from there on is `talk`'s, as on a computer.
//!
//! Nothing listens here. In the pairing the phone has the server's place in SRP: it's the one
//! that knows the code from being typed in, and it proves nothing before the computer has.

use std::net::SocketAddr;

use tokio::sync::Notify;
use tokio::task::JoinSet;

use super::bonjour::{Browse, Heard};
use super::*;

/// How long an address may take to answer, and how long after one the next is tried.
const CONNECT: Duration = Duration::from_secs(5);
const NEXT: Duration = Duration::from_millis(250);
/// How long after nothing answered a pairing is tried once more.
const AGAIN: Duration = Duration::from_secs(1);
/// How long a computer that isn't where it was is looked for.
const FIND: Duration = Duration::from_secs(5);
/// How long until the next try, after the first, the second and so on.
const WAITS: [u64; 6] = [1, 2, 5, 15, 30, 60];
/// A line that was up this long was a good one: the waits start over.
const STEADY: Duration = Duration::from_secs(10);

/// A computer on this network that a phone can pair with.
#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    pub id: String,
    pub name: String,
    pub at: Vec<SocketAddr>,
}

/// Why there's no connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fail {
    /// Nothing answers there: off, on another network, or kept from it by a firewall.
    Unreachable,
    /// The computer doesn't know this phone (any more).
    Unpaired,
    /// It shows no code.
    NoCode,
    /// Its code was tried too often.
    Tries,
    WrongCode,
    /// It has too many connections.
    Busy,
    /// What answers isn't the computer it should be, or not Aeri.
    NotAeri,
    /// It answered, and then the connection was gone.
    Lost,
    /// The pairing couldn't be saved here.
    NotSaved,
}

impl From<End> for Fail {
    fn from(end: End) -> Self {
        match end {
            End::NotAeri | End::Garbled | End::Unsealed => Fail::NotAeri,
            _ => Fail::Lost,
        }
    }
}

/// How the pairing under way goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pairing {
    #[default]
    None,
    Trying,
    Failed(Fail),
}

struct Wanted {
    /// The computer found, if it was picked from the list: where it is may have changed since.
    id: Option<String>,
    at: Vec<SocketAddr>,
    code: String,
}

/// What only a phone has of `Shared`.
#[derive(Default)]
pub(super) struct Dials {
    /// Computers were paired or forgotten.
    changed: Notify,
    /// The lines that wait for their next try don't wait any longer.
    now: Notify,
    near: Mutex<Vec<Near>>,
    denied: std::sync::atomic::AtomicBool,
    /// How many want the computers on this network looked for.
    looking: watch::Sender<usize>,
    pairing: Mutex<Pairing>,
    wanted: Mutex<Option<Wanted>>,
    pair: Notify,
    /// Why each computer that isn't connected isn't.
    trouble: Mutex<HashMap<String, Fail>>,
}

impl Dials {
    /// The list of the paired ones is another.
    pub(super) fn listed_anew(&self) {
        self.changed.notify_one();
        self.now.notify_waiters();
    }

    fn look(&self) -> Looking<'_> {
        self.looking.send_modify(|n| *n += 1);
        Looking(self)
    }
}

struct Looking<'a>(&'a Dials);

impl Drop for Looking<'_> {
    fn drop(&mut self) {
        self.0.looking.send_modify(|n| *n = n.saturating_sub(1));
    }
}

/// An address as it's typed: `192.168.1.20`, or with a port. `None`: it's none on this network.
pub fn typed(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    let at = text.parse::<SocketAddr>().ok().or_else(|| Some((text.parse::<IpAddr>().ok()?, PORT).into()))?;
    (crate::sources::nearby(at.ip()) && at.port() > 0).then_some(at)
}

impl Link {
    fn dials(&self) -> Option<&Dials> {
        self.shared().map(|s| &s.dials)
    }

    /// Look for the computers on this network, or stop to.
    pub fn look(&self, on: bool) {
        let Some(d) = self.dials() else { return };
        // The app counts as one, however often it says so.
        d.looking.send_if_modified(|n| {
            let (rest, was) = (*n & !APP, *n & APP != 0);
            *n = if on { rest | APP } else { rest };
            was != on
        });
    }

    /// The ones there are, and whether the system lets this app look at all.
    pub fn near(&self) -> (Vec<Near>, bool) {
        self.dials().map(|d| (lock(&d.near).clone(), d.denied.load(Ordering::Relaxed))).unwrap_or_default()
    }

    /// Pair with the computer at `at` (or the one found as `id`), which shows `code`.
    pub fn pair(&self, id: Option<String>, at: Vec<SocketAddr>, code: String) {
        let Some(d) = self.dials() else { return };
        *lock(&d.pairing) = Pairing::Trying;
        *lock(&d.wanted) = Some(Wanted { id, at, code });
        d.pair.notify_one();
    }

    pub fn pairing(&self) -> Pairing {
        self.dials().map(|d| *lock(&d.pairing)).unwrap_or_default()
    }

    /// Whatever became of the last pairing was seen.
    pub fn pairing_seen(&self) {
        if let Some(d) = self.dials() {
            let mut p = lock(&d.pairing);
            if matches!(*p, Pairing::Failed(_)) {
                *p = Pairing::None;
            }
        }
    }

    /// Try the computers that aren't connected now: the app is back, or somebody looks for them.
    pub fn dial_now(&self) {
        if let Some(d) = self.dials() {
            d.now.notify_waiters();
        }
    }

    /// Whether the computer `id` said it doesn't know this phone.
    pub fn turned_down(&self, id: &str) -> bool {
        self.dials().is_some_and(|d| lock(&d.trouble).get(id) == Some(&Fail::Unpaired))
    }
}

/// The app's part in `Dials::looking`.
const APP: usize = 1 << 16;

pub(super) async fn run(shared: &Arc<Shared>) {
    log::info!("link: this phone looks for its computers");
    tokio::join!(lines(shared), pairings(shared), search(&shared.dials, &shared.wake));
}

/// A line for each computer that's paired.
async fn lines(shared: &Arc<Shared>) {
    let mut up: HashMap<String, String> = HashMap::new();
    let mut lines = JoinSet::new();
    loop {
        let paired: Vec<(String, String)> = lock(&shared.phones).iter().map(|p| (p.id.clone(), p.key.clone())).collect();
        for (id, key) in paired {
            // One with a key from before ends by itself.
            if up.get(&id) != Some(&key) {
                up.insert(id.clone(), key.clone());
                lines.spawn(line(shared.clone(), id, key));
            }
        }
        tokio::select! {
            () = shared.dials.changed.notified() => {}
            Some(ended) = lines.join_next() => {
                if let Ok((id, key)) = ended && up.get(&id) == Some(&key) {
                    up.remove(&id);
                }
            }
        }
    }
}

/// Keeps a connection to the computer `id`, for as long as it's paired by `key`.
async fn line(shared: Arc<Shared>, id: String, key: String) -> (String, String) {
    let paired = || lock(&shared.phones).iter().any(|p| p.id == id && p.key == key);
    let mut tries = 0;
    while paired() {
        let since = Instant::now();
        // Looking costs more than a try, so not each time.
        let unpaired = match reach(&shared, &id, tries < 2 || tries % 5 == 0).await {
            Ok(link) => {
                lock(&shared.dials.trouble).remove(&id);
                let _ = talk(link, &shared).await;
                if since.elapsed() >= STEADY {
                    tries = 0;
                }
                false
            }
            Err(why) => {
                if lock(&shared.dials.trouble).insert(id.clone(), why) != Some(why) {
                    log::info!("link: computer {id} isn't reached: {why:?}");
                }
                (shared.wake)();
                why == Fail::Unpaired
            }
        };
        if !paired() {
            break;
        }
        // One that doesn't know this phone will say so again.
        let wait = if unpaired { 3600 } else { WAITS[tries.min(WAITS.len() - 1)] };
        tries += 1;
        tokio::select! {
            () = sleep(Duration::from_secs(wait)) => {}
            () = shared.dials.now.notified() => tries = 0,
        }
    }
    lock(&shared.dials.trouble).remove(&id);
    (id, key)
}

/// The computer `id`, where it last was, or else where it says it is now.
async fn reach(shared: &Arc<Shared>, id: &str, look: bool) -> Result<Proven, Fail> {
    let last = lock(&shared.phones).iter().find(|p| p.id == id).map(|p| p.at.clone()).ok_or(Fail::Unpaired)?;
    let first = match open_at(shared, id, &last).await {
        Ok(link) => return Ok(link),
        Err(why) => why,
    };
    if !look {
        return Err(first);
    }
    let _looking = shared.dials.look();
    let until = Instant::now() + FIND;
    while Instant::now() < until {
        let at = lock(&shared.dials.near).iter().find(|n| n.id == id).map(|n| n.at.clone());
        if let Some(at) = at.filter(|at| at.iter().any(|a| !last.contains(a))) {
            return open_at(shared, id, &at).await;
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(first)
}

/// Connects to the computer `id` at one of `at`, which is noted, the one that worked first.
async fn open_at(shared: &Arc<Shared>, id: &str, at: &[SocketAddr]) -> Result<Proven, Fail> {
    let (stream, worked) = race(at).await?;
    let link = timeout(HANDSHAKE, open_to(stream, shared, id)).await.map_err(|_| Fail::Lost)??;
    if let Some(p) = lock(&shared.phones).iter_mut().find(|p| p.id == id) {
        p.at = in_front(worked, at);
    }
    Ok(link)
}

fn in_front(first: SocketAddr, at: &[SocketAddr]) -> Vec<SocketAddr> {
    std::iter::once(first).chain(at.iter().copied().filter(|a| *a != first)).take(ADDRESSES).collect()
}

/// Tries each address a moment after the one before, without waiting for that to fail. The
/// first that greets as Aeri does has it; else the one that came furthest says why not.
async fn race(at: &[SocketAddr]) -> Result<(TcpStream, SocketAddr), Fail> {
    let mut tries = JoinSet::new();
    for (i, a) in at.iter().copied().enumerate() {
        tries.spawn(async move {
            sleep(NEXT * i as u32).await;
            greet(a).await.map(|stream| (stream, a))
        });
    }
    let mut why = Fail::Unreachable;
    while let Some(tried) = tries.join_next().await {
        match tried {
            Ok(Ok(won)) => return Ok(won),
            Ok(Err(e)) if e != Fail::Unreachable => why = e,
            _ => {}
        }
    }
    Err(why)
}

async fn greet(at: SocketAddr) -> Result<TcpStream, Fail> {
    let connected = timeout(CONNECT, TcpStream::connect(at)).await;
    let mut stream = connected.ok().and_then(Result::ok).ok_or(Fail::Unreachable)?;
    let _ = stream.set_nodelay(true);
    let theirs = timeout(CONNECT, async {
        stream.write_all(&PREAMBLE).await?;
        let mut theirs = [0u8; PREAMBLE.len()];
        stream.read_exact(&mut theirs).await?;
        Ok::<_, std::io::Error>(theirs)
    });
    match theirs.await {
        Ok(Ok(PREAMBLE)) => Ok(stream),
        Ok(Ok(_)) => Err(Fail::NotAeri),
        _ => Err(Fail::Lost),
    }
}

/// The next message, a `t`. A `no` in its place says why there won't be one.
async fn expect(read: &mut OwnedReadHalf, t: &str) -> Result<Said, Fail> {
    let said = hear_plain(read).await?;
    match said.get("t").and_then(Value::as_str) {
        Some("no") => Err(match said.get("code").and_then(Value::as_str) {
            Some("unpaired") => Fail::Unpaired,
            Some("closed") => Fail::NoCode,
            Some("tries") => Fail::Tries,
            Some("busy") => Fail::Busy,
            _ => Fail::NotAeri,
        }),
        Some(got) if got == t => Ok(said),
        _ => Err(Fail::NotAeri),
    }
}

/// A session's start, as `open` has the computer's side of it.
async fn open_to(stream: TcpStream, shared: &Shared, id: &str) -> Result<Proven, Fail> {
    let (mut read, mut write) = stream.into_split();
    let known = shared.known(id).ok_or(Fail::Unpaired)?;
    let (mut r, n) = (random()?, random()?);
    let (ours, r) = compute(shared, move || {
        let ours = Start { n, e: half(&r) };
        (ours, std::mem::take(&mut r))
    })
    .await?;
    say_plain(&mut write, json!({ "t": "open", "v": 1, "id": shared.id, "n": BASE64.encode(&ours.n), "e": BASE64.encode(&ours.e) })).await?;
    let said = expect(&mut read, "open").await?;
    same_version(&said)?;
    if phone_id(&said)? != id {
        return Err(Fail::NotAeri);
    }
    let theirs = Start { n: bytes(&said, "n", 32..=32)?, e: bytes(&said, "e", 384..=384)? };
    let (mut key, mut r) = (known.key.clone(), r);
    let keys = compute(shared, move || {
        let keys = meet(&r, &theirs.e).map(|mut dh| {
            let keys = session_keys(&key, &dh, &ours, &theirs);
            wipe(&mut dh);
            keys
        });
        wipe(&mut r);
        wipe(&mut key);
        keys
    })
    .await?;
    let (p2d, d2p) = keys.ok_or(Fail::NotAeri)?;
    let mouth = Mouth { write, cipher: Cipher::with(p2d, d2p), last: Instant::now() };
    let ear = Ear { read, cipher: Cipher::with(p2d, d2p), raw: Vec::new(), plain: Vec::new() };
    Ok(hellos(ear, mouth, id.to_owned(), known, "mobile", shared).await?)
}

/// The server's side of SRP, as `pair::srp_client` has the other: for the code that was typed.
pub(super) struct Server {
    salt: Vec<u8>,
    secret: Vec<u8>,
    v: BigUint,
    pub(super) b_pub: Vec<u8>,
}

/// What it comes to with a computer that has the same code.
pub(super) struct Proved {
    pub(super) m2: Vec<u8>,
    pub(super) key: Vec<u8>,
}

fn h(parts: &[&[u8]]) -> Vec<u8> {
    use sha2::{Digest, Sha512};
    Sha512::digest(parts.concat()).to_vec()
}

impl Server {
    pub(super) fn new(code: &str, salt: Vec<u8>, secret: Vec<u8>) -> Self {
        let (n, g) = pair::group();
        let x = BigUint::from_bytes_be(&h(&[&salt, &h(&[USER, b":", code.as_bytes()])]));
        let v = g.modpow(&x, n);
        let k = BigUint::from_bytes_be(&h(&[&n.to_bytes_be(), &pair::pad(g, 384)]));
        let b_pub = ((k * &v + g.modpow(&BigUint::from_bytes_be(&secret), n)) % n).to_bytes_be();
        Self { salt, secret, v, b_pub }
    }

    /// `None`: the computer shows another code than the one typed.
    pub(super) fn prove(mut self, a_pub: &[u8], m1: &[u8]) -> Option<Proved> {
        let (n, g) = pair::group();
        let a = BigUint::from_bytes_be(a_pub);
        // One that would make it come to the same whatever the code is.
        if &a % n == BigUint::ZERO {
            return None;
        }
        let u = BigUint::from_bytes_be(&h(&[&pair::pad(&a, 384), &pair::pad(&BigUint::from_bytes_be(&self.b_pub), 384)]));
        let key = h(&[&(a * self.v.modpow(&u, n)).modpow(&BigUint::from_bytes_be(&self.secret), n).to_bytes_be()]);
        wipe(&mut self.secret);
        let xored: Vec<u8> = h(&[&n.to_bytes_be()]).iter().zip(h(&[&g.to_bytes_be()])).map(|(a, b)| a ^ b).collect();
        let ours = h(&[&xored, &h(&[USER]), &self.salt, a_pub, &self.b_pub, &key]);
        same(&ours, m1).then(|| Proved { m2: h(&[a_pub, m1, &key]), key })
    }
}

/// Pairs with the computers it's asked to, one after the other.
async fn pairings(shared: &Arc<Shared>) {
    loop {
        shared.dials.pair.notified().await;
        let Some(wanted) = lock(&shared.dials.wanted).take() else { continue };
        let how = match pair_twice(shared, &wanted).await {
            Ok(name) => {
                shared.emit(Event::Paired { name });
                Pairing::None
            }
            Err(why) => {
                log::info!("link: not paired: {why:?}");
                Pairing::Failed(why)
            }
        };
        *lock(&shared.dials.pairing) = how;
        (shared.wake)();
    }
}

/// When nothing answers it's tried once more: no word got to the computer, so that's still the
/// same try with the code. (The first may only have had iOS ask about the local network.)
async fn pair_twice(shared: &Shared, wanted: &Wanted) -> Result<String, Fail> {
    let at = || {
        let found = wanted.id.as_ref().and_then(|id| lock(&shared.dials.near).iter().find(|n| n.id == *id).map(|n| n.at.clone()));
        found.unwrap_or_else(|| wanted.at.clone())
    };
    match pair_at(shared, wanted, &at()).await {
        Err(Fail::Unreachable) => {}
        done => return done,
    }
    sleep(AGAIN).await;
    pair_at(shared, wanted, &at()).await
}

async fn pair_at(shared: &Shared, wanted: &Wanted, at: &[SocketAddr]) -> Result<String, Fail> {
    let (code, mut salt, secret) = (wanted.code.clone(), random()?, random()?);
    salt.truncate(16);
    // Before connecting: that's when the computer starts to wait.
    let server = compute(shared, move || Server::new(&code, salt, secret)).await?;
    let (stream, worked) = race(at).await?;
    timeout(HANDSHAKE, pair_on(stream, shared, wanted, server, in_front(worked, at))).await.map_err(|_| Fail::Lost)?
}

async fn pair_on(stream: TcpStream, shared: &Shared, wanted: &Wanted, server: Server, at: Vec<SocketAddr>) -> Result<String, Fail> {
    let (mut read, mut write) = stream.into_split();
    say_plain(&mut write, json!({ "t": "pair", "v": 1, "id": shared.id, "name": shared.name, "salt": BASE64.encode(&server.salt), "B": BASE64.encode(&server.b_pub) })).await?;
    let said = expect(&mut read, "pair").await?;
    same_version(&said)?;
    let (id, name) = (phone_id(&said)?, their_name(&said, "Computer"));
    if wanted.id.as_ref().is_some_and(|w| *w != id) {
        return Err(Fail::NotAeri);
    }
    let (a_pub, m1) = (bytes(&said, "A", 1..=384)?, bytes(&said, "M1", 64..=64)?);
    let mut proved = compute(shared, move || server.prove(&a_pub, &m1)).await?.ok_or(Fail::WrongCode)?;
    say_plain(&mut write, json!({ "t": "pair", "M2": BASE64.encode(&proved.m2) })).await?;
    // Only once the computer says it kept this phone is it a pairing.
    if expect(&mut read, "pair").await?.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(Fail::NotAeri);
    }
    let mut key = pair_key(&proved.key, &shared.id, &id);
    wipe(&mut proved.key);
    let computer = Phone { id: id.clone(), name: name.clone(), key: BASE64.encode(key), added: crate::unix_ms(), last_seen: crate::unix_secs(), share_sources: false, sources_since: 0, share_plays: false, plays_since: 0, share_settings: false, at };
    wipe(&mut key);
    shared.add_phone(computer).map_err(|e| {
        log::warn!("link: computer {id} not saved: {e:#}");
        Fail::NotSaved
    })?;
    log::info!("link: paired with computer {id}");
    Ok(name)
}

/// Looks for the computers on this network while anyone wants to know of them.
async fn search(dials: &Dials, wake: &(dyn Fn() + Send + Sync)) {
    let mut wanted = dials.looking.subscribe();
    loop {
        let over = wanted.wait_for(|n| *n > 0).await.is_err();
        if over {
            return;
        }
        lock(&dials.near).clear();
        let (tx, mut heard) = mpsc::unbounded_channel();
        let browse = Browse::start(move |h| {
            let _ = tx.send(h);
        });
        loop {
            tokio::select! {
                got = heard.recv() => match got {
                    Some(Heard::Here(all)) => {
                        dials.denied.store(false, Ordering::Relaxed);
                        *lock(&dials.near) = all;
                        wake();
                    }
                    Some(Heard::Denied) => {
                        dials.denied.store(true, Ordering::Relaxed);
                        wake();
                    }
                    // It ended by itself: again in a while. It may have been allowed by then.
                    None => {
                        sleep(Duration::from_secs(3)).await;
                        break;
                    }
                },
                // Not held on to: it's a lock.
                () = async { drop(wanted.wait_for(|n| *n == 0).await) } => break,
            }
        }
        drop(browse);
    }
}
