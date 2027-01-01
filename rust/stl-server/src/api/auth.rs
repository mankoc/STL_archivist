//! Sign-in: status, first-run setup, login, logout, own password.

use std::net::{IpAddr, SocketAddr};

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::accounts::{self, Role, User};
use crate::auth::{self, CurrentUser};
use crate::{ApiError, AppState};

/// What a client needs to know before signing in.
#[derive(Serialize, ToSchema)]
pub struct AuthStatus {
    pub version: &'static str,
    /// No user exists yet: the first administrator must be created
    /// (`POST /api/auth/setup`, from the server's own machine).
    pub setup_required: bool,
    /// The signed-in user, if the request carries a live session.
    pub user: Option<User>,
}

/// Whether setup is needed and who is signed in. Needs no session.
#[utoipa::path(get, path = "/api/auth/status", tag = "auth", responses((status = 200, body = AuthStatus)))]
pub async fn status(State(lib): State<AppState>, headers: HeaderMap) -> Result<Json<AuthStatus>, ApiError> {
    let token = auth::request_token(&headers);
    let (count, user) = lib
        .run(move |lib| {
            Ok(lib.accounts.with(|c| {
                let user = match &token {
                    Some(t) => accounts::session_user(c, t)?,
                    None => None,
                };
                Ok::<_, accounts::AccountError>((accounts::user_count(c)?, user))
            })?)
        })
        .await?;
    Ok(Json(AuthStatus { version: stl_core::VERSION, setup_required: count == 0, user }))
}

/// A user name and password.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    pub name: String,
    pub password: String,
}

/// A new session.
#[derive(Serialize, ToSchema)]
pub struct Session {
    /// For `Authorization: Bearer`; browsers can rely on the cookie instead.
    pub token: String,
    pub user: User,
}

fn signed_in(token: String, user: User, headers: &HeaderMap) -> Response {
    let cookie = auth::session_cookie(&token, headers);
    ([(header::SET_COOKIE, cookie)], Json(Session { token, user })).into_response()
}

/// Create the first administrator and sign in. Only while no user exists, and
/// only from the server's own machine (not through a proxy), at a loopback
/// address (`localhost`, `127.0.0.1`, `[::1]`): a page of another site whose name
/// resolves to this machine (DNS rebinding) is refused.
#[utoipa::path(post, path = "/api/auth/setup", tag = "auth", request_body = Credentials,
    responses((status = 200, body = Session), (status = 403, body = crate::error::ErrorBody),
              (status = 409, body = crate::error::ErrorBody)))]
pub async fn setup(
    State(lib): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    Json(c): Json<Credentials>,
) -> Result<Response, ApiError> {
    if !peer.ip().is_loopback() || auth::proxied(&headers) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "set up the first administrator on the server's own machine"));
    }
    if !auth::loopback_host(&headers, &uri) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "set up the first administrator at http://localhost or http://127.0.0.1 (with the server's port) on the server's own machine",
        ));
    }
    let (token, user) = lib
        .run(move |lib| {
            lib.accounts
                .with_tx(|tx| {
                    if accounts::user_count(tx)? > 0 {
                        return Err(accounts::AccountError::Conflict("setup is done; sign in instead".into()));
                    }
                    let user = accounts::create_user(tx, &c.name, &c.password, Role::Admin)?;
                    Ok((accounts::create_session(tx, user.id)?, user))
                })
                .map_err(ApiError::from)
        })
        .await?;
    tracing::info!(user = %user.name, "first administrator created");
    Ok(signed_in(token, user, &headers))
}

/// The desktop app's sign-in to the server it started.
#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
pub struct LocalSignIn {
    /// The secret the desktop app gave the server at its start (`STL_LOCAL_SECRET`).
    pub secret: String,
}

/// The desktop app's local library: trade the one-time secret it started the server with
/// for a session of the local administrator (`local`, made on first use), then go to the
/// web client. Only once per server start, from this machine (a loopback address, no
/// proxy, a loopback `Host`), and only when the server was started with a secret.
#[utoipa::path(get, path = "/api/auth/local", tag = "auth", params(LocalSignIn),
    responses((status = 303, description = "Signed in: to the web client"), (status = 403, body = crate::error::ErrorBody)))]
