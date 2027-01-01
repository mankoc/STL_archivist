//! Accounts over HTTP: setup, sign-in, roles, administration, settings.

use axum::http::{StatusCode, header};
use crate::common::{LOCAL, REMOTE, call, empty_library, library_with, request, send_from};
use serde_json::json;
use stl_server::AppState;
use stl_server::accounts::Role;

#[tokio::test]
async fn first_run_setup_only_from_the_server_machine() {
    let lib = empty_library();
    let s = &lib.state;
    let v = call(s, "GET", "/api/auth/status", None, None).await.json();
    assert_eq!(v["setup_required"], true);
    assert_eq!(v["user"], json!(null));

    let body = json!({"name": "root", "password": "long password"});
    let r = send_from(s, REMOTE, request("POST", "/api/auth/setup", None, Some(body.clone()))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "remote peer");
    let mut proxied = request("POST", "/api/auth/setup", None, Some(body.clone()));
    proxied.headers_mut().insert("x-forwarded-for", "192.0.2.7".parse().unwrap());
    assert_eq!(send_from(s, LOCAL, proxied).await.status, StatusCode::FORBIDDEN, "through a proxy");
    // DNS rebinding: another site's name resolved to this machine.
    let mut rebound = request("POST", "/api/auth/setup", None, Some(body.clone()));
    rebound.headers_mut().insert(header::HOST, "rebind.example:8770".parse().unwrap());
    rebound.headers_mut().insert("x-requested-with", "stl".parse().unwrap());
    assert_eq!(send_from(s, LOCAL, rebound).await.status, StatusCode::FORBIDDEN, "a rebound name");
    assert_eq!(call(s, "GET", "/api/auth/status", None, None).await.json()["setup_required"], true, "nothing was created");

    let mut req = request("POST", "/api/auth/setup", None, Some(body.clone()));
    req.headers_mut().insert(header::HOST, "127.0.0.1:8770".parse().unwrap());
    let r = send_from(s, LOCAL, req).await;
    assert_eq!(r.status, StatusCode::OK);
    let token = r.json()["token"].as_str().unwrap().to_string();
    assert_eq!(r.json()["user"]["role"], "admin");
    let cookie = r.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with(&format!("stl_session={token};")) && cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));

    assert_eq!(call(s, "POST", "/api/auth/setup", None, Some(body)).await.status, StatusCode::CONFLICT, "only once");
    let v = call(s, "GET", "/api/auth/status", Some(&token), None).await.json();
    assert_eq!((v["setup_required"].clone(), v["user"]["name"].clone()), (json!(false), json!("root")));
}

#[tokio::test]
async fn login_logout_and_cookies() {
    let lib = empty_library();
    let s = &lib.state;
    lib.user("alice", Role::Editor);
    let r = call(s, "POST", "/api/auth/login", None, Some(json!({"name": "Alice", "password": "password123"}))).await;
    assert_eq!(r.status, StatusCode::OK);
    let token = r.json()["token"].as_str().unwrap().to_string();

    // The cookie alone authenticates (what the web client uses).
    let mut req = request("GET", "/api/system/info", None, None);
    req.headers_mut().insert(header::COOKIE, format!("theme=dark; stl_session={token}").parse().unwrap());
    assert_eq!(send_from(s, LOCAL, req).await.status, StatusCode::OK);

    let r = call(s, "POST", "/api/auth/logout", Some(&token), None).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(r.headers[header::SET_COOKIE].to_str().unwrap().contains("Max-Age=0"));
    assert_eq!(call(s, "GET", "/api/system/info", Some(&token), None).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn repeated_failures_lock_the_name_out() {
    let lib = empty_library();
    let s = &lib.state;
    lib.user("bob", Role::Viewer);
    for _ in 0..5 {
        let r = call(s, "POST", "/api/auth/login", None, Some(json!({"name": "bob", "password": "wrong-password"}))).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
        assert_eq!(r.json()["error"], "wrong name or password");
    }
    let r = call(s, "POST", "/api/auth/login", None, Some(json!({"name": "BOB", "password": "password123"}))).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "locked out even with the right password");
    let r = call(s, "POST", "/api/auth/login", None, Some(json!({"name": "nobody", "password": "password123"}))).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "other names are unaffected");
    // Only at that address: the name's owner still signs in from another one.
    let r = send_from(s, REMOTE, request("POST", "/api/auth/login", None, Some(json!({"name": "bob", "password": "password123"})))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    let r = call(s, "POST", "/api/auth/login", None, Some(json!({"name": "bob", "password": "password123"}))).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "still locked out where the failures came from");
}

