//! Request authentication: the session token from `Authorization: Bearer` or
//! the `stl_session` cookie, resolved to a [`CurrentUser`]; role checks; and
//! login throttling.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use stl_core::storage::pool::Pool;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::accounts::{self, Role, User};
use crate::limits::{self, Limited};
use crate::{ApiError, AppState, Library};

/// The name of the session cookie.
pub const COOKIE: &str = "stl_session";

/// Failed sign-ins of a name from one address before the name is locked out
/// there for [`LOCKOUT_MS`]; from any address, before its checks are spaced out.
const MAX_FAILURES: u32 = 5;
/// How long failures count after the last one.
const LOCKOUT_MS: i64 = 15 * 60 * 1000;
/// The spacing of a name's checks once it has failed [`MAX_FAILURES`] times: it
/// doubles with each failure from this, up to [`MAX_SPACING_MS`].
const FIRST_SPACING_MS: i64 = 250;
const MAX_SPACING_MS: i64 = 4000;
/// The longest wait for a turn; beyond it an attempt is refused.
const MAX_WAIT_MS: i64 = 10_000;
/// How long a name skips the spacing at an address where it signed in.
const KNOWN_MS: i64 = 30 * 24 * 3600 * 1000;
/// The most names, or names with addresses, each table keeps: beyond it, the
/// oldest go.
const MAX_ENTRIES: usize = 100_000;
/// The password checks one address may have running at once, of the server's four.
const ADDRESS_CHECKS: usize = 2;
/// The most checks of one address under way (running or waiting); further ones are refused.
const ADDRESS_QUEUE: usize = 32;

/// The token a request carries, if any: `Authorization: Bearer` first, then the cookie.
pub fn request_token(headers: &HeaderMap) -> Option<String> {
    bearer_token(headers).or_else(|| {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|kv| kv.trim().split_once('='))
            .find(|(k, _)| *k == COOKIE)
            .map(|(_, v)| v.to_string())
    })
}

/// The token of an `Authorization: Bearer` header, never the cookie.
fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    v.strip_prefix("Bearer ").map(|t| t.trim().to_string())
}

/// `Set-Cookie` for a new session (`Secure` behind an HTTPS proxy).
pub fn session_cookie(token: &str, headers: &HeaderMap) -> HeaderValue {
    let secure = if forwarded_https(headers) { "; Secure" } else { "" };
    let v = format!("{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}{secure}", accounts::SESSION_IDLE_SECS);
    HeaderValue::from_str(&v).expect("token is hex")
}

/// A `Set-Cookie` value that removes the session cookie.
pub fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static("stl_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")
}

fn forwarded_https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