pub async fn local(
    State(lib): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    axum::extract::Query(q): axum::extract::Query<LocalSignIn>,
) -> Result<Response, ApiError> {
    let refused = || ApiError::new(StatusCode::FORBIDDEN, "signing in without an account is only for the desktop app's local library");
    if !peer.ip().is_loopback() || auth::proxied(&headers) || !auth::loopback_host(&headers, &uri) {
        return Err(refused());
    }
    {
        let mut secret = lib.local_secret.lock().unwrap_or_else(|e| e.into_inner());
        let matches = secret.as_ref().is_some_and(|s| auth::same_secret(&s.0, &q.secret));
        if !matches {
            return Err(refused());
        }
        *secret = None; // once per start
    }
    let (token, user) = lib
        .run(move |lib| {
            lib.accounts
                .with_tx(|tx| {
                    let user = accounts::local_admin(tx)?;
                    if user.disabled {
                        return Err(accounts::AccountError::Invalid("the local account is disabled".into()));
                    }
                    Ok((accounts::create_session(tx, user.id)?, user))
                })
                .map_err(ApiError::from)
        })
        .await?;
    tracing::info!(user = %user.name, "signed in to the local library without an account");
    let cookie = auth::session_cookie(&token, &headers);
    Ok((StatusCode::SEE_OTHER, [(header::SET_COOKIE, cookie), (header::LOCATION, axum::http::HeaderValue::from_static("/"))]).into_response())
}

/// Sign in. After five failures from one address, a name is locked out there for
/// 15 minutes; past five failures from anywhere, its sign-ins are spaced out (up
/// to a few seconds apart), except from addresses where it signed in before.
#[utoipa::path(post, path = "/api/auth/login", tag = "auth", request_body = Credentials,
    responses((status = 200, body = Session), (status = 401, body = crate::error::ErrorBody),
              (status = 429, body = crate::error::ErrorBody)))]
pub async fn login(
    State(lib): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(c): Json<Credentials>,
) -> Result<Response, ApiError> {
    // No account has such a name: neither hash anything for it nor remember it.
    if c.name.trim().chars().count() > accounts::MAX_NAME {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "wrong name or password"));
    }
    let name = c.name.clone();
    let client = client_addr(&lib, peer, &headers);
    to_its_end(async move {
        let _turn = check_turn(&lib, &name, client).await?;
        let found = lib
            .run(move |lib| {
                Ok(lib.accounts.with(|db| {
                    let Some(user) = accounts::authenticate(db, &c.name, &c.password)? else { return Ok(None) };
                    Ok::<_, accounts::AccountError>(Some((accounts::create_session(db, user.id)?, user)))
                })?)
            })
            .await?;
        match found {
            Some((token, user)) => {
                lib.logins.succeeded(&name, client, auth::now_ms());
                Ok(signed_in(token, user, &headers))
            }
            None => {
                lib.logins.failed(&name, client, auth::now_ms());
                tracing::warn!(name = %name, client = %client, "failed sign-in");
                Err(ApiError::new(StatusCode::UNAUTHORIZED, "wrong name or password"))
            }
        }
    })
    .await
}

/// The address a request comes from (behind a trusted proxy, the one it forwarded).
fn client_addr(lib: &AppState, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    crate::peer::client_ip(peer.ip(), headers, &lib.config.trusted_proxies)
}

/// Run `check`, which a client that hangs up does not end: a password check goes on then, so it
/// keeps its [`Turn`], and a wrong password counts.
async fn to_its_end<T: Send + 'static>(check: impl Future<Output = Result<T, ApiError>> + Send + 'static) -> Result<T, ApiError> {
    tokio::spawn(check).await.map_err(|e| ApiError::internal(format!("task failed: {e}")))?
}

/// A password check that may run; dropped (in this order) once it has.
struct Turn<'a> {
    _permit: tokio::sync::SemaphorePermit<'a>,
    _place: Option<tokio::sync::OwnedSemaphorePermit>,
    _attempt: auth::Attempt<'a>,
}