/// Behind a trusted proxy, failures count against the client address it
/// forwarded; a forwarded address from anyone else counts for nothing.
#[tokio::test]
async fn failures_count_per_forwarded_address_behind_a_trusted_proxy() {
    let login = |password: &str, forwarded: &str| {
        let mut req = request("POST", "/api/auth/login", None, Some(json!({"name": "bob", "password": password})));
        req.headers_mut().insert("x-forwarded-for", forwarded.parse().unwrap());
        req
    };
    let lib = library_with(|c| c.trusted_proxies = vec!["127.0.0.0/8".parse().unwrap()]);
    lib.user("bob", Role::Viewer);
    for _ in 0..5 {
        assert_eq!(send_from(&lib.state, LOCAL, login("wrong-password", "198.51.100.1")).await.status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(send_from(&lib.state, LOCAL, login("password123", "198.51.100.1")).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(send_from(&lib.state, LOCAL, login("password123", "198.51.100.2")).await.status, StatusCode::OK, "another client of the proxy");
    let r = send_from(&lib.state, REMOTE, login("password123", "198.51.100.1")).await;
    assert_eq!(r.status, StatusCode::OK, "a peer that is no proxy counts as itself");

    let lib = empty_library();
    lib.user("bob", Role::Viewer);
    for _ in 0..5 {
        send_from(&lib.state, LOCAL, login("wrong-password", "198.51.100.1")).await;
    }
    let r = send_from(&lib.state, LOCAL, login("password123", "198.51.100.2")).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS, "no trusted proxy: the peer's address counts");
}

/// Attempts sent together all passed the lockout check before the first of them failed,
/// so the lockout counted nothing: the check is made again when a password check may run.
#[tokio::test(flavor = "multi_thread")]
async fn attempts_sent_together_do_not_pass_the_lockout() {
    let lib = empty_library();
    lib.user("eve", Role::Viewer);
    let attempts: Vec<_> = (0..16)
        .map(|_| {
            let s = lib.state.clone();
            tokio::spawn(async move { call(&s, "POST", "/api/auth/login", None, Some(json!({"name": "eve", "password": "wrong-password"}))).await.status })
        })
        .collect();
    let mut checked = 0;
    for a in attempts {
        match a.await.unwrap() {
            StatusCode::UNAUTHORIZED => checked += 1,
            StatusCode::TOO_MANY_REQUESTS => {}
            other => panic!("{other}"),
        }
    }
    // Five failures lock the name out; the checks already running then (three at most,
    // with four at a time) still finish.
    assert!((5..=8).contains(&checked), "{checked} of 16 passwords were checked");
}

/// Made-up names from one address take half of the server's password checks at most: other
/// addresses, and names that signed in at that one, still get theirs.
#[tokio::test(flavor = "multi_thread")]
async fn one_address_cannot_take_every_password_check() {
    let lib = empty_library();
    let s = &lib.state;
    lib.user("ann", Role::Viewer);
    lib.user("bob", Role::Viewer);
    let login = |name: &str| request("POST", "/api/auth/login", None, Some(json!({"name": name, "password": "password123"})));
    assert_eq!(send_from(s, LOCAL, login("ann")).await.status, StatusCode::OK);

    let here = "127.0.0.1".parse().unwrap();
    let mut held = vec![];
    for name in ["guess1", "guess2"] {
        let (_, attempt) = s.logins.begin(name, here, stl_server::auth::now_ms()).ok().unwrap();
        let place = attempt.place().await.unwrap();
        held.push((s.password_checks.acquire().await.unwrap(), place, attempt));
    }
    let soon = std::time::Duration::from_secs(1);
    assert!(tokio::time::timeout(soon, send_from(s, LOCAL, login("bob"))).await.is_err(), "a third check there waits");
    assert_eq!(send_from(s, REMOTE, login("bob")).await.status, StatusCode::OK, "another address");
    assert_eq!(send_from(s, LOCAL, login("ann")).await.status, StatusCode::OK, "a name that signed in there");
    held.pop();
    assert_eq!(send_from(s, LOCAL, login("bob")).await.status, StatusCode::OK, "one ended");
}

/// A client that hangs up does not end its password check, which keeps its place until then:
/// else any number of them could run at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_password_check_keeps_its_place_when_the_client_hangs_up() {
    let lib = empty_library();
    let s = &lib.state;
    lib.user("ann", Role::Viewer);
    // The sign-in cannot end while another write goes on.
    let (writing, is_writing) = std::sync::mpsc::channel();
    let (end, ended) = std::sync::mpsc::channel::<()>();
    let state = s.clone();
    let writer = std::thread::spawn(move || {
        state.accounts.with_tx(|_| {
            writing.send(()).unwrap();
            ended.recv().unwrap();
            Ok::<_, rusqlite::Error>(())
        })
    });
    is_writing.recv().unwrap();
    let login = request("POST", "/api/auth/login", None, Some(json!({"name": "ann", "password": "password123"})));
    assert!(tokio::time::timeout(std::time::Duration::from_millis(500), send_from(s, LOCAL, login)).await.is_err(), "it waits");
    assert_eq!(s.password_checks.available_permits(), 3, "the client is gone, its check is not");
    end.send(()).unwrap();
    writer.join().unwrap().unwrap();
    for _ in 0..200 {
        if s.password_checks.available_permits() == 4 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the check ended and its place is still taken");
}

/// Wrong passwords count towards the lockout also when the client does not wait for the answer.
#[tokio::test(flavor = "multi_thread")]
async fn guesses_count_when_the_client_hangs_up() {
    let lib = empty_library();
    lib.user("ann", Role::Viewer);
    let s = &lib.state;
    for _ in 0..5 {
        let guess = request("POST", "/api/auth/login", None, Some(json!({"name": "ann", "password": "wrong"})));
        let _ = tokio::time::timeout(std::time::Duration::from_millis(1), send_from(s, LOCAL, guess)).await;
    }
    for _ in 0..200 {
        if s.logins.locked_for("ann", "127.0.0.1".parse().unwrap(), stl_server::auth::now_ms()).is_some() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("never locked out");
}

/// A user keeps at most 200 settings (2 MB in all), also when the changes come
/// together: the limit is checked by the write itself.
#[tokio::test(flavor = "multi_thread")]
async fn settings_are_limited_per_user() {
    let lib = empty_library();
    let token = lib.user("mia", Role::Viewer);
    for i in 0..195 {
        let r = call(&lib.state, "PUT", &format!("/api/me/settings/k{i}"), Some(&token), Some(json!(i))).await;
        assert_eq!(r.status, StatusCode::NO_CONTENT);
    }
    let puts: Vec<_> = (0..20)
        .map(|i| {
            let (s, token) = (lib.state.clone(), token.clone());
            tokio::spawn(async move { call(&s, "PUT", &format!("/api/me/settings/more{i}"), Some(&token), Some(json!(i))).await })
        })
        .collect();
    let mut stored = 0;
    for p in puts {
        let r = p.await.unwrap();
        match r.status {
            StatusCode::NO_CONTENT => stored += 1,
            StatusCode::BAD_REQUEST => assert!(r.json()["error"].as_str().unwrap().contains("at most 200 settings"), "{:?}", r.json()),
            other => panic!("{other}: {:?}", r.json()),
        }
    }
    assert_eq!(stored, 5, "exactly up to the limit");
    let all = call(&lib.state, "GET", "/api/me/settings", Some(&token), None).await.json();
    assert_eq!(all.as_object().unwrap().len(), 200);
    // A setting kept still changes, and a removed one makes room.
    assert_eq!(call(&lib.state, "PUT", "/api/me/settings/k0", Some(&token), Some(json!("zero"))).await.status, StatusCode::NO_CONTENT);
    assert_eq!(call(&lib.state, "DELETE", "/api/me/settings/k1", Some(&token), None).await.status, StatusCode::NO_CONTENT);
    assert_eq!(call(&lib.state, "PUT", "/api/me/settings/last", Some(&token), Some(json!(1))).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn only_admins_manage_users() {
    let lib = empty_library();
    let s = &lib.state;
    let admin = lib.user("admin", Role::Admin);
    let editor = lib.user("ed", Role::Editor);
    let new = json!({"name": "vic", "password": "password456", "role": "viewer"});

    assert_eq!(call(s, "GET", "/api/users", Some(&editor), None).await.status, StatusCode::FORBIDDEN);
    assert_eq!(call(s, "POST", "/api/users", Some(&editor), Some(new.clone())).await.status, StatusCode::FORBIDDEN);

    let r = call(s, "POST", "/api/users", Some(&admin), Some(new.clone())).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let vic = r.json()["id"].as_i64().unwrap();
    assert_eq!(call(s, "POST", "/api/users", Some(&admin), Some(new)).await.status, StatusCode::CONFLICT);
    let bad = json!({"name": "x", "password": "short", "role": "viewer"});
    assert_eq!(call(s, "POST", "/api/users", Some(&admin), Some(bad)).await.status, StatusCode::BAD_REQUEST);
    let bad_role = json!({"name": "y", "password": "password456", "role": "owner"});
    assert!(call(s, "POST", "/api/users", Some(&admin), Some(bad_role)).await.status.is_client_error());

    let names: Vec<String> = call(s, "GET", "/api/users", Some(&admin), None).await.json().as_array().unwrap()
        .iter().map(|u| u["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["admin", "ed", "vic"]);

    // Promote, disable (ends sessions), delete.
    let r = call(s, "PATCH", &format!("/api/users/{vic}"), Some(&admin), Some(json!({"role": "editor"}))).await;
    assert_eq!(r.json()["role"], "editor");
    let vic_token = call(s, "POST", "/api/auth/login", None, Some(json!({"name": "vic", "password": "password456"})))
        .await.json()["token"].as_str().unwrap().to_string();
    call(s, "PATCH", &format!("/api/users/{vic}"), Some(&admin), Some(json!({"disabled": true}))).await;
    assert_eq!(call(s, "GET", "/api/system/info", Some(&vic_token), None).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(call(s, "DELETE", &format!("/api/users/{vic}"), Some(&admin), None).await.status, StatusCode::NO_CONTENT);
    assert_eq!(call(s, "DELETE", &format!("/api/users/{vic}"), Some(&admin), None).await.status, StatusCode::NOT_FOUND);

    // The last administrator stays.
    let admin_id = call(s, "GET", "/api/auth/status", Some(&admin), None).await.json()["user"]["id"].as_i64().unwrap();
    let r = call(s, "PATCH", &format!("/api/users/{admin_id}"), Some(&admin), Some(json!({"role": "viewer"}))).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(call(s, "DELETE", &format!("/api/users/{admin_id}"), Some(&admin), None).await.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn own_password_and_settings() {
    let lib = empty_library();
    let s = &lib.state;
    let token = lib.user("carol", Role::Viewer);

    let r = call(s, "PUT", "/api/me/settings/table.columns", Some(&token), Some(json!(["title", "tags"]))).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    call(s, "PUT", "/api/me/settings/theme", Some(&token), Some(json!("dark"))).await;
    let v = call(s, "GET", "/api/me/settings", Some(&token), None).await.json();
    assert_eq!(v, json!({"table.columns": ["title", "tags"], "theme": "dark"}));
    call(s, "DELETE", "/api/me/settings/theme", Some(&token), None).await;
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&token), None).await.json(), json!({"table.columns": ["title", "tags"]}));
    assert_eq!(call(s, "PUT", "/api/me/settings/bad%20key", Some(&token), Some(json!(1))).await.status, StatusCode::BAD_REQUEST);

    // Another user's settings are separate.
    let other = lib.user("dave", Role::Viewer);
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&other), None).await.json(), json!({}));

    let wrong = json!({"current": "nope", "new": "brand new password"});
    assert_eq!(call(s, "PUT", "/api/auth/password", Some(&token), Some(wrong.clone())).await.status, StatusCode::BAD_REQUEST);
    // Guessing the current password locks the name out, as failed sign-ins do.
    let mut last = StatusCode::OK;
    for _ in 0..6 {
        last = call(s, "PUT", "/api/auth/password", Some(&token), Some(wrong.clone())).await.status;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    lib.state.logins.succeeded("carol", "127.0.0.1".parse().unwrap(), stl_server::auth::now_ms());
    let elsewhere = sign_in(s, "carol", "password123").await;
    let ok = json!({"current": "password123", "new": "brand new password"});
    let r = call(s, "PUT", "/api/auth/password", Some(&token), Some(ok)).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert!(!r.headers.contains_key(header::SET_COOKIE), "the cookie stays");
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&token), None).await.status, StatusCode::OK, "this session stays");
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&elsewhere), None).await.status, StatusCode::UNAUTHORIZED, "the others end");
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&other), None).await.status, StatusCode::OK, "another user's stay");
    sign_in(s, "carol", "brand new password").await;
}

