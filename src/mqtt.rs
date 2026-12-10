//! Reading a Bambu printer's status over its local MQTT service (native only). It connects over
//! TLS to port 8883, signs in as `bblp` with the access code, subscribes to the printer's report
//! topic, asks for a full status and the firmware versions, and disconnects once both have come
//! back or the time is up. Both requests only ask the printer to report; nothing on the printer
//! changes (spec/printer.md).
//!
//! The access code goes into the sign-in packet and nowhere else: no error, log or reply holds it.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::{Value, json};
use shapesetter_protocol::{PrinterStateResult, ReadStatus};

use crate::printer::merge;

const PORT: u16 = 8883;
const USER: &str = "bblp";

/// Why a read gave no state.
#[derive(Debug)]
pub enum ReadError {
    /// The printer refused the access code.
    AccessRefused,
    /// Nothing answered, the connection failed, or the printer said nothing in time.
    Unreachable(String),
}

impl ReadError {
    pub fn into_result(self) -> PrinterStateResult {
        let (status, message) = match self {
            ReadError::AccessRefused => {
                (ReadStatus::AccessRefused, "The printer didn't accept the access code.".to_string())
            }
            ReadError::Unreachable(m) => (ReadStatus::Unreachable, m),
        };
        PrinterStateResult { status, message: Some(message), state: None }
    }
}

/// Accepts the printer's certificate when it names the printer's serial number. Bambu printers
/// present a certificate from Bambu's own authority, which no system trusts, so the check is that
/// the certificate is for the printer asked for (spec/printer.md, "Trust"). Handshake signatures
/// are still verified, so the other end holds the certificate's key.
#[derive(Debug)]
struct SerialVerifier {
    serial: String,
    algorithms: WebPkiSupportedAlgorithms,
}

/// Whether a DER certificate names `serial` as its subject's common name or a DNS name.
fn names_serial(der: &[u8], serial: &str) -> bool {
    let Ok((_, cert)) = x509_parser::parse_x509_certificate(der) else { return false };
    let subject = cert.subject().iter_common_name().any(|cn| cn.as_str().is_ok_and(|s| s == serial));
    let san = cert.subject_alternative_name().ok().flatten().is_some_and(|ext| {
        ext.value
            .general_names
            .iter()
            .any(|n| matches!(n, x509_parser::extensions::GeneralName::DNSName(d) if *d == serial))
    });
    subject || san
}

impl ServerCertVerifier for SerialVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if names_serial(end_entity, &self.serial) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(format!("the certificate isn't for printer {}", self.serial)))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn varint(mut n: usize, out: &mut Vec<u8>) {
    loop {
        let b = (n % 128) as u8;
        n /= 128;
        out.push(if n > 0 { b | 0x80 } else { b });
        if n == 0 {
            break;
        }
    }
}

fn field(s: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s);
}

fn packet(first: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![first];
    varint(body.len(), &mut out);
    out.extend_from_slice(body);
    out
}

/// MQTT 3.1.1 CONNECT: clean session, user name and password, keep-alive 60 s.
fn connect_packet(client_id: &str, password: &str) -> Vec<u8> {
    let mut body = vec![];
    field(b"MQTT", &mut body);
    body.extend_from_slice(&[0x04, 0xC2, 0x00, 60]);
    field(client_id.as_bytes(), &mut body);
    field(USER.as_bytes(), &mut body);
    field(password.as_bytes(), &mut body);
    packet(0x10, &body)
}

fn subscribe_packet(topic: &str) -> Vec<u8> {
    let mut body = vec![0x00, 0x01];
    field(topic.as_bytes(), &mut body);
    body.push(0x00);
    packet(0x82, &body)
}

fn publish_packet(topic: &str, payload: &Value) -> Vec<u8> {
    let mut body = vec![];
    field(topic.as_bytes(), &mut body);
    body.extend_from_slice(payload.to_string().as_bytes());
    packet(0x30, &body)
}

/// Reads whole MQTT packets from a stream, each by a deadline.
struct Packets<S> {
    stream: S,
    buf: Vec<u8>,
}

impl<S: Read> Packets<S> {
    /// Fill the buffer to `n` bytes. `Ok(false)` when the deadline passes first.
    fn fill(&mut self, n: usize, deadline: Instant, tcp: &TcpStream) -> std::io::Result<bool> {
        let mut chunk = [0u8; 16 * 1024];
        while self.buf.len() < n {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            tcp.set_read_timeout(Some(left))?;
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "the printer closed the connection"));
                }
                Ok(k) => self.buf.extend_from_slice(&chunk[..k]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(false),
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }

    /// One packet as its first byte and body, or `None` when the deadline passes.
    fn next(&mut self, deadline: Instant, tcp: &TcpStream) -> std::io::Result<Option<(u8, Vec<u8>)>> {
        let mut i = 1;
        loop {
            if !self.fill(i + 1, deadline, tcp)? {
                return Ok(None);
            }
            if self.buf[i] & 0x80 == 0 {
                break;
            }
            i += 1;
            if i > 4 {
                return Err(std::io::Error::new(ErrorKind::InvalidData, "bad MQTT packet length"));
            }
        }
        let len = self.buf[1..=i].iter().rev().fold(0usize, |acc, b| (acc << 7) | usize::from(b & 0x7F));
        let total = i + 1 + len;
        if !self.fill(total, deadline, tcp)? {
            return Ok(None);
        }
        let first = self.buf[0];
        let body = self.buf[i + 1..total].to_vec();
        self.buf.drain(..total);
        Ok(Some((first, body)))
    }
}

