//! User accounts, sessions and per-user settings in `<data_dir>/server.db`.
//!
//! Kept out of the library database so the library's schema (rule 6) stays
//! what the desktop app expects. Passwords are Argon2id hashes; a session
//! token is 32 random bytes (hex), stored only as its SHA-256.

use std::time::{SystemTime, UNIX_EPOCH};

use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

/// The accounts' database, in the data directory.
pub const DB_FILE: &str = "server.db";

/// A session lasts this long after its last use.
pub const SESSION_IDLE_SECS: i64 = 30 * 24 * 3600;
/// A session ends this long after it began, used or not (compute workers'
/// sessions, which open only their connection, end when idle only).
const SESSION_MAX_SECS: i64 = 90 * 24 * 3600;
/// `last_used` is refreshed at most this often.
const TOUCH_SECS: i64 = 60;

const MIN_PASSWORD: usize = 8;
/// The longest user name, in characters.
pub const MAX_NAME: usize = 64;
const MAX_SETTING_BYTES: usize = 64 * 1024;
/// The settings one user may keep: so many keys, of so many bytes in all (keys
/// and values), so that nobody can make `server.db` grow without end.
const MAX_SETTINGS: usize = 200;
const MAX_SETTINGS_BYTES: usize = 2 * 1024 * 1024;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('admin', 'editor', 'viewer')),
    disabled INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    token_hash BLOB PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    last_used INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ix_sessions_user ON sessions(user_id);
CREATE TABLE IF NOT EXISTS user_settings (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (user_id, key)
);
PRAGMA user_version = 1;
";

/// What a user may do. Ordered: each role includes the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Read the library.
    Viewer,
    /// Also edit models and lookups, run crawls and maintenance.
    Editor,
    /// Also manage users and server settings.
    Admin,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Editor => "editor",
            Role::Admin => "admin",
        }
    }

    fn parse(s: &str) -> Role {
        match s {
            "admin" => Role::Admin,
            "editor" => Role::Editor,
            _ => Role::Viewer,
        }
    }
}

/// A user, without the password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub role: Role,
    pub disabled: bool,
    /// Has only part of the library: the models an administrator's filter finds.
    pub limited: bool,
    /// That filter as stored (a `ModelQuery` as JSON; an administrator's own is not used).
    #[serde(skip)]
    pub access: Option<String>,
    /// May download archives (administrators always may).
    pub can_download: bool,
}

/// Why an account operation was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum AccountError {
    Invalid(String),
    Conflict(String),
    NotFound,
    Db(String),
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccountError::Invalid(m) | AccountError::Conflict(m) | AccountError::Db(m) => f.write_str(m),
            AccountError::NotFound => f.write_str("no such user"),
        }
    }
}

impl From<rusqlite::Error> for AccountError {
    fn from(e: rusqlite::Error) -> Self {
        AccountError::Db(e.to_string())
    }
}

/// An account operation's result.
pub type Result<T> = std::result::Result<T, AccountError>;

/// The time now, in Unix seconds.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Create the tables if missing, and add the columns later versions brought.
pub fn ensure_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    // A compute worker's session: it opens the worker connection and nothing else.
    let has_worker: bool = conn.query_row("SELECT count(*) > 0 FROM pragma_table_info('sessions') WHERE name = 'worker'", [], |r| r.get(0))?;
    if !has_worker {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN worker INTEGER NOT NULL DEFAULT 0")?;
    }
    // The filter a user is limited to; an older server ignores it, and shows them everything.
    let has_access: bool = conn.query_row("SELECT count(*) > 0 FROM pragma_table_info('users') WHERE name = 'access'", [], |r| r.get(0))?;
    if !has_access {
        conn.execute_batch("ALTER TABLE users ADD COLUMN access TEXT")?;
    }
    let has_no_download: bool = conn.query_row("SELECT count(*) > 0 FROM pragma_table_info('users') WHERE name = 'no_download'", [], |r| r.get(0))?;
    if !has_no_download {
        conn.execute_batch("ALTER TABLE users ADD COLUMN no_download INTEGER NOT NULL DEFAULT 0")?;
    }
    Ok(())
}

