//! `esquisse health`: asks the running server for its health page, for the
//! Docker `HEALTHCHECK` (the image has no `curl`). Standard library only.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// Errors of the health probe (message shown by the command).
#[derive(Debug, thiserror::Error)]
pub enum HealthError {
    #[error("serveur injoignable sur {addr} : {source}")]
    Unreachable {
        addr: SocketAddr,
        source: std::io::Error,
    },
    #[error("réponse inattendue de {path} : « {status} »")]
    Status { path: String, status: String },
}

/// Address to probe for a listening address: the wildcard addresses are
/// reached through the loopback interface.
pub fn probe_addr(listen: SocketAddr) -> SocketAddr {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, listen.port())
}

/// Path prefix of `CMS_PUBLIC_URL` (`https://x.fr/edition/` → `/edition`).
pub fn base_path(public_url: &str) -> String {
    url::Url::parse(public_url.trim())
        .map(|u| u.path().trim_end_matches('/').to_string())
        .unwrap_or_default()
}

/// `GET <base>/health` on the server listening on `listen`; Ok if it answers
/// 200 within `timeout`.
pub fn probe(listen: SocketAddr, base: &str, timeout: Duration) -> Result<(), HealthError> {
    let addr = probe_addr(listen);
    let unreachable = |source| HealthError::Unreachable { addr, source };
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(unreachable)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(unreachable)?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(unreachable)?;
    let path = format!("{base}/health");
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(unreachable)?;
    let mut head = Vec::new();
    let mut buf = [0u8; 256];
    // The status line is enough.
    while !head.contains(&b'\n') && head.len() < 4096 {
        let n = stream.read(&mut buf).map_err(unreachable)?;
        if n == 0 {
            break;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&head);
    let status = text.lines().next().unwrap_or_default().trim().to_string();
    if status.split_whitespace().nth(1) == Some("200") {
        Ok(())
    } else {
        Err(HealthError::Status { path, status })
    }
}