/// Whether the request names this machine's loopback interface as its host
/// (`localhost`, a `127.x.y.z` address or `[::1]`, any port), or names none (a
/// browser always does). A page whose DNS name its owner points at 127.0.0.1 (DNS
/// rebinding) reaches a server on this machine with its own name in `Host`.
pub fn loopback_host(headers: &HeaderMap, uri: &Uri) -> bool {
    let host = match headers.get(header::HOST) {
        Some(v) => v.to_str().unwrap_or(""),
        None => match uri.authority() {
            Some(a) => a.as_str(),
            None => return true,
        },
    };
    let Ok(authority) = host.trim().parse::<axum::http::uri::Authority>() else { return false };
    let name = authority.host();
    name.eq_ignore_ascii_case("localhost")
        || name.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether `given` is `secret`, in a time that does not depend on where they differ
/// (both are hashed first, so their lengths do not show either).
pub fn same_secret(secret: &str, given: &str) -> bool {
    use sha2::{Digest, Sha256};
    let (a, b) = (Sha256::digest(secret.as_bytes()), Sha256::digest(given.as_bytes()));
    a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether a reverse proxy forwarded the request (its peer address is then
/// the proxy's, not the client's).
pub fn proxied(headers: &HeaderMap) -> bool {
    ["forwarded", "x-forwarded-for", "x-real-ip"].iter().any(|h| headers.contains_key(*h))
}

/// The signed-in user of a request; rejects with 401 when there is none.
#[derive(Clone)]
pub struct CurrentUser {
    pub user: User,
    pub token: String,
    /// The part of the library they have; `None`: all of it.
    limited: Option<Arc<Limited>>,
}

impl CurrentUser {
    /// The library as this user may read it: every route that lists or counts models, or what
    /// they have, reads through it. Limited users cannot write through it (see [`Self::sees`]).
    pub fn db<'a>(&'a self, lib: &'a Library) -> &'a Pool {
        self.limited.as_ref().map_or(&lib.db, |l| &l.db)
    }

    /// The cache of the filter pane [`Self::db`] gives.
    pub fn tree_cache<'a>(&'a self, lib: &'a Library) -> &'a crate::api::filter::TreeCache {
        self.limited.as_ref().map_or(&lib.tree_cache, |l| &l.tree_cache)
    }

    /// 404 unless the user may see every model of `ids` (for a limited user; another's ids are
    /// not looked at). For requests that change the models they name, before the change.
    pub async fn sees(&self, lib: &AppState, ids: impl IntoIterator<Item = i64>) -> Result<(), ApiError> {
        let Some(limited) = self.limited.clone() else { return Ok(()) };
        let ids = stl_core::storage::id_json(&ids.into_iter().collect::<Vec<_>>());
        let sql = "SELECT EXISTS (SELECT 1 FROM json_each(?1) WHERE value NOT IN (SELECT id FROM models))";
        let hidden: bool = lib.run(move |_| Ok(limited.db.with(|c| c.query_row(sql, [ids], |r| r.get(0)))?)).await?;
        if hidden { Err(ApiError::not_found("some of these models do not exist")) } else { Ok(()) }
    }

    /// 403 unless the user has at least `role`.
    pub fn require(&self, role: Role) -> Result<(), ApiError> {
        if self.user.role >= role {
            Ok(())
        } else {
            Err(ApiError::new(StatusCode::FORBIDDEN, format!("this needs the {} role", role.as_str())))
        }
    }
}

/// The user, when `token` is still a session of an enabled one with at least `role`:
/// long-lived connections (the event stream, compute workers) check again now
/// and then, so that disabling, demoting, limiting or signing a user out reaches them.
pub async fn still_allowed(lib: &AppState, token: &str, role: Role) -> Option<User> {
    let token = token.to_string();
    // A session's kind never changes: a compute worker's passes here only on its connection.
    let user = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::worker_session_user(c, &token))?)).await;
    user.ok().flatten().filter(|u| u.role >= role)
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, lib: &AppState) -> Result<Self, ApiError> {
        let token = request_token(&parts.headers).ok_or_else(unauthorized)?;
        if !cross_site_safe(&parts.method, &parts.headers) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, format!("a change sent with the session cookie needs the {CLIENT_HEADER} header")));
        }
        let t = token.clone();
        let user = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::session_user(c, &t))?)).await?;
        let user = user.ok_or_else(unauthorized)?;
        let limited = limits::of(lib, &user)?;
        if let Some(limited) = &limited {
            limits::check(lib, limited, parts).await?;
        }
        Ok(CurrentUser { user, token, limited })
    }
}

/// The user of the worker connection: [`CurrentUser`], also from a compute
/// worker's session (`POST /api/workers/token`), which no other route accepts.
/// The token comes only from `Authorization: Bearer`, as `stl-server worker`
/// sends it: a browser would send the session cookie with a handshake that any
/// page starts, but sets no such header on a WebSocket.
#[derive(Clone)]
pub struct WorkerUser(pub CurrentUser);

impl FromRequestParts<AppState> for WorkerUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, lib: &AppState) -> Result<Self, ApiError> {
        let token = bearer_token(&parts.headers).ok_or_else(unauthorized)?;
        let t = token.clone();
        let user = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::worker_session_user(c, &t))?)).await?;
        let user = user.ok_or_else(unauthorized)?;
        // A worker is sent the pictures and questions of every model.
        if user.limited {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "this account is limited to part of the library and cannot run a compute worker"));
        }
        Ok(WorkerUser(CurrentUser { user, token, limited: None }))
    }
}

/// The header the web client sends with every request. A browser sends no
/// custom header across sites without a CORS preflight, which this server never
/// grants, so with it a cookie-authenticated change cannot come from another site
/// (`SameSite=Strict` covers other sites, not other ports or subdomains).
const CLIENT_HEADER: &str = "x-requested-with";