fn user_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
    let (role, access): (_, Option<String>) = (Role::parse(&r.get::<_, String>(2)?), r.get(4)?);
    let admin = role == Role::Admin;
    Ok(User {
        id: r.get(0)?,
        name: r.get(1)?,
        role,
        disabled: r.get(3)?,
        limited: !admin && access.is_some(),
        access,
        can_download: admin || !r.get::<_, bool>(5)?,
    })
}

const USER_COLS: &str = "id, name, role, disabled, access, no_download";

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(AccountError::Invalid(format!("a user name has 1 to {MAX_NAME} printable characters")));
    }
    Ok(name.to_string())
}

fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(AccountError::Invalid(format!("a password has at least {MIN_PASSWORD} characters")));
    }
    Ok(())
}

fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AccountError::Db(format!("password hashing: {e}")))
}

fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

/// The number of users, disabled ones too.
pub fn user_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM users", [], |r| r.get(0))?)
}

/// Every user, by name.
pub fn list_users(conn: &Connection) -> Result<Vec<User>> {
    let mut st = conn.prepare(&format!("SELECT {USER_COLS} FROM users ORDER BY name COLLATE NOCASE"))?;
    Ok(st.query_map([], user_from_row)?.collect::<rusqlite::Result<_>>()?)
}

fn get_user(conn: &Connection, id: i64) -> Result<User> {
    conn.query_row(&format!("SELECT {USER_COLS} FROM users WHERE id = ?1"), [id], user_from_row)
        .optional()?
        .ok_or(AccountError::NotFound)
}

/// Add a user. The name must be free (letter case aside).
pub fn create_user(conn: &Connection, name: &str, password: &str, role: Role) -> Result<User> {
    let name = clean_name(name)?;
    check_password(password)?;
    let hash = hash_password(password)?;
    // The unique index decides (a check first could race another create of the name).
    let taken = |e: &rusqlite::Error| e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation);
    conn.execute(
        "INSERT INTO users (name, password_hash, role, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![name, hash, role.as_str(), now()],
    )
    .map_err(|e| if taken(&e) { AccountError::Conflict(format!("the name {name:?} is taken")) } else { e.into() })?;
    get_user(conn, conn.last_insert_rowid())
}

/** The account the desktop app's local library signs in as, without a password. */
const LOCAL_USER: &str = "local";

/// The local administrator (`LOCAL_USER`), made on first use with a random password
/// nobody knows. A disabled one stays disabled (the caller refuses it).
pub fn local_admin(conn: &Connection) -> Result<User> {
    let found = conn.query_row(&format!("SELECT {USER_COLS} FROM users WHERE name = ?1"), [LOCAL_USER], user_from_row).optional()?;
    if let Some(user) = found {
        return Ok(user);
    }
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let password: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    create_user(conn, LOCAL_USER, &password, Role::Admin)
}

fn active_admins_other_than(conn: &Connection, id: i64) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM users WHERE role = 'admin' AND disabled = 0 AND id != ?1",
        [id],
        |r| r.get(0),
    )?)
}

/// Change a user's role, enabled state or password. The last active admin can
/// be neither demoted nor disabled.
pub fn update_user(conn: &Connection, id: i64, role: Option<Role>, disabled: Option<bool>, password: Option<&str>) -> Result<User> {
    let user = get_user(conn, id)?;
    let loses_admin = user.role == Role::Admin
        && !user.disabled
        && (role.is_some_and(|r| r != Role::Admin) || disabled == Some(true));
    if loses_admin && active_admins_other_than(conn, id)? == 0 {
        return Err(AccountError::Conflict("the last administrator must stay an enabled administrator".into()));
    }
    if let Some(p) = password {
        check_password(p)?;
        conn.execute("UPDATE users SET password_hash = ?2 WHERE id = ?1", params![id, hash_password(p)?])?;
        conn.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
    }
    if let Some(r) = role {
        conn.execute("UPDATE users SET role = ?2 WHERE id = ?1", params![id, r.as_str()])?;
    }
    if let Some(d) = disabled {
        conn.execute("UPDATE users SET disabled = ?2 WHERE id = ?1", params![id, d])?;
        if d {
            conn.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
        }
    }
    get_user(conn, id)
}