async fn sign_in(s: &AppState, name: &str, password: &str) -> String {
    let r = call(s, "POST", "/api/auth/login", None, Some(json!({"name": name, "password": password}))).await;
    assert_eq!(r.status, StatusCode::OK);
    r.json()["token"].as_str().unwrap().to_string()
}

/// "Sign out everywhere else" ends the user's other sign-ins and keeps the one
/// that asked, and compute workers' sessions (they have their own list).
#[tokio::test]
async fn logout_others_keeps_this_session() {
    use stl_server::accounts;
    let lib = empty_library();
    let s = &lib.state;
    let token = lib.user("hana", Role::Editor);
    let id = s.accounts.with(|c| accounts::session_user(c, &token)).unwrap().unwrap().id;
    let (browser, worker) = (sign_in(s, "hana", "password123").await, s.accounts.with(|c| accounts::create_worker_session(c, id)).unwrap());
    let other = lib.user("ivan", Role::Viewer);
    assert_eq!(call(s, "POST", "/api/auth/logout-others", None, None).await.status, StatusCode::UNAUTHORIZED);

    let r = call(s, "POST", "/api/auth/logout-others", Some(&token), None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json(), json!({"ended": 1}));
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&token), None).await.status, StatusCode::OK);
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&browser), None).await.status, StatusCode::UNAUTHORIZED);
    assert!(s.accounts.with(|c| accounts::worker_session_user(c, &worker)).unwrap().is_some(), "compute workers stay");
    assert_eq!(call(s, "GET", "/api/me/settings", Some(&other), None).await.status, StatusCode::OK, "another user's stays");
    assert_eq!(call(s, "POST", "/api/auth/logout-others", Some(&token), None).await.json(), json!({"ended": 0}));
}