/// Wait for a check of `name`'s password from `client`: its turn (see
/// [`auth::LoginThrottle`]), a place among its address's checks, then one of the checks
/// that may run at once (each takes about 19 MB, and anyone can ask for one). Refused (429) while the name
/// is locked out there, or when its turn is too far away.
async fn check_turn<'a>(
    lib: &'a AppState,
    name: &str,
    client: IpAddr,
) -> Result<Turn<'a>, ApiError> {
    let (wait, attempt) = lib.logins.begin(name, client, auth::now_ms()).map_err(refused)?;
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
    let place = attempt.place().await;
    let permit = lib.password_checks.acquire().await.map_err(|e| ApiError::internal(e.to_string()))?;
    // Again: the failures of the attempts that went before may have locked the name
    // out meanwhile.
    if let Some(left) = lib.logins.locked_for(name, client, auth::now_ms()) {
        return Err(refused(auth::Refusal::Locked(left)));
    }
    Ok(Turn { _permit: permit, _place: place, _attempt: attempt })
}

fn refused(r: auth::Refusal) -> ApiError {
    let message = match r {
        auth::Refusal::Locked(secs) => format!("too many failed sign-ins; try again in {} minutes", (secs + 59) / 60),
        auth::Refusal::Busy => "too many sign-ins at once; wait for them to finish".to_string(),
        auth::Refusal::Wait(secs) => format!("too many failed sign-ins for this name; try again in {secs} seconds"),
    };
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, message)
}

/// End this session.
#[utoipa::path(post, path = "/api/auth/logout", tag = "auth", responses((status = 204)))]
pub async fn logout(State(lib): State<AppState>, me: CurrentUser) -> Result<Response, ApiError> {
    lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::end_session(c, &me.token))?)).await?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, auth::clear_cookie())]).into_response())
}

/// A user's change of their own password.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PasswordChange {
    pub current: String,
    pub new: String,
}

/// Change your own password. Ends your other sessions (compute workers' too);
/// this one stays.
#[utoipa::path(put, path = "/api/auth/password", tag = "auth", request_body = PasswordChange,
    responses((status = 204), (status = 400, body = crate::error::ErrorBody), (status = 429, body = crate::error::ErrorBody)))]
pub async fn change_password(
    State(lib): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    me: CurrentUser,
    Json(p): Json<PasswordChange>,
) -> Result<Response, ApiError> {
    // Checked like a sign-in: the same memory bound, and the same limits for guesses.
    let name = me.user.name.clone();
    let client = client_addr(&lib, peer, &headers);
    to_its_end(async move {
        let _turn = check_turn(&lib, &name, client).await?;
        let (id, session) = (me.user.id, me.token.clone());
        let changed = lib.run(move |lib| Ok(lib.accounts.with_tx(|tx| accounts::change_own_password(tx, id, &p.current, &p.new, &session)))).await?;
        if let Err(accounts::AccountError::Invalid(m)) = &changed
            && m == accounts::WRONG_CURRENT
        {
            lib.logins.failed(&name, client, auth::now_ms());
            tracing::warn!(name = %name, client = %client, "wrong current password");
        }
        changed?;
        tracing::info!(name = %name, "password changed; other sessions ended");
        Ok(StatusCode::NO_CONTENT.into_response())
    })
    .await
}

/// The answer to signing out everywhere else.
#[derive(Serialize, ToSchema)]
pub struct SessionsEnded {
    /// How many sessions ended.
    pub ended: usize,
}

/// Sign out everywhere else: your sessions in other browsers and desktop apps end;
/// this one stays. Compute workers' sessions stay too (`DELETE
/// /api/workers/tokens/{id}` ends them; a password change ends them all).
#[utoipa::path(post, path = "/api/auth/logout-others", tag = "auth", responses((status = 200, body = SessionsEnded)))]
pub async fn logout_others(State(lib): State<AppState>, me: CurrentUser) -> Result<Json<SessionsEnded>, ApiError> {
    let (id, session) = (me.user.id, me.token.clone());
    let ended = lib.run(move |lib| Ok(lib.accounts.with(|c| accounts::end_other_sessions(c, id, &session, false))?)).await?;
    tracing::info!(name = %me.user.name, ended, "signed out everywhere else");
    Ok(Json(SessionsEnded { ended }))
}
