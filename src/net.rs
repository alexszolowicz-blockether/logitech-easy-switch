//! One line of text each way per connection.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use crate::config::Config;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const IO_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_LINE: u64 = 4096;

pub fn request(to: SocketAddr, line: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect_timeout(&to, CONNECT_TIMEOUT)?;
    prepare(&stream)?;
    stream.write_all(format!("{line}\n").as_bytes())?;
    read_line(&stream)
}

/// Answers requests forever, ignoring everyone but the two computers.
pub fn serve(config: &Config, answer: impl Fn(&str) -> String) -> std::io::Result<()> {
    let listener = TcpListener::bind(config.listen)?;
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let known = stream
            .peer_addr()
            .is_ok_and(|from| from.ip() == config.peer.ip() || from.ip() == config.listen.ip());
        if !known || prepare(&stream).is_err() {
            continue;
        }
        if let Ok(line) = read_line(&stream) {
            let _ = stream.write_all(format!("{}\n", answer(&line)).as_bytes());
        }
    }
    Ok(())
}

fn prepare(stream: &TcpStream) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))
}

fn read_line(stream: &TcpStream) -> std::io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(MAX_LINE)).read_line(&mut line)?;
    Ok(line.trim_end().to_string())
}