/// Long-lived connections check their session again: a demoted, disabled or
/// signed-out user loses them.
#[tokio::test]
async fn long_connections_follow_account_changes() {
    use stl_server::{accounts, auth::still_allowed};
    let lib = empty_library();
    let s = &lib.state;
    let token = lib.user("erin", Role::Editor);
    let id = s.accounts.with(|c| accounts::session_user(c, &token)).unwrap().unwrap().id;
    assert!(still_allowed(s, &token, Role::Editor).await.is_some());
    s.accounts.with(|c| accounts::update_user(c, id, Some(Role::Viewer), None, None)).unwrap();
    assert!(still_allowed(s, &token, Role::Editor).await.is_none(), "demoted: no more worker");
    assert!(still_allowed(s, &token, Role::Viewer).await.is_some(), "but still events");
    s.accounts.with(|c| accounts::update_user(c, id, None, Some(true), None)).unwrap();
    assert!(still_allowed(s, &token, Role::Viewer).await.is_none(), "disabled");
    let other = lib.user("fay", Role::Viewer);
    s.accounts.with(|c| accounts::end_session(c, &other)).unwrap();
    assert!(still_allowed(s, &other, Role::Viewer).await.is_none(), "signed out");
}

/// A change made with the session cookie needs the web client's header, which no
/// other site can send; reads and bearer tokens do not.
#[tokio::test]
async fn cookie_changes_need_the_client_header() {
    let lib = empty_library();
    let s = &lib.state;
    let token = lib.user("gus", Role::Viewer);
    let with_cookie = |method: &str, uri: &str, client: bool| {
        let mut b = axum::http::Request::builder().method(method).uri(uri).header(header::COOKIE, format!("stl_session={token}"));
        if client {
            b = b.header("X-Requested-With", "stl-web");
        }
        b.header(header::CONTENT_TYPE, "application/json").body(axum::body::Body::from(r#""dark""#)).unwrap()
    };
    let put = "/api/me/settings/theme";
    assert_eq!(send_from(s, LOCAL, with_cookie("PUT", put, false)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(send_from(s, LOCAL, with_cookie("PUT", put, true)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(send_from(s, LOCAL, with_cookie("GET", "/api/me/settings", false)).await.status, StatusCode::OK, "reads need nothing");
    assert_eq!(call(s, "PUT", put, Some(&token), Some(json!("light"))).await.status, StatusCode::NO_CONTENT, "nor bearer tokens");
}

const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn local_request(secret: &str, host: &str) -> axum::http::Request<axum::body::Body> {
    axum::http::Request::builder()
        .uri(format!("/api/auth/local?secret={secret}"))
        .header(header::HOST, host)
        .body(axum::body::Body::empty())
        .unwrap()
}

#[tokio::test]
async fn the_desktop_signs_in_once_with_its_secret() {
    let lib = library_with(|c| c.local_secret = Some(stl_server::config::Secret(SECRET.into())));
    // Not from another machine, not through a proxy, not for another host name, not a wrong secret.
    let r = send_from(&lib.state, "192.168.1.5:5000", local_request(SECRET, "127.0.0.1:8770")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let mut proxied = local_request(SECRET, "127.0.0.1:8770");
    proxied.headers_mut().insert("x-forwarded-for", "203.0.113.9".parse().unwrap());
    assert_eq!(send_from(&lib.state, "127.0.0.1:5000", proxied).await.status, StatusCode::FORBIDDEN);
    let r = send_from(&lib.state, "127.0.0.1:5000", local_request(SECRET, "evil.example:8770")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let wrong = SECRET.replace('0', "1");
    assert_eq!(send_from(&lib.state, "127.0.0.1:5000", local_request(&wrong, "127.0.0.1:8770")).await.status, StatusCode::FORBIDDEN);

    // The right one: a session of the local administrator, and back to the web client.
    let r = send_from(&lib.state, "127.0.0.1:5000", local_request(SECRET, "127.0.0.1:8770")).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(r.headers[header::LOCATION], "/");
    let cookie = r.headers[header::SET_COOKIE].to_str().unwrap().to_string();
    let token = cookie.split(';').next().unwrap().trim_start_matches("stl_session=").to_string();
    let me = call(&lib.state, "GET", "/api/auth/status", Some(&token), None).await.json();
    assert_eq!(me["user"]["name"], "local");
    assert_eq!(me["user"]["role"], "admin");

    // Once per start.
    let again = send_from(&lib.state, "127.0.0.1:5000", local_request(SECRET, "localhost:8770")).await;
    assert_eq!(again.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn without_a_secret_there_is_no_local_sign_in() {
    let lib = empty_library();
    let r = send_from(&lib.state, "127.0.0.1:5000", local_request(SECRET, "127.0.0.1:8770")).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let status = call(&lib.state, "GET", "/api/auth/status", None, None).await.json();
    assert_eq!(status["setup_required"], true, "no account was made");
}