/// Whether a request may act with its credentials: a read, a bearer token (the
/// desktop app, workers, sync; no browser sends one by itself), or a cookie with
/// [`CLIENT_HEADER`].
fn cross_site_safe(method: &axum::http::Method, headers: &HeaderMap) -> bool {
    use axum::http::Method;
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
        || headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("Bearer "))
        || headers.contains_key(CLIENT_HEADER)
}

fn unauthorized() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "sign in first")
}

/// A WebSocket upgrade, refused (403) when the handshake names an `Origin` other than
/// the one it was sent to. A browser sends the session cookie with a handshake that
/// any page starts (`SameSite=Strict` still lets other ports and subdomains of the
/// same site through), and CORS does not apply to WebSockets: without this, such a
/// page could read the event stream as the signed-in user. Clients that are not
/// browsers (`stl-server worker`) send no `Origin` and pass.
pub struct SameOriginUpgrade(pub WebSocketUpgrade);

impl<S: Send + Sync> FromRequestParts<S> for SameOriginUpgrade {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        if !same_origin(&parts.headers, &parts.uri) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "a WebSocket must be opened from this server's own pages").into_response());
        }
        WebSocketUpgrade::from_request_parts(parts, state).await.map(SameOriginUpgrade).map_err(IntoResponse::into_response)
    }
}

/// Whether a request's `Origin`, when it has one, is the origin the request was sent
/// to: its `Host` (or the URI's authority), or a host that a reverse proxy forwarded
/// (`X-Forwarded-Host`, `Forwarded: host=`), which no page can set on a WebSocket.
/// Ports count; a scheme's default port is the same as none.
fn same_origin(headers: &HeaderMap, uri: &Uri) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else { return true };
    let Some((origin, default_port)) = origin.to_str().ok().and_then(origin_authority) else { return false };
    let own = |host: &str| {
        let host = host.trim().trim_matches('"').to_ascii_lowercase();
        host.strip_suffix(default_port).unwrap_or(&host) == origin
    };
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let authority = uri.authority().map(|a| a.as_str());
    let forwarded_hosts = headers.get_all("x-forwarded-host").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(','));
    let forwarded = headers
        .get_all("forwarded")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split([',', ';']))
        .filter_map(|kv| kv.trim().split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("host"))
        .map(|(_, v)| v);
    host.into_iter().chain(authority).chain(forwarded_hosts).chain(forwarded).any(own)
}

/// An `Origin` (`scheme://host[:port]`) as its `host[:port]`, lower-cased and without
/// the scheme's default port, and that default port; `None` for `null` and for
/// schemes other than http and https.
fn origin_authority(origin: &str) -> Option<(String, &'static str)> {
    let (scheme, authority) = origin.trim().split_once("://")?;
    let default_port = match scheme.to_ascii_lowercase().as_str() {
        "http" => ":80",
        "https" => ":443",
        _ => return None,
    };
    if authority.is_empty() || authority.contains(['/', '?', '#', '@']) {
        return None;
    }
    let authority = authority.to_ascii_lowercase();
    Some((authority.strip_suffix(default_port).unwrap_or(&authority).to_string(), default_port))
}

/// A signed-in administrator. Unlike `me.require(Role::Admin)` in the handler, the
/// role is checked before a body extractor reads the body: for routes without a body
/// limit, so that anyone else is refused before the server takes in what they send.
#[derive(Clone)]
pub struct Admin(pub CurrentUser);

impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, lib: &AppState) -> Result<Self, ApiError> {
        let me = CurrentUser::from_request_parts(parts, lib).await?;
        me.require(Role::Admin)?;
        Ok(Admin(me))
    }
}