/// A PUBLISH packet's payload as JSON.
fn payload(first: u8, body: &[u8]) -> Option<Value> {
    let topic_len = usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
    let mut rest = body.get(2 + topic_len..)?;
    if (first >> 1) & 3 != 0 {
        rest = rest.get(2..)?; // packet id, for QoS 1 and 2
    }
    serde_json::from_slice(rest).ok()
}

/// The report holds a full status: what `pushall` brings, and what the P2S sends unasked.
fn has_status(state: &Value) -> bool {
    let p = &state["print"];
    p.get("ams").is_some() || p.get("nozzle_diameter").is_some()
}

fn has_versions(state: &Value) -> bool {
    state["info"]["module"].is_array()
}

/// Read one printer's status. `serial` is its id from discovery, which its certificate must name.
pub fn read(address: &str, serial: &str, code: &str, timeout: Duration) -> Result<Value, ReadError> {
    let deadline = Instant::now() + timeout;
    let unreachable =
        |e: &dyn std::fmt::Display| ReadError::Unreachable(format!("Couldn't reach the printer at {address}: {e}"));
    let addr = (address, PORT)
        .to_socket_addrs()
        .map_err(|e| unreachable(&e))?
        .next()
        .ok_or_else(|| unreachable(&"no such address"))?;
    let tcp = TcpStream::connect_timeout(&addr, timeout).map_err(|e| unreachable(&e))?;
    tcp.set_write_timeout(Some(timeout)).map_err(|e| unreachable(&e))?;

    // ring, not aws-lc-rs, which can need CMake to build. Its deprecation warning is
    // about post-quantum key exchange, which printers don't offer.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier =
        SerialVerifier { serial: serial.to_string(), algorithms: provider.signature_verification_algorithms };
    let config = ClientConfig::builder_with_provider(provider.clone() as Arc<CryptoProvider>)
        .with_safe_default_protocol_versions()
        .map_err(|e| unreachable(&e))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let name = ServerName::try_from(serial.to_string())
        .or_else(|_| ServerName::try_from(address.to_string()))
        .map_err(|e| unreachable(&e))?;
    let conn = ClientConnection::new(Arc::new(config), name).map_err(|e| unreachable(&e))?;
    let reader = tcp.try_clone().map_err(|e| unreachable(&e))?;
    let mut packets = Packets { stream: StreamOwned::new(conn, tcp), buf: vec![] };
    let io = |e: std::io::Error| match e.get_ref().and_then(|i| i.downcast_ref::<rustls::Error>()) {
        Some(tls) => ReadError::Unreachable(format!("The printer at {address} isn't printer {serial}: {tls}")),
        None => unreachable(&e),
    };

    let client_id = format!("shapesetter-{}", std::process::id());
    packets.stream.write_all(&connect_packet(&client_id, code)).map_err(io)?;
    match packets.next(deadline, &reader).map_err(io)? {
        Some((0x20, body)) if body.len() >= 2 => match body[1] {
            0 => {}
            4 | 5 => return Err(ReadError::AccessRefused),
            rc => return Err(ReadError::Unreachable(format!("The printer refused the connection (code {rc})."))),
        },
        Some(_) => return Err(ReadError::Unreachable("The printer answered with something other than MQTT.".into())),
        None => return Err(ReadError::Unreachable(format!("The printer at {address} didn't answer in time."))),
    }

    let request = format!("device/{serial}/request");
    let mut out = subscribe_packet(&format!("device/{serial}/report"));
    out.extend(publish_packet(&request, &json!({"pushing": {"sequence_id": "1", "command": "pushall"}})));
    out.extend(publish_packet(&request, &json!({"info": {"sequence_id": "2", "command": "get_version"}})));
    packets.stream.write_all(&out).map_err(io)?;

    let mut state = json!({});
    while !(has_status(&state) && has_versions(&state)) {
        match packets.next(deadline, &reader) {
            Ok(Some((first, body))) if first & 0xF0 == 0x30 => {
                if let Some(v) = payload(first, &body) {
                    merge(&mut state, v);
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    let _ = packets.stream.write_all(&[0xE0, 0x00]); // DISCONNECT
    let _ = packets.stream.sock.shutdown(std::net::Shutdown::Both);
    if has_status(&state) {
        Ok(state)
    } else {
        Err(ReadError::Unreachable("The printer signed in but didn't send its status in time.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_are_framed_as_mqtt() {
        let p = connect_packet("c", "pw");
        assert_eq!(p[0], 0x10);
        assert_eq!(usize::from(p[1]), p.len() - 2);
        assert!(p.ends_with(b"\x00\x04bblp\x00\x02pw"));
        let s = subscribe_packet("t");
        assert_eq!(s, [0x82, 6, 0, 1, 0, 1, b't', 0]);
        let long = publish_packet("t", &json!({"x": "y".repeat(200)}));
        assert_eq!(&long[..3], &[0x30, (long.len() - 3) as u8 | 0x80, 0x01]);
    }

    #[test]
    fn a_publish_payload_reads_with_and_without_a_packet_id() {
        let body = [&[0, 1, b't'][..], br#"{"a":1}"#].concat();
        assert_eq!(payload(0x30, &body), Some(json!({"a": 1})));
        let body = [&[0, 1, b't', 0, 9][..], br#"{"a":2}"#].concat();
        assert_eq!(payload(0x32, &body), Some(json!({"a": 2})));
    }

    #[test]
    fn a_silent_address_is_unreachable_in_time() {
        let started = Instant::now();
        let r = read("192.0.2.1", "SERIAL", "s3cr3t-code", Duration::from_millis(300));
        assert!(matches!(r, Err(ReadError::Unreachable(ref m)) if !m.contains("s3cr3t")), "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
