//! Request authentication: the session token from `Authorization: Bearer` or
//! the `stl_session` cookie, resolved to a [`CurrentUser`]; role checks; and
//! login throttling.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::FromRequestParts;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};

use crate::accounts::{self, Role, User};
use crate::{ApiError, AppState};

pub const COOKIE: &str = "stl_session";

/// Failed logins per name before the name is locked out for a while.
const MAX_FAILURES: u32 = 5;
const LOCKOUT_SECS: i64 = 15 * 60;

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
pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    v.strip_prefix("Bearer ").map(|t| t.trim().to_string())
}

/// `Set-Cookie` for a new session (`Secure` behind an HTTPS proxy).
pub fn session_cookie(token: &str, headers: &HeaderMap) -> HeaderValue {
    let secure = if forwarded_https(headers) { "; Secure" } else { "" };
    let v = format!("{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}{secure}", accounts::SESSION_IDLE_SECS);
    HeaderValue::from_str(&v).expect("token is hex")
}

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
        || name.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether a reverse proxy forwarded the request (its peer address is then
/// the proxy's, not the client's).
pub fn proxied(headers: &HeaderMap) -> bool {
    ["forwarded", "x-forwarded-for", "x-real-ip"].iter().any(|h| headers.contains_key(*h))
}

/// The signed-in user of a request; rejects with 401 when there is none.
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub user: User,
    pub token: String,
}

impl CurrentUser {
    /// 403 unless the user has at least `role`.
    pub fn require(&self, role: Role) -> Result<(), ApiError> {
        if self.user.role >= role {
            Ok(())
        } else {
            Err(ApiError::new(StatusCode::FORBIDDEN, format!("this needs the {} role", role.as_str())))
        }
    }
}

/// Whether `token` is still a session of an enabled user with at least `role`:
/// long-lived connections (the event stream, compute workers) check again now
/// and then, so that disabling, demoting or signing a user out reaches them.
pub async fn still_allowed(lib: &AppState, token: &str, role: Role) -> bool {
    let token = token.to_string();
    // A session's kind never changes: a compute worker's passes here only on its connection.
    let user = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::worker_session_user(c, &token))?)).await;
    matches!(user, Ok(Some(u)) if u.role >= role)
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
        user.map(|user| CurrentUser { user, token }).ok_or_else(unauthorized)
    }
}

/// The user of the worker connection: [`CurrentUser`], also from a compute
/// worker's session (`POST /api/workers/token`), which no other route accepts.
/// The token comes only from `Authorization: Bearer`, as `stl-server worker`
/// sends it: a browser would send the session cookie with a handshake that any
/// page starts, but sets no such header on a WebSocket.
#[derive(Debug, Clone)]
pub struct WorkerUser(pub CurrentUser);

impl FromRequestParts<AppState> for WorkerUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, lib: &AppState) -> Result<Self, ApiError> {
        let token = bearer_token(&parts.headers).ok_or_else(unauthorized)?;
        let t = token.clone();
        let user = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::worker_session_user(c, &t))?)).await?;
        user.map(|user| WorkerUser(CurrentUser { user, token })).ok_or_else(unauthorized)
    }
}

/// The header the web client sends with every request. A browser sends no
/// custom header across sites without a CORS preflight, which this server never
/// grants, so with it a cookie-authenticated change cannot come from another site
/// (`SameSite=Strict` covers other sites, not other ports or subdomains).
pub const CLIENT_HEADER: &str = "x-requested-with";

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
pub fn same_origin(headers: &HeaderMap, uri: &Uri) -> bool {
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
#[derive(Debug, Clone)]
pub struct Admin(pub CurrentUser);

impl FromRequestParts<AppState> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, lib: &AppState) -> Result<Self, ApiError> {
        let me = CurrentUser::from_request_parts(parts, lib).await?;
        me.require(Role::Admin)?;
        Ok(Admin(me))
    }
}

/// Failed logins per (lower-cased) name: `(failures, time of the last one)`.
#[derive(Default)]
pub struct LoginThrottle {
    failures: Mutex<HashMap<String, (u32, i64)>>,
}

impl LoginThrottle {
    /// Seconds until `name` may try again, when it is locked out.
    pub fn locked_for(&self, name: &str, now: i64) -> Option<i64> {
        let map = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        let &(n, last) = map.get(&name.trim().to_lowercase())?;
        let left = last + LOCKOUT_SECS - now;
        (n >= MAX_FAILURES && left > 0).then_some(left)
    }

    pub fn failed(&self, name: &str, now: i64) {
        let mut map = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, &mut (_, last)| now - last < LOCKOUT_SECS);
        let e = map.entry(name.trim().to_lowercase()).or_insert((0, now));
        *e = (e.0 + 1, now);
    }

    pub fn succeeded(&self, name: &str) {
        self.failures.lock().unwrap_or_else(|e| e.into_inner()).remove(&name.trim().to_lowercase());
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

    #[test]
    fn throttle_locks_after_repeated_failures() {
        let t = LoginThrottle::default();
        for i in 0..MAX_FAILURES {
            assert_eq!(t.locked_for("Bob", 100), None, "after {i} failures");
            t.failed("bob ", 100);
        }
        assert_eq!(t.locked_for("BOB", 100), Some(LOCKOUT_SECS));
        assert_eq!(t.locked_for("bob", 100 + LOCKOUT_SECS), None, "the lockout ends");
        t.succeeded("bob");
        assert_eq!(t.locked_for("bob", 101), None);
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