/// Milliseconds since the Unix epoch: the throttle's clock.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Password checks (sign-ins, and the current password of a password change)
/// and their failures, which count for [`LOCKOUT_MS`] after the last one:
///
/// - per name and client address ([`crate::peer::throttle_key`]): after
///   [`MAX_FAILURES`], the name is locked out at that address, so that nobody
///   else can lock its owner out;
/// - per name from any address: past [`MAX_FAILURES`] (checks under way
///   included), its checks start a growing spacing apart (up to a few seconds),
///   so that guesses from many addresses come no faster than that; an attempt
///   whose turn is more than [`MAX_WAIT_MS`] away is refused. An address where
///   the name signed in during the last [`KNOWN_MS`] skips this, so that guesses
///   from elsewhere cannot keep its owner out;
/// - per address, whatever the names: at most [`ADDRESS_CHECKS`] at a time (the others
///   queue, up to [`ADDRESS_QUEUE`]), so that made-up names from one address cannot take
///   every check the server runs at once. No lockout: behind a proxy missing from
///   `trusted_proxies` everyone has the same address. Names that signed in there skip this too.
#[derive(Default)]
pub struct LoginThrottle {
    state: Mutex<Throttled>,
}

#[derive(Default)]
struct Throttled {
    clients: HashMap<(String, IpAddr), Tally>,
    names: HashMap<String, Tally>,
    /// Where each name signed in, and when last.
    known: HashMap<(String, IpAddr), i64>,
    /// Each address's share of the checks, and how many hold or wait for it.
    shares: HashMap<IpAddr, (Arc<Semaphore>, usize)>,
    /// When entries that no longer count were last dropped.
    pruned_ms: i64,
}

#[derive(Default)]
struct Tally {
    failures: u32,
    /// The last failure.
    last_ms: i64,
    /// Checks under way.
    running: u32,
    /// When the next check may start (names only).
    next_ms: i64,
}

impl Tally {
    /// The failures that still count.
    fn counted(&self, now_ms: i64) -> u32 {
        if now_ms - self.last_ms < LOCKOUT_MS { self.failures } else { 0 }
    }

    fn idle(&self) -> bool {
        self.running == 0
    }
}

impl Throttled {
    /// Drop the entries that no longer count: at most once a minute, as it reads
    /// them all.
    fn prune(&mut self, now_ms: i64) {
        if now_ms - self.pruned_ms < 60_000 {
            return;
        }
        self.pruned_ms = now_ms;
        let gone = |t: &Tally| t.idle() && t.counted(now_ms) == 0;
        self.clients.retain(|_, t| !gone(t));
        self.names.retain(|_, t| !gone(t));
        self.known.retain(|_, &mut at| now_ms - at < KNOWN_MS);
    }
}

/// Why a password check may not run now.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The name is locked out at this address, for so many more seconds.
    Locked(i64),
    /// [`MAX_FAILURES`] checks of the name, or [`ADDRESS_QUEUE`] of any, from this address
    /// are under way.
    Busy,
    /// The name's next turn is too far away: try again in so many seconds.
    Wait(i64),
}

/// A password check under way: it no longer counts as one once dropped.
pub struct Attempt<'a> {
    throttle: &'a LoginThrottle,
    name: String,
    client: IpAddr,
    /// The address's share it must take part in.
    share: Option<Arc<Semaphore>>,
}

impl Attempt<'_> {
    /// Wait for a place in the address's share of the checks; hold it during the check.
    /// None is needed where the name signed in before.
    pub async fn place(&self) -> Option<OwnedSemaphorePermit> {
        // Never closed.
        Arc::clone(self.share.as_ref()?).acquire_owned().await.ok()
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let mut st = self.throttle.lock();
        let key = (self.name.clone(), self.client);
        if let Some(t) = st.clients.get_mut(&key) {
            t.running = t.running.saturating_sub(1);
            if t.idle() && t.failures == 0 {
                st.clients.remove(&key);
            }
        }
        if let Some(t) = st.names.get_mut(&self.name) {
            t.running = t.running.saturating_sub(1);
            if t.idle() && t.failures == 0 {
                st.names.remove(&self.name);
            }
        }
        if self.share.is_some()
            && let Some((_, count)) = st.shares.get_mut(&self.client)
        {
            *count -= 1;
            if *count == 0 {
                st.shares.remove(&self.client);
            }
        }
    }
}

/// The spacing of a name's checks after `n` failures (or checks under way).
fn spacing(n: u32) -> i64 {
    match n.checked_sub(MAX_FAILURES) {
        None => 0,
        Some(past) => (FIRST_SPACING_MS << past.min(5)).min(MAX_SPACING_MS),
    }
}