/// Limit a user to the models the filter `access` finds (a `ModelQuery` as JSON), or give them
/// the whole library again. It goes with a viewer or editor: administrators have all of it.
pub fn set_access(conn: &Connection, id: i64, access: Option<&str>) -> Result<User> {
    if access.is_some() && get_user(conn, id)?.role == Role::Admin {
        return Err(AccountError::Invalid("an administrator has the whole library: give the user another role first".into()));
    }
    conn.execute("UPDATE users SET access = ?2 WHERE id = ?1", params![id, access])?;
    get_user(conn, id)
}

/// Let a viewer or editor download archives, or not. Administrators always may.
pub fn set_can_download(conn: &Connection, id: i64, allowed: bool) -> Result<User> {
    if !allowed && get_user(conn, id)?.role == Role::Admin {
        return Err(AccountError::Invalid("an administrator can always download: give the user another role first".into()));
    }
    conn.execute("UPDATE users SET no_download = ?2 WHERE id = ?1", params![id, !allowed])?;
    get_user(conn, id)
}

/// Delete a user with their sessions and settings; the last administrator stays.
pub fn delete_user(conn: &Connection, id: i64) -> Result<()> {
    let user = get_user(conn, id)?;
    if user.role == Role::Admin && !user.disabled && active_admins_other_than(conn, id)? == 0 {
        return Err(AccountError::Conflict("the last administrator cannot be deleted".into()));
    }
    conn.execute("DELETE FROM users WHERE id = ?1", [id])?;
    Ok(())
}

/// What [`change_own_password`] answers to a wrong current password.
pub const WRONG_CURRENT: &str = "the current password is wrong";

/// Change user `id`'s password, given the current one. Their other sessions end
/// (a session may have leaked: that is why passwords change); `session`'s stays.
pub fn change_own_password(conn: &Connection, id: i64, current: &str, new: &str, session: &str) -> Result<()> {
    let hash: String = conn.query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| r.get(0))?;
    if !verify_password(current, &hash) {
        return Err(AccountError::Invalid(WRONG_CURRENT.into()));
    }
    check_password(new)?;
    conn.execute("UPDATE users SET password_hash = ?2 WHERE id = ?1", params![id, hash_password(new)?])?;
    end_other_sessions(conn, id, session, true)?;
    Ok(())
}

/// End user `id`'s sessions other than `session`, and their compute workers'
/// sessions when `workers`: how many ended.
pub fn end_other_sessions(conn: &Connection, id: i64, session: &str, workers: bool) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND token_hash <> ?2 AND (?3 OR worker = 0)",
        params![id, token_hash(session), workers],
    )?)
}

/// The enabled user with these credentials, if any. Runs a hash check even for
/// unknown names, so timing does not reveal which names exist.
pub fn authenticate(conn: &Connection, name: &str, password: &str) -> Result<Option<User>> {
    let row: Option<(User, String)> = conn
        .query_row(
            &format!("SELECT {USER_COLS}, password_hash FROM users WHERE name = ?1"),
            [name.trim()],
            |r| Ok((user_from_row(r)?, r.get("password_hash")?)),
        )
        .optional()?;
    match row {
        Some((user, hash)) => Ok((verify_password(password, &hash) && !user.disabled).then_some(user)),
        None => {
            let _ = verify_password(password, dummy_hash());
            Ok(None)
        }
    }
}

/// A hash of a random string with the real parameters, for constant-time refusals.
fn dummy_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| {
        let mut bytes = [0u8; 16];
        OsRng.fill_bytes(&mut bytes);
        hash_password(&format!("{bytes:?}")).unwrap_or_default()
    })
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Start a session; returns the token (only its hash is stored). Sessions idle for
/// too long go meanwhile: one is otherwise deleted only when presented again, and
/// a browser that lost its cookie never presents it.
pub fn create_session(conn: &Connection, user_id: i64) -> Result<String> {
    new_session(conn, user_id, false)
}

/// Start a compute worker's session: [`worker_session_user`] accepts it,
/// [`session_user`] (every other route) does not.
pub fn create_worker_session(conn: &Connection, user_id: i64) -> Result<String> {
    new_session(conn, user_id, true)
}

