//! `stl_server::serve`: requests carry the client's address, a client that is slow to send
//! its headers or idles between requests is cut off, and stopping lets requests finish.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ConnectInfo;
use axum::routing::get;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

async fn start(timeout: Duration) -> (SocketAddr, CancellationToken, tokio::task::JoinHandle<()>) {
    start_with(timeout, Arc::new(Notify::new())).await
}

/// `asked`: told when a request for `/slow` has arrived.
async fn start_with(timeout: Duration, asked: Arc<Notify>) -> (SocketAddr, CancellationToken, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/who", get(|ConnectInfo(addr): ConnectInfo<SocketAddr>| async move { addr.ip().to_string() }))
        .route("/slow", get(async move || {
            asked.notify_one();
            tokio::time::sleep(Duration::from_millis(300)).await;
            "done"
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let served = tokio::spawn(stl_server::serve(listener, app, stop.clone(), timeout));
    (addr, stop, served)
}

/// Send `raw` and read until the server closes the connection (or 5 s pass).
fn exchange(addr: SocketAddr, raw: &[u8]) -> (String, Duration) {
    let started = Instant::now();
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(raw).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    (String::from_utf8_lossy(&out).into_owned(), started.elapsed())
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_are_served_with_the_client_address() {
    let (addr, stop, served) = start(Duration::from_secs(5)).await;
    let (reply, _) = tokio::task::spawn_blocking(move || exchange(addr, b"GET /who HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200") && reply.ends_with("127.0.0.1"), "{reply}");
    stop.cancel();
    served.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_and_idle_clients_are_cut_off() {
    let (addr, stop, served) = start(Duration::from_millis(500)).await;
    // Half a request, never finished.
    let (reply, took) = tokio::task::spawn_blocking(move || exchange(addr, b"GET /who HTTP/1.1\r\nHost: x\r\n")).await.unwrap();
    assert!(took < Duration::from_secs(3), "closed after {took:?}: {reply}");
    assert!(!reply.contains("127.0.0.1"), "{reply}");
    // A whole request on a kept-alive connection, then nothing.
    let (reply, took) = tokio::task::spawn_blocking(move || exchange(addr, b"GET /who HTTP/1.1\r\nHost: x\r\n\r\n")).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(took < Duration::from_secs(3), "the idle connection closed after {took:?}");
    stop.cancel();
    served.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_lets_a_running_request_finish() {
    let asked = Arc::new(Notify::new());
    let (addr, stop, served) = start_with(Duration::from_secs(5), Arc::clone(&asked)).await;
    let request = tokio::task::spawn_blocking(move || exchange(addr, b"GET /slow HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"));
    asked.notified().await;
    stop.cancel();
    let (reply, _) = request.await.unwrap();
    assert!(reply.ends_with("done"), "{reply}");
    tokio::time::timeout(Duration::from_secs(3), served).await.expect("serve returns once its connections end").unwrap();
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err(), "no longer listening");
}