/// Milliseconds as whole seconds, rounded up.
fn secs(ms: i64) -> i64 {
    (ms + 999) / 1000
}

/// A name as failures count against it.
fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Make room for one more key in `map` when it holds `max`: the entry with the
/// smallest `age` among those that may go (`idle`) goes.
fn make_room<K: Clone + Eq + std::hash::Hash, V>(map: &mut HashMap<K, V>, max: usize, idle: impl Fn(&V) -> bool, age: impl Fn(&V) -> i64) {
    if map.len() >= max
        && let Some(k) = map.iter().filter(|(_, v)| idle(v)).min_by_key(|(_, v)| age(v)).map(|(k, _)| k.clone())
    {
        map.remove(&k);
    }
}

impl LoginThrottle {
    fn lock(&self) -> std::sync::MutexGuard<'_, Throttled> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start a check of `name`'s password from `client`: how long to wait for its
    /// turn, and the attempt, which counts as under way until dropped.
    pub fn begin(&self, name: &str, client: IpAddr, now_ms: i64) -> Result<(Duration, Attempt<'_>), Refusal> {
        let (name, client) = (name_key(name), crate::peer::throttle_key(client));
        let key = (name.clone(), client);
        let mut st = self.lock();
        if let Some(t) = st.clients.get(&key) {
            let failures = t.counted(now_ms);
            if failures >= MAX_FAILURES {
                return Err(Refusal::Locked(secs(t.last_ms + LOCKOUT_MS - now_ms)));
            }
            if failures + t.running >= MAX_FAILURES {
                return Err(Refusal::Busy);
            }
        }
        let known = st.known.get(&key).is_some_and(|&at| now_ms - at < KNOWN_MS);
        if !known && st.shares.get(&client).is_some_and(|(_, count)| *count >= ADDRESS_QUEUE) {
            return Err(Refusal::Busy);
        }
        let t = st.names.entry(name.clone()).or_default();
        let wait = if known {
            0
        } else {
            let slot = t.next_ms.max(now_ms);
            if slot - now_ms > MAX_WAIT_MS {
                return Err(Refusal::Wait(secs(slot - now_ms)));
            }
            t.next_ms = slot + spacing(t.counted(now_ms) + t.running);
            slot - now_ms
        };
        t.running += 1;
        st.clients.entry(key).or_default().running += 1;
        let share = (!known).then(|| {
            let (share, count) = st.shares.entry(client).or_insert_with(|| (Arc::new(Semaphore::new(ADDRESS_CHECKS)), 0));
            *count += 1;
            Arc::clone(share)
        });
        Ok((Duration::from_millis(wait as u64), Attempt { throttle: self, name, client, share }))
    }

    /// Seconds until `name` may be tried again from `client`, when it is locked
    /// out there.
    pub fn locked_for(&self, name: &str, client: IpAddr, now_ms: i64) -> Option<i64> {
        let st = self.lock();
        let t = st.clients.get(&(name_key(name), crate::peer::throttle_key(client)))?;
        (t.counted(now_ms) >= MAX_FAILURES).then(|| secs(t.last_ms + LOCKOUT_MS - now_ms))
    }

    /// Count a failed sign-in as `name` from `client`.
    pub fn failed(&self, name: &str, client: IpAddr, now_ms: i64) {
        let (name, client) = (name_key(name), crate::peer::throttle_key(client));
        let mut st = self.lock();
        st.prune(now_ms);
        make_room(&mut st.clients, MAX_ENTRIES, Tally::idle, |t| t.last_ms);
        make_room(&mut st.names, MAX_ENTRIES, Tally::idle, |t| t.last_ms);
        let bump = |t: &mut Tally| {
            t.failures = t.counted(now_ms) + 1;
            t.last_ms = now_ms;
        };
        bump(st.clients.entry((name.clone(), client)).or_default());
        bump(st.names.entry(name).or_default());
    }