fn new_session(conn: &Connection, user_id: i64, worker: bool) -> Result<String> {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let t = now();
    conn.execute(
        "DELETE FROM sessions WHERE last_used < ?1 OR (worker = 0 AND created_at < ?2)",
        params![t - SESSION_IDLE_SECS, t - SESSION_MAX_SECS],
    )?;
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, last_used, worker) VALUES (?1, ?2, ?3, ?3, ?4)",
        params![token_hash(&token), user_id, t, worker],
    )?;
    Ok(token)
}

/// The enabled user owning a live session (not a compute worker's); refreshes its `last_used`.
pub fn session_user(conn: &Connection, token: &str) -> Result<Option<User>> {
    live_session(conn, token, false)
}

/// [`session_user`], also for a compute worker's session: for the worker connection only.
pub fn worker_session_user(conn: &Connection, token: &str) -> Result<Option<User>> {
    live_session(conn, token, true)
}

fn live_session(conn: &Connection, token: &str, worker_ok: bool) -> Result<Option<User>> {
    let hash = token_hash(token);
    let t = now();
    let row: Option<(User, i64, bool, i64)> = conn
        .query_row(
            "SELECT u.id, u.name, u.role, u.disabled, u.access, u.no_download, s.last_used, s.worker, s.created_at FROM sessions s \
             JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?1",
            [&hash],
            |r| Ok((user_from_row(r)?, r.get("last_used")?, r.get("worker")?, r.get("created_at")?)),
        )
        .optional()?;
    let Some((user, last_used, worker, created_at)) = row else { return Ok(None) };
    if worker && !worker_ok {
        return Ok(None);
    }
    if t - last_used > SESSION_IDLE_SECS || (!worker && t - created_at > SESSION_MAX_SECS) || user.disabled {
        conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [&hash])?;
        return Ok(None);
    }
    if t - last_used > TOUCH_SECS {
        conn.execute("UPDATE sessions SET last_used = ?2 WHERE token_hash = ?1", params![hash, t])?;
    }
    Ok(Some(user))
}

/// Sign a session out.
pub fn end_session(conn: &Connection, token: &str) -> Result<()> {
    conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash(token)])?;
    Ok(())
}

/// A compute worker's session, as listed (never its token).
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct WorkerSession {
    /// Names the session to end it (the hex of its token's hash).
    pub id: String,
    pub user: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds; the session ends after 30 days unused.
    pub last_used: i64,
}

