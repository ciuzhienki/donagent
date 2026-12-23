//! Runs a command that reaches a Unix socket through a local port. The container of an agent has no network, so the socket of the proxy is its only way out. This program has no dependencies, so it links into one static file that works in any image.
#![forbid(unsafe_code)]

use std::{
    env,
    error::Error,
    io,
    net::{Shutdown, TcpListener, TcpStream},
    os::unix::net::UnixStream,
    process::{Command, ExitCode, Stdio},
    thread,
};

/// Copies both ways until both sides have ended.
fn join(local: &TcpStream, remote: &UnixStream) -> io::Result<()> {
    thread::scope(|scope| {
        scope.spawn(|| {
            io::copy(&mut &*local, &mut &*remote).ok();
            remote.shutdown(Shutdown::Write).ok();
        });
        io::copy(&mut &*remote, &mut &*local)?;
        local.shutdown(Shutdown::Write)
    })
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut arguments = env::args_os().skip(1);
    let (Some(socket), Some(port), Some(program)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        return Err("usage: donagent-relay SOCKET PORT COMMAND [ARGUMENT]...".into());
    };
    let port: u16 = port.to_str().ok_or("invalid port")?.parse()?;
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    thread::spawn(move || {
        for local in listener.incoming().flatten() {
            let socket = socket.clone();
            thread::spawn(move || {
                let result = UnixStream::connect(socket).and_then(|remote| join(&local, &remote));
                if let Err(error) = result {
                    eprintln!("donagent-relay: {error}");
                }
            });
        }
    });
    let status = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .status()?;
    let code = status.code().and_then(|code| u8::try_from(code).ok());
    Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("donagent-relay: {error}");
        ExitCode::FAILURE
    })
}
