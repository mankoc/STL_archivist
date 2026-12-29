//! `stl-server health` (Docker's health check) against a served library.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::common;

#[tokio::test(flavor = "multi_thread")]
async fn health_answers_for_a_running_server_and_fails_without_one() {
    let lib = common::empty_library();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let served = tokio::spawn(stl_server::serve(listener, stl_server::app(lib.state.clone()), stop.clone(), Duration::from_secs(5)));
    let bind = format!("0.0.0.0:{}", addr.port());
    let ok = tokio::task::spawn_blocking(move || stl_server::health::cli(&["--bind".into(), bind])).await.unwrap();
    assert_eq!(ok, Ok(()));
    stop.cancel();
    served.await.unwrap();
    // Nothing listens there any more.
    let url = format!("http://{addr}");
    let down = tokio::task::spawn_blocking(move || stl_server::health::cli(&["--url".into(), url])).await.unwrap();
    assert!(down.is_err());
    assert!(stl_server::health::cli(&["--what".into()]).is_err());
}