/// The live compute worker sessions: of user `owner`, or every user's (`None`).
pub fn worker_sessions(conn: &Connection, owner: Option<i64>) -> Result<Vec<WorkerSession>> {
    let mut st = conn.prepare(
        "SELECT lower(hex(s.token_hash)), u.name, s.created_at, s.last_used FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.worker = 1 AND s.last_used >= ?1 AND (?2 IS NULL OR s.user_id = ?2) ORDER BY s.created_at",
    )?;
    let rows = st.query_map(params![now() - SESSION_IDLE_SECS, owner], |r| {
        Ok(WorkerSession { id: r.get(0)?, user: r.get(1)?, created_at: r.get(2)?, last_used: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// End the compute worker session `id` (of user `owner`, or anyone's with `None`);
/// false when there is none.
pub fn end_worker_session(conn: &Connection, id: &str, owner: Option<i64>) -> Result<bool> {
    let n = conn.execute(
        "DELETE FROM sessions WHERE worker = 1 AND lower(hex(token_hash)) = lower(?1) AND (?2 IS NULL OR user_id = ?2)",
        params![id, owner],
    )?;
    Ok(n > 0)
}

fn check_key(key: &str) -> Result<()> {
    let ok = !key.is_empty()
        && key.len() <= MAX_NAME
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if ok { Ok(()) } else { Err(AccountError::Invalid("a setting key has 1 to 64 of a-z, A-Z, 0-9, '.', '_', '-'".into())) }
}

/// A user's settings: key → JSON value.
pub fn settings(conn: &Connection, user_id: i64) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut st = conn.prepare("SELECT key, value FROM user_settings WHERE user_id = ?1 ORDER BY key")?;
    let rows = st.query_map([user_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = serde_json::Map::new();
    for row in rows {
        let (k, v) = row?;
        out.insert(k, serde_json::from_str(&v).unwrap_or(serde_json::Value::Null));
    }
    Ok(out)
}

/// Store one of a user's settings.
pub fn set_setting(conn: &Connection, user_id: i64, key: &str, value: &serde_json::Value) -> Result<()> {
    check_key(key)?;
    let text = value.to_string();
    if text.len() > MAX_SETTING_BYTES {
        return Err(AccountError::Invalid(format!("a setting holds at most {MAX_SETTING_BYTES} bytes")));
    }
    // The user's other settings, as the limits count them.
    const OTHERS: &str = "FROM user_settings WHERE user_id = ?1 AND key <> ?2";
    // Checked by the statement that writes, so that changes sent together cannot
    // all pass the limits before any of them is written.
    let written = conn.execute(
        &format!(
            "INSERT INTO user_settings (user_id, key, value) SELECT ?1, ?2, ?3 \
             WHERE (SELECT COUNT(*) {OTHERS}) < ?4 \
               AND (SELECT COALESCE(SUM(LENGTH(CAST(key AS BLOB)) + LENGTH(CAST(value AS BLOB))), 0) {OTHERS}) + ?5 <= ?6 \
             ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value"
        ),
        params![user_id, key, text, MAX_SETTINGS as i64, (key.len() + text.len()) as i64, MAX_SETTINGS_BYTES as i64],
    )?;
    if written > 0 {
        return Ok(());
    }
    let others: i64 = conn.query_row(&format!("SELECT COUNT(*) {OTHERS}"), params![user_id, key], |r| r.get(0))?;
    Err(AccountError::Invalid(if others >= MAX_SETTINGS as i64 {
        format!("you can keep at most {MAX_SETTINGS} settings: remove some first")
    } else {
        format!("your settings can take at most {} MB in all: remove some first", MAX_SETTINGS_BYTES / (1024 * 1024))
    }))
}

/// Forget one of a user's settings.
pub fn delete_setting(conn: &Connection, user_id: i64, key: &str) -> Result<()> {
    check_key(key)?;
    conn.execute("DELETE FROM user_settings WHERE user_id = ?1 AND key = ?2", params![user_id, key])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        ensure_schema(&c).unwrap();
        c
    }

    #[test]
    fn dummy_hash_parses() {
        assert!(PasswordHash::new(dummy_hash()).is_ok());
    }

    #[test]
    fn users_and_authentication() {
        let c = db();
        let admin = create_user(&c, " Alice ", "correct horse", Role::Admin).unwrap();
        assert_eq!(admin.name, "Alice");
        assert_eq!(create_user(&c, "alice", "whatever1", Role::Viewer).unwrap_err(), AccountError::Conflict("the name \"alice\" is taken".into()));
        assert!(matches!(create_user(&c, "bob", "short", Role::Viewer), Err(AccountError::Invalid(_))));
        assert!(matches!(create_user(&c, "", "long enough", Role::Viewer), Err(AccountError::Invalid(_))));
        assert_eq!(authenticate(&c, "ALICE", "correct horse").unwrap().map(|u| u.id), Some(admin.id));
        assert_eq!(authenticate(&c, "alice", "wrong").unwrap(), None);
        assert_eq!(authenticate(&c, "nobody", "correct horse").unwrap(), None);
    }

    #[test]
    fn last_admin_is_protected() {
        let c = db();
        let a = create_user(&c, "a", "password1", Role::Admin).unwrap();
        assert!(matches!(update_user(&c, a.id, Some(Role::Editor), None, None), Err(AccountError::Conflict(_))));
        assert!(matches!(update_user(&c, a.id, None, Some(true), None), Err(AccountError::Conflict(_))));
        assert!(matches!(delete_user(&c, a.id), Err(AccountError::Conflict(_))));
        let b = create_user(&c, "b", "password2", Role::Admin).unwrap();
        assert_eq!(update_user(&c, a.id, Some(Role::Viewer), None, None).unwrap().role, Role::Viewer);
        assert!(matches!(delete_user(&c, b.id), Err(AccountError::Conflict(_))));
        delete_user(&c, a.id).unwrap();
        assert_eq!(list_users(&c).unwrap(), vec![b]);
    }

    #[test]
    fn sessions_expire_and_end_with_password_changes() {
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Editor).unwrap();
        let t = create_session(&c, u.id).unwrap();
        assert_eq!(t.len(), 64);
        assert_eq!(session_user(&c, &t).unwrap(), Some(u.clone()));
        assert_eq!(session_user(&c, "nope").unwrap(), None);
        // A session idle for too long is gone.
        c.execute("UPDATE sessions SET last_used = last_used - ?1", [SESSION_IDLE_SECS + 1]).unwrap();
        assert_eq!(session_user(&c, &t).unwrap(), None);
        // However much it is used, a session ends after its lifetime.
        let t = create_session(&c, u.id).unwrap();
        c.execute("UPDATE sessions SET created_at = created_at - ?1", [SESSION_MAX_SECS + 1]).unwrap();
        assert_eq!(session_user(&c, &t).unwrap(), None);
        // A password change ends the other sessions; the one it came from stays.
        let (t, other, worker) = (create_session(&c, u.id).unwrap(), create_session(&c, u.id).unwrap(), create_worker_session(&c, u.id).unwrap());
        assert!(matches!(change_own_password(&c, u.id, "wrong", "password2", &t), Err(AccountError::Invalid(_))));
        assert!(matches!(change_own_password(&c, u.id, "password1", "short", &t), Err(AccountError::Invalid(_))));
        assert_eq!(session_user(&c, &other).unwrap(), Some(u.clone()), "a refused change ends nothing");
        change_own_password(&c, u.id, "password1", "password2", &t).unwrap();
        assert_eq!(session_user(&c, &t).unwrap(), Some(u.clone()), "this session stays");
        assert_eq!(session_user(&c, &other).unwrap(), None, "a password change ends the other sessions");
        assert_eq!(worker_session_user(&c, &worker).unwrap(), None, "compute workers' too");
        assert!(authenticate(&c, "u", "password2").unwrap().is_some());
        let (other, worker) = (create_session(&c, u.id).unwrap(), create_worker_session(&c, u.id).unwrap());
        assert_eq!(end_other_sessions(&c, u.id, &t, false).unwrap(), 1);
        assert_eq!(session_user(&c, &other).unwrap(), None);
        assert_eq!(worker_session_user(&c, &worker).unwrap(), Some(u.clone()), "compute workers keep theirs");
        assert_eq!(end_other_sessions(&c, u.id, &t, true).unwrap(), 1);
        assert_eq!(worker_session_user(&c, &worker).unwrap(), None);
        assert_eq!(session_user(&c, &t).unwrap(), Some(u.clone()));
        let t = create_session(&c, u.id).unwrap();
        update_user(&c, u.id, None, Some(true), None).unwrap();
        assert_eq!(session_user(&c, &t).unwrap(), None, "disabling ends sessions");
        assert_eq!(authenticate(&c, "u", "password2").unwrap(), None, "disabled users cannot log in");
    }

    /// A compute worker stays connected for months: its session ends when idle only.
    #[test]
    fn worker_sessions_have_no_lifetime() {
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Editor).unwrap();
        let w = create_worker_session(&c, u.id).unwrap();
        c.execute("UPDATE sessions SET created_at = created_at - ?1", [SESSION_MAX_SECS + 1]).unwrap();
        create_session(&c, u.id).unwrap();
        assert_eq!(worker_session_user(&c, &w).unwrap(), Some(u));
    }

    #[test]
    fn worker_sessions_open_only_the_worker_connection() {
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Editor).unwrap();
        let v = create_user(&c, "v", "password1", Role::Editor).unwrap();
        let w = create_worker_session(&c, u.id).unwrap();
        let s = create_session(&c, u.id).unwrap();
        assert_eq!(session_user(&c, &w).unwrap(), None, "not for other routes");
        assert_eq!(worker_session_user(&c, &w).unwrap(), Some(u.clone()));
        assert_eq!(worker_session_user(&c, &s).unwrap(), Some(u.clone()), "an ordinary session still connects a worker");
        let listed = worker_sessions(&c, Some(u.id)).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].user, "u");
        assert!(worker_sessions(&c, Some(v.id)).unwrap().is_empty());
        assert!(!end_worker_session(&c, &listed[0].id, Some(v.id)).unwrap(), "not another user's");
        assert!(end_worker_session(&c, &listed[0].id.to_uppercase(), None).unwrap());
        assert_eq!(worker_session_user(&c, &w).unwrap(), None);
        assert!(!end_worker_session(&c, &listed[0].id, None).unwrap());
    }

    #[test]
    fn idle_sessions_go_when_another_starts() {
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Editor).unwrap();
        let (old, recent, aged) = (create_session(&c, u.id).unwrap(), create_session(&c, u.id).unwrap(), create_session(&c, u.id).unwrap());
        c.execute("UPDATE sessions SET last_used = last_used - ?1 WHERE token_hash = ?2", params![SESSION_IDLE_SECS + 1, token_hash(&old)]).unwrap();
        c.execute("UPDATE sessions SET created_at = created_at - ?1 WHERE token_hash = ?2", params![SESSION_MAX_SECS + 1, token_hash(&aged)]).unwrap();
        create_session(&c, u.id).unwrap();
        let count = |token: &str| -> i64 { c.query_row("SELECT count(*) FROM sessions WHERE token_hash = ?1", [token_hash(token)], |r| r.get(0)).unwrap() };
        assert_eq!((count(&old), count(&recent), count(&aged)), (0, 1, 0), "never presented again, idle or aged ones are gone anyway");
    }

    #[test]
    fn settings_round_trip() {
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Viewer).unwrap();
        set_setting(&c, u.id, "table.columns", &serde_json::json!(["title", "creator"])).unwrap();
        set_setting(&c, u.id, "theme", &serde_json::json!("dark")).unwrap();
        set_setting(&c, u.id, "theme", &serde_json::json!("light")).unwrap();
        let s = settings(&c, u.id).unwrap();
        assert_eq!(s["theme"], "light");
        assert_eq!(s["table.columns"][1], "creator");
        delete_setting(&c, u.id, "theme").unwrap();
        assert!(!settings(&c, u.id).unwrap().contains_key("theme"));
        assert!(matches!(set_setting(&c, u.id, "bad key", &serde_json::json!(1)), Err(AccountError::Invalid(_))));
        let big = serde_json::json!("x".repeat(MAX_SETTING_BYTES));
        assert!(matches!(set_setting(&c, u.id, "big", &big), Err(AccountError::Invalid(_))));
    }

    #[test]
    fn settings_are_limited_per_user() {
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Viewer).unwrap();
        let other = create_user(&c, "o", "password1", Role::Viewer).unwrap();
        let invalid = |r: Result<()>| match r {
            Err(AccountError::Invalid(m)) => m,
            other => panic!("{other:?}"),
        };
        // So many keys: then only those already kept change.
        set_setting(&c, u.id, "table.columns", &serde_json::json!(["title"])).unwrap();
        for i in 1..MAX_SETTINGS {
            set_setting(&c, u.id, &format!("k{i}"), &serde_json::json!(i)).unwrap();
        }
        assert!(invalid(set_setting(&c, u.id, "one.more", &serde_json::json!(1))).contains("at most 200 settings"));
        set_setting(&c, u.id, "table.columns", &serde_json::json!(["title", "creator"])).unwrap();
        set_setting(&c, other.id, "one.more", &serde_json::json!(1)).expect("each user has their own");
        delete_setting(&c, u.id, "k1").unwrap();
        set_setting(&c, u.id, "one.more", &serde_json::json!(1)).unwrap();

        // So many bytes in all, counted in bytes (not characters), the key's too.
        let c = db();
        let u = create_user(&c, "u", "password1", Role::Viewer).unwrap();
        let value = serde_json::json!("é".repeat(MAX_SETTING_BYTES / 2 - 1)); // 64 KiB with its quotes
        assert_eq!(value.to_string().len(), MAX_SETTING_BYTES);
        let fits = MAX_SETTINGS_BYTES / (MAX_SETTING_BYTES + 3);
        for i in 0..fits {
            set_setting(&c, u.id, &format!("v{i:02}"), &value).unwrap();
        }
        assert!(invalid(set_setting(&c, u.id, "v99", &value)).contains("2 MB"));
        set_setting(&c, u.id, "v00", &value).expect("a setting kept may change within the limit");
        set_setting(&c, u.id, "v00", &serde_json::json!(1)).unwrap();
        set_setting(&c, u.id, "v99", &value).expect("room again");
    }
}
