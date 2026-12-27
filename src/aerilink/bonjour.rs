//! Computers with Aeri Link on this network, as the system finds them. An iPhone app may not
//! send multicast itself without a permission Apple gives out one by one, so it's the system's
//! own Bonjour that looks (`dns_sd.h`, part of every Apple system's C library). Its first use
//! has iOS ask whether the app may reach the local network.

use super::dial::Near;

/// What a look at the network says.
pub enum Heard {
    /// All there are now.
    Here(Vec<Near>),
    /// The system doesn't let this app look (Settings › Privacy & Security › Local Network).
    Denied,
}

#[cfg(target_vendor = "apple")]
pub use apple::Browse;

#[cfg(not(target_vendor = "apple"))]
pub struct Browse;

#[cfg(not(target_vendor = "apple"))]
impl Browse {
    pub fn start(_heard: impl Fn(Heard) + Send + 'static) -> Self {
        Self
    }
}

/// What a computer's advert says of it: its id and addresses. `None`: it's no computer this
/// version can connect to.
pub(super) fn near(name: &str, port: u16, txt: &[u8]) -> Option<Near> {
    let mut fields = std::collections::HashMap::new();
    let mut rest = txt;
    while let Some((len, after)) = rest.split_first() {
        let (field, after) = after.split_at_checked(usize::from(*len))?;
        if let Some((key, value)) = std::str::from_utf8(field).ok().and_then(|f| f.split_once('=')) {
            fields.entry(key).or_insert(value);
        }
        rest = after;
    }
    if fields.get("v") != Some(&"1") {
        return None;
    }
    let id = fields.get("id").filter(|id| super::valid_id(id))?;
    let ips = fields.get("a").into_iter().flat_map(|a| a.split(',')).filter_map(|a| a.parse::<std::net::Ipv4Addr>().ok());
    let at: Vec<_> = ips.map(std::net::IpAddr::V4).filter(|ip| crate::sources::nearby(*ip)).take(super::ADDRESSES).map(|ip| (ip, port).into()).collect();
    let name = super::shown_name(name);
    (port > 0 && !at.is_empty()).then(|| Near { id: (*id).to_owned(), name: if name.is_empty() { "Computer".to_owned() } else { name }, at })
}

#[cfg(target_vendor = "apple")]
mod apple {
    use std::collections::BTreeMap;
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::ptr::null_mut;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{Heard, Near, near};

    type Ref = *mut c_void;
    type OnBrowse = extern "C" fn(Ref, u32, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);
    type OnResolve = extern "C" fn(Ref, u32, u32, i32, *const c_char, *const c_char, u16, u16, *const u8, *mut c_void);

    unsafe extern "C" {
        fn DNSServiceBrowse(out: *mut Ref, flags: u32, interface: u32, kind: *const c_char, domain: *const c_char, on: OnBrowse, context: *mut c_void) -> i32;
        fn DNSServiceResolve(out: *mut Ref, flags: u32, interface: u32, name: *const c_char, kind: *const c_char, domain: *const c_char, on: OnResolve, context: *mut c_void) -> i32;
        fn DNSServiceRefSockFD(service: Ref) -> c_int;
        fn DNSServiceProcessResult(service: Ref) -> i32;
        fn DNSServiceRefDeallocate(service: Ref);
    }

    const ADD: u32 = 0x2;
    const POLICY_DENIED: i32 = -65570;
    const NO_AUTH: i32 = -65555;
    /// How long until it's noticed that nobody looks any more.
    const LOOK: c_int = 250;

    /// A name on an interface: one computer has several.
    type Place = (String, u32);

    /// One computer being asked where it is, for as long as it's there.
    struct Resolve {
        service: Ref,
        /// What its callback gets: kept where it is until the service is gone.
        context: Box<Asked>,
    }

    struct Asked {
        name: String,
        said: Option<Near>,
        news: bool,
    }

    impl Drop for Resolve {
        fn drop(&mut self) {
            // SAFETY: made by DNSServiceResolve, and given back once, before its context.
            unsafe { DNSServiceRefDeallocate(self.service) }
        }
    }

    #[derive(Default)]
    struct Looking {
        found: BTreeMap<Place, Resolve>,
        news: bool,
        denied: bool,
    }

    /// Looks until it's dropped.
    pub struct Browse(Arc<AtomicBool>);

    impl Browse {
        pub fn start(heard: impl Fn(Heard) + Send + 'static) -> Self {
            let stop = Arc::<AtomicBool>::default();
            let theirs = stop.clone();
            let spawned = std::thread::Builder::new().name("link-look".into()).spawn(move || look(&theirs, &heard));
            if let Err(e) = spawned {
                log::warn!("link: {e}");
            }
            Self(stop)
        }
    }

