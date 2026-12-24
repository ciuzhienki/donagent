//! Runs the relay with a small echo server behind its socket.
#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::{
    io::{Read as _, Write as _},
    net::{Shutdown, TcpListener},
    os::unix::net::UnixListener,
    process::Command,
    thread,
};

fn relay() -> Command {
    Command::new(env!("CARGO_BIN_EXE_donagent-relay"))
}

/// A port that was free a moment ago.
fn port() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port().to_string()
}

#[test]
fn a_command_reaches_the_socket_through_the_port() {
    let home = std::env::temp_dir().join(format!("donagent-relay-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let socket = home.join("socket");
    std::fs::remove_file(&socket).ok();
    let listener = UnixListener::bind(&socket).unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            stream
                .write_all(format!("got {}", text.to_uppercase()).as_bytes())
                .unwrap();
            stream.shutdown(Shutdown::Both).ok();
        }
    });
    let port = port();
    // The server answers after the end of the request, so both directions have to close on their own.
    let script = r#"import socket, sys
with socket.create_connection(("127.0.0.1", int(sys.argv[1]))) as s:
    s.sendall(b"hello")
    s.shutdown(socket.SHUT_WR)
    print(s.makefile().read())
sys.exit(7)"#;
    let output = relay()
        .arg(&socket)
        .arg(&port)
        .args(["python3", "-c", script, &port])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "got HELLO\n");
    assert_eq!(output.status.code(), Some(7));
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_relay_that_cannot_work_says_why() {
    for (arguments, reason) in [
        (vec!["socket"], "usage"),
        (vec!["socket", "many", "true"], "invalid digit"),
        (vec!["socket", "0", "/nowhere/program"], "No such file"),
    ] {
        let output = relay().args(&arguments).output().unwrap();
        assert!(!output.status.success());
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains(reason), "{text}");
    }
}