    /// `name` signed in from `client`: its failures there end, and so does the
    /// spacing of its checks; that address now skips the spacing.
    pub fn succeeded(&self, name: &str, client: IpAddr, now_ms: i64) {
        let (name, client) = (name_key(name), crate::peer::throttle_key(client));
        let mut st = self.lock();
        st.prune(now_ms);
        if let Some(t) = st.clients.get_mut(&(name.clone(), client)) {
            t.failures = 0;
        }
        if let Some(t) = st.names.get_mut(&name) {
            t.failures = 0;
            t.next_ms = 0;
        }
        make_room(&mut st.known, MAX_ENTRIES, |_| true, |&at| at);
        st.known.insert((name, client), now_ms);
    }
}

impl From<accounts::AccountError> for ApiError {
    fn from(e: accounts::AccountError) -> Self {
        use accounts::AccountError as E;
        match e {
            E::Invalid(m) => ApiError::bad_request(m),
            E::Conflict(m) => ApiError::new(StatusCode::CONFLICT, m),
            E::NotFound => ApiError::not_found("no such user"),
            E::Db(m) => {
                tracing::error!("accounts: {m}");
                ApiError::internal(format!("accounts: {m}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_from_header_or_cookie() {
        let mut h = HeaderMap::new();
        assert_eq!(request_token(&h), None);
        h.insert(header::COOKIE, HeaderValue::from_static("a=1; stl_session=abc; b=2"));
        assert_eq!(request_token(&h).as_deref(), Some("abc"));
        assert_eq!(bearer_token(&h), None, "not from the cookie");
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer xyz"));
        assert_eq!(request_token(&h).as_deref(), Some("xyz"), "the header wins");
        assert_eq!(bearer_token(&h).as_deref(), Some("xyz"));
    }

    #[test]
    fn websockets_come_from_their_own_origin() {
        let check = |origin: Option<&str>, extra: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_static("Stl.example.org:8770"));
            if let Some(o) = origin {
                h.insert(header::ORIGIN, HeaderValue::from_str(o).unwrap());
            }
            for &(k, v) in extra {
                h.append(k, HeaderValue::from_static(v));
            }
            same_origin(&h, &Uri::from_static("/api/events"))
        };
        assert!(check(None, &[]), "no Origin: not a browser");
        assert!(check(Some("http://stl.example.org:8770"), &[]));
        assert!(check(Some("https://STL.example.org:8770"), &[]), "host names ignore case");
        assert!(!check(Some("http://stl.example.org:5173"), &[]), "another port");
        assert!(!check(Some("http://stl.example.org"), &[]), "the default port is another port");
        assert!(!check(Some("http://evil.example"), &[]));
        assert!(!check(Some("http://stl.example.org.evil.example:8770"), &[]));
        assert!(!check(Some("null"), &[]), "sandboxed pages, files");
        assert!(!check(Some("file://stl.example.org:8770"), &[]));
        assert!(!check(Some("http://evil.example@stl.example.org:8770"), &[]));

        // Behind a reverse proxy: the host it forwarded, and default ports.
        assert!(check(Some("https://stl.example.org"), &[("x-forwarded-host", "stl.example.org")]));
        assert!(check(Some("https://stl.example.org"), &[("x-forwarded-host", "stl.example.org:443")]));
        assert!(check(Some("https://stl.example.org"), &[("forwarded", "for=192.0.2.7;host=\"stl.example.org\";proto=https")]));
        assert!(check(Some("https://b.example"), &[("x-forwarded-host", "a.example, b.example")]));
        assert!(!check(Some("https://stl.example.org"), &[("x-forwarded-host", "stl.example.org:8443")]));

        let mut h = HeaderMap::new();
        h.insert(header::ORIGIN, HeaderValue::from_static("http://[::1]:8770"));
        assert!(same_origin(&h, &Uri::from_static("http://[::1]:8770/api/events")), "the URI's authority (HTTP/2)");
        h.insert(header::HOST, HeaderValue::from_static("localhost:8770"));
        assert!(!same_origin(&h, &Uri::from_static("/api/events")));
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// Fail `name`'s password from `client` at `now`.
    fn fail(t: &LoginThrottle, name: &str, client: IpAddr, now: i64) {
        let (_, _attempt) = t.begin(name, client, now).expect("a turn");
        t.failed(name, client, now);
    }

    #[test]
    fn repeated_failures_lock_a_name_out_at_their_address_only() {
        let t = LoginThrottle::default();
        let (a, b) = (ip("198.51.100.1"), ip("198.51.100.2"));
        for i in 0..MAX_FAILURES {
            assert_eq!(t.locked_for("Bob", a, 100), None, "after {i} failures");
            fail(&t, "bob ", a, 100);
        }
        let lockout = LOCKOUT_MS / 1000;
        assert_eq!(t.locked_for("BOB", a, 100), Some(lockout));
        assert_eq!(t.begin("bob", a, 100).err(), Some(Refusal::Locked(lockout)));
        assert_eq!(t.locked_for("bob", a, 100 + LOCKOUT_MS), None, "the lockout ends");

        // A second address signs in while the first is locked out.
        assert_eq!(t.locked_for("bob", b, 100), None);
        let (wait, attempt) = t.begin("bob", b, 100).expect("not locked out here");
        assert_eq!(wait, Duration::ZERO, "the first check after the failures goes at once");
        t.succeeded("bob", b, 100);
        drop(attempt);
        assert_eq!(t.locked_for("bob", a, 101), Some(lockout), "the address that failed stays locked out");

        // An IPv6 network counts as one address.
        for _ in 0..MAX_FAILURES {
            fail(&t, "carol", ip("2001:db8:0:1::1"), 100);
        }
        assert!(t.locked_for("carol", ip("2001:db8:0:1::ffff"), 100).is_some());
        assert_eq!(t.locked_for("carol", ip("2001:db8:0:2::1"), 100), None);
    }

    #[test]
    fn failures_from_many_addresses_space_a_names_checks_out() {
        let t = LoginThrottle::default();
        let addr = |i: u8| IpAddr::from([198, 51, 100, i]);
        for i in 0..MAX_FAILURES as u8 {
            fail(&t, "eve", addr(i), 0);
        }
        assert_eq!(t.locked_for("eve", addr(0), 0), None, "no address failed five times");
        // Checks of the name now start further and further apart (those under way
        // count), until a turn is too far away.
        let mut waits = vec![];
        let mut held = vec![];
        let refusal = loop {
            match t.begin("eve", addr(100 + held.len() as u8), 0) {
                Ok((wait, attempt)) => {
                    waits.push(wait.as_millis());
                    held.push(attempt);
                }
                Err(r) => break r,
            }
        };
        assert_eq!(waits, [0, 250, 750, 1750, 3750, 7750]);
        assert_eq!(refusal, Refusal::Wait(12));
        assert_eq!(spacing(MAX_FAILURES + 20), MAX_SPACING_MS);
        drop(held);
        // Once those turns have passed, the spacing is the failures' alone.
        let (wait, _attempt) = t.begin("eve", addr(200), 20_000).unwrap();
        assert_eq!(wait, Duration::ZERO);
        // A sign-in ends it.
        t.succeeded("eve", addr(200), 20_000);
        assert_eq!(t.begin("eve", addr(201), 20_000).unwrap().0, Duration::ZERO);
        assert_eq!(t.begin("eve", addr(202), 20_000).unwrap().0, Duration::ZERO);
    }

    #[test]
    fn checks_sent_together_count_before_they_fail() {
        let t = LoginThrottle::default();
        let a = ip("198.51.100.1");
        let held: Vec<_> = (0..MAX_FAILURES).map(|_| t.begin("dan", a, 0).expect("a turn").1).collect();
        assert_eq!(t.begin("dan", a, 0).err(), Some(Refusal::Busy), "from one address");
        // From many addresses at once, the spacing starts at once too.
        let others: Vec<_> = (1..=3u8).map(|i| t.begin("dan", IpAddr::from([203, 0, 113, i]), 0).expect("a turn").0.as_millis()).collect();
        assert_eq!(others, [0, 250, 500]);
        drop(held);
        assert!(t.begin("dan", a, 0).is_ok(), "they ended without failing");
        let st = t.lock();
        assert!(st.clients.is_empty() && st.names.is_empty() && st.shares.is_empty(), "attempts that did not fail leave nothing behind");
    }

    #[test]
    fn made_up_names_from_one_address_queue_there() {
        let t = LoginThrottle::default();
        let a = ip("198.51.100.1");
        drop(t.begin("ann", a, 0).unwrap());
        t.succeeded("ann", a, 0);
        let mut held: Vec<_> = (0..ADDRESS_QUEUE).map(|i| t.begin(&format!("guess{i}"), a, 0).expect("queued").1).collect();
        assert_eq!(t.begin("another", a, 0).err(), Some(Refusal::Busy));
        assert!(t.begin("another", ip("198.51.100.2"), 0).is_ok(), "other addresses have their own share");
        assert!(t.begin("ann", a, 0).unwrap().1.share.is_none(), "a name that signed in there needs none");
        held.pop();
        assert!(t.begin("another", a, 0).is_ok(), "one ended");
        drop(held);
        assert!(t.lock().shares.is_empty());
    }

    #[test]
    fn an_address_where_the_name_signed_in_skips_the_spacing() {
        let t = LoginThrottle::default();
        let home = ip("192.0.2.1");
        drop(t.begin("ann", home, 0).unwrap());
        t.succeeded("ann", home, 0);
        let addr = |i: u8| IpAddr::from([198, 51, 100, i]);
        for i in 0..MAX_FAILURES as u8 {
            fail(&t, "ann", addr(i), 1000);
        }
        let mut held = vec![];
        while let Ok((_, attempt)) = t.begin("ann", addr(100 + held.len() as u8), 1000) {
            held.push(attempt);
        }
        assert!(matches!(t.begin("ann", addr(250), 1000).err(), Some(Refusal::Wait(_))), "others wait for a turn");
        assert_eq!(t.begin("ann", home, 1000).unwrap().0, Duration::ZERO, "the owner's address goes at once");
        // Thirty days on, the address is no longer known: it waits like the others.
        let later = KNOWN_MS + 1;
        let (_, _first) = t.begin("ann", addr(251), later).unwrap();
        assert!(t.begin("ann", home, later).unwrap().0 > Duration::ZERO);
    }

    #[test]
    fn tables_keep_the_newest_entries() {
        let mut map: HashMap<&str, (bool, i64)> = HashMap::from([("old", (true, 1)), ("busy", (false, 0)), ("new", (true, 5))]);
        make_room(&mut map, 3, |v| v.0, |v| v.1);
        assert_eq!(map.len(), 2);
        assert!(!map.contains_key("old"), "the oldest that may go");
        make_room(&mut map, 3, |v| v.0, |v| v.1);
        assert_eq!(map.len(), 2, "below the limit nothing goes");

        let t = LoginThrottle::default();
        fail(&t, "gone", ip("198.51.100.1"), 0);
        fail(&t, "kept", ip("198.51.100.1"), LOCKOUT_MS - 1);
        assert_eq!(t.lock().names.len(), 2, "both still count");
        t.lock().prune(LOCKOUT_MS + 60_000);
        let names: Vec<String> = t.lock().names.keys().cloned().collect();
        assert_eq!(names, ["kept"], "failures that no longer count are dropped");
    }

    #[test]
    fn cookies_are_secure_behind_https() {
        let mut h = HeaderMap::new();
        assert!(!session_cookie("ab", &h).to_str().unwrap().contains("Secure"));
        h.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(session_cookie("ab", &h).to_str().unwrap().ends_with("; Secure"));
        assert!(!proxied(&HeaderMap::new()));
    }

    #[test]
    fn loopback_hosts() {
        let with = |host: &'static str| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_static(host));
            loopback_host(&h, &Uri::from_static("/api/auth/setup"))
        };
        for host in ["localhost", "LocalHost:8770", "127.0.0.1", "127.0.0.1:8770", "127.1.2.3:80", "[::1]", "[::1]:8770"] {
            assert!(with(host), "{host}");
        }
        for host in ["rebind.example", "rebind.example:8770", "localhost.rebind.example", "192.168.1.5:8770", "0.0.0.0:8770", "[::]:8770", ""] {
            assert!(!with(host), "{host}");
        }
        let root = Uri::from_static("/api/auth/setup");
        assert!(loopback_host(&HeaderMap::new(), &root), "no Host: no browser");
        assert!(!loopback_host(&HeaderMap::new(), &Uri::from_static("http://rebind.example/api/auth/setup")), "the URI's authority (HTTP/2)");
    }
}