    impl Drop for Browse {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    fn denied(error: i32) -> bool {
        matches!(error, POLICY_DENIED | NO_AUTH)
    }

    fn look(stop: &AtomicBool, heard: &dyn Fn(Heard)) {
        let mut looking = Looking::default();
        let mut browse: Ref = null_mut();
        // SAFETY: the strings live forever, and `looking` until after the service is given back.
        // It's only touched by the callback inside DNSServiceProcessResult, on this thread,
        // while no reference to it is held here.
        let state = &raw mut looking;
        let error = unsafe { DNSServiceBrowse(&mut browse, 0, 0, c"_aeri._tcp".as_ptr(), std::ptr::null(), on_browse, state.cast()) };
        if error != 0 {
            log::info!("link: can't look for computers ({error})");
            if denied(error) {
                heard(Heard::Denied);
            }
            return;
        }
        while !stop.load(Ordering::Relaxed) {
            // SAFETY: as above: nothing runs a callback until DNSServiceProcessResult below.
            let services: Vec<Ref> = std::iter::once(browse).chain(unsafe { &*state }.found.values().map(|r| r.service)).collect();
            // SAFETY: each is a service that's still held.
            let mut fds: Vec<libc::pollfd> = services.iter().map(|s| libc::pollfd { fd: unsafe { DNSServiceRefSockFD(*s) }, events: libc::POLLIN, revents: 0 }).collect();
            // SAFETY: it's given as many as there are.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, LOOK) } <= 0 {
                continue;
            }
            // One at a time: what the first says may be that another is gone.
            let Some(ready) = fds.iter().position(|f| f.revents != 0) else { continue };
            // SAFETY: the service is still held, and there's something to read.
            let error = unsafe { DNSServiceProcessResult(services[ready]) };
            // SAFETY: the callbacks are done.
            let looking = unsafe { &mut *state };
            if looking.denied || denied(error) {
                heard(Heard::Denied);
                break;
            }
            if error != 0 {
                // The system's own part of it ended. The next look starts anew.
                log::info!("link: the look for computers ended ({error})");
                break;
            }
            let mut news = std::mem::take(&mut looking.news);
            for r in looking.found.values_mut() {
                news |= std::mem::take(&mut r.context.news);
            }
            if news {
                heard(Heard::Here(all(looking.found.values().filter_map(|r| r.context.said.as_ref()))));
            }
        }
        looking.found.clear();
        // SAFETY: made above, and given back once.
        unsafe { DNSServiceRefDeallocate(browse) };
    }

    /// Each computer once, with every address it was heard to have.
    fn all<'a>(said: impl Iterator<Item = &'a Near>) -> Vec<Near> {
        let mut out: Vec<Near> = Vec::new();
        for n in said {
            match out.iter_mut().find(|o| o.id == n.id) {
                Some(o) => {
                    let new: Vec<_> = n.at.iter().filter(|a| !o.at.contains(a)).copied().collect();
                    o.at.extend(new);
                }
                None => out.push(n.clone()),
            }
        }
        out
    }

    extern "C" fn on_browse(_: Ref, flags: u32, interface: u32, error: i32, name: *const c_char, kind: *const c_char, domain: *const c_char, context: *mut c_void) {
        // SAFETY: it's the `Looking` given to DNSServiceBrowse, which nobody else has now.
        let looking = unsafe { &mut *context.cast::<Looking>() };
        if error != 0 {
            looking.denied |= denied(error);
            return;
        }
        // SAFETY: a C string for the length of this call.
        let shown = unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
        let place = (shown.clone(), interface);
        if flags & ADD == 0 {
            looking.news |= looking.found.remove(&place).is_some();
            return;
        }
        // Whoever fills the network with names doesn't fill this.
        if looking.found.len() >= 64 || looking.found.contains_key(&place) {
            return;
        }
        let mut context = Box::new(Asked { name: shown, said: None, news: false });
        let mut service: Ref = null_mut();
        // SAFETY: the strings are for this call; the context is kept, unmoved, with the service.
        let error = unsafe { DNSServiceResolve(&mut service, 0, interface, name, kind, domain, on_resolve, (&raw mut *context).cast()) };
        if error == 0 {
            looking.found.insert(place, Resolve { service, context });
        }
    }

    extern "C" fn on_resolve(_: Ref, _: u32, _: u32, error: i32, _: *const c_char, _: *const c_char, port: u16, len: u16, txt: *const u8, context: *mut c_void) {
        if error != 0 {
            return;
        }
        // SAFETY: the `Asked` kept with this service; and `len` bytes for the length of this call.
        let (asked, txt) = unsafe { (&mut *context.cast::<Asked>(), if len == 0 { &[][..] } else { std::slice::from_raw_parts(txt, len.into()) }) };
        asked.said = near(&asked.name, u16::from_be(port), txt);
        asked.news = true;
    }
}
