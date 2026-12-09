//! Finding Bambu printers on the local network. A Bambu printer announces itself every few seconds
//! with an SSDP `NOTIFY` (UDP, to port 2021, broadcast and multicast), carrying its serial number,
//! model code, name and address. We only listen: nothing is sent to any printer.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

/// Where Bambu printers send their announcements: 2021, where Bambu Studio listens, and 1990, the
/// port their `HOST` header names.
const PORTS: [u16; 2] = [2021, 1990];
const SSDP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// The `NT` every Bambu printer announces.
const BAMBU_NT: &str = "urn:bambulab-com:device:3dprinter:1";

/// One printer's announcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    /// The serial number (`USN`).
    pub serial: String,
    /// The model code (`DevModel.bambu.com`: `C12`, `N7`…), as in a machine model's `model_id`.
    pub model_id: String,
    pub name: String,
    pub address: String,
    /// `lan` when the printer is in LAN-only mode, `cloud` otherwise.
    pub connect: Option<String>,
    /// `occupied` when it is bound to a Bambu account.
    pub bind: Option<String>,
}

/// Read one announcement. `None` for anything that isn't a Bambu printer's. `from` is the sender,
/// used when the message names no address.
pub fn parse(text: &str, from: Option<&str>) -> Option<Announcement> {
    let mut lines = text.lines();
    let first = lines.next()?.trim();
    if !(first.starts_with("NOTIFY") || first.starts_with("HTTP/1.1 200")) {
        return None;
    }
    let headers: BTreeMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let get = |k: &str| headers.get(k).filter(|v| !v.is_empty()).cloned();
    let nt = get("nt").or_else(|| get("st"))?;
    if !nt.eq_ignore_ascii_case(BAMBU_NT) {
        return None;
    }
    let serial = get("usn")?;
    // `Location` is a bare address on Bambu printers; take the host if it is ever a URL.
    let address = get("location")
        .map(|l| {
            let host = l.split("://").last().unwrap_or(&l);
            host.split(['/', ':']).next().unwrap_or(host).to_string()
        })
        .filter(|a| !a.is_empty())
        .or_else(|| from.map(str::to_string))?;
    Some(Announcement {
        model_id: get("devmodel.bambu.com").unwrap_or_default(),
        name: get("devname.bambu.com").unwrap_or_else(|| serial.clone()),
        connect: get("devconnect.bambu.com"),
        bind: get("devbind.bambu.com"),
        serial,
        address,
    })
}

/// A UDP socket on `port` that shares the port (Bambu Studio may hold it too) and hears the SSDP
/// group as well as broadcasts.
fn socket(port: u16) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.set_broadcast(true)?;
    s.bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)).into())?;
    // Not every network has multicast; broadcasts still arrive without it.
    let _ = s.join_multicast_v4(&SSDP_GROUP, &Ipv4Addr::UNSPECIFIED);
    Ok(s.into())
}

/// Listen for `timeout` and return every Bambu printer heard, once each, by serial. Fails only
/// when no port could be opened.
pub fn listen(timeout: Duration) -> std::io::Result<Vec<Announcement>> {
    listen_on(&PORTS, timeout)
}

fn listen_on(ports: &[u16], timeout: Duration) -> std::io::Result<Vec<Announcement>> {
    let mut sockets = vec![];
    let mut last_error = None;
    for &port in ports {
        match socket(port) {
            Ok(s) => sockets.push(s),
            Err(e) => last_error = Some(e),
        }
    }
    if sockets.is_empty() {
        return Err(last_error.unwrap_or_else(|| std::io::Error::other("no port to listen on")));
    }
    let mut found: BTreeMap<String, Announcement> = BTreeMap::new();
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 4096];
    // Take turns on the sockets in short slices until the time is up.
    let slice = Duration::from_millis(50);
    while Instant::now() < deadline {
        for s in &sockets {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s.set_read_timeout(Some(left.min(slice)))?;
            if let Ok((n, from)) = s.recv_from(&mut buf)
                && let Ok(text) = std::str::from_utf8(&buf[..n])
                && let Some(a) = parse(text, Some(&from.ip().to_string()))
            {
                found.insert(a.serial.clone(), a);
            }
        }
    }
    Ok(found.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTIFY: &str = "NOTIFY * HTTP/1.1\r\n\
        HOST: 239.255.255.250:1990\r\n\
        Server: UPnP/1.0\r\n\
        Location: 192.168.1.42\r\n\
        NT: urn:bambulab-com:device:3dprinter:1\r\n\
        USN: 01P00A123456789\r\n\
        Cache-Control: max-age=1800\r\n\
        DevModel.bambu.com: C12\r\n\
        DevName.bambu.com: Workshop P1S\r\n\
        DevSignal.bambu.com: -44\r\n\
        DevConnect.bambu.com: lan\r\n\
        DevBind.bambu.com: free\r\n\
        Devseclink.bambu.com: secure\r\n\
        DevVersion.bambu.com: 01.08.00.00\r\n\r\n";

    #[test]
    fn reads_a_bambu_announcement() {
        let a = parse(NOTIFY, Some("10.0.0.9")).unwrap();
        assert_eq!(a.serial, "01P00A123456789");
        assert_eq!(a.model_id, "C12");
        assert_eq!(a.name, "Workshop P1S");
        assert_eq!(a.address, "192.168.1.42", "Location wins over the sender");
        assert_eq!(a.connect.as_deref(), Some("lan"));
        assert_eq!(a.bind.as_deref(), Some("free"));
    }

    #[test]
    fn falls_back_to_the_sender_and_the_serial() {
        let text = "NOTIFY * HTTP/1.1\r\nNT: urn:bambulab-com:device:3dprinter:1\r\nUSN: 0309XYZ\r\n\r\n";
        let a = parse(text, Some("10.0.0.9")).unwrap();
        assert_eq!((a.address.as_str(), a.name.as_str(), a.model_id.as_str()), ("10.0.0.9", "0309XYZ", ""));
    }

    #[test]
    fn ignores_other_devices() {
        let tv = NOTIFY.replace("urn:bambulab-com:device:3dprinter:1", "urn:schemas-upnp-org:device:MediaRenderer:1");
        assert_eq!(parse(&tv, None), None);
        assert_eq!(parse("M-SEARCH * HTTP/1.1\r\nST: ssdp:all\r\n\r\n", None), None);
        assert_eq!(parse(&NOTIFY.replace("USN: 01P00A123456789\r\n", ""), None), None);
    }

    #[test]
    fn hears_an_announcement_on_the_port() {
        // A loopback send to a port of the test's own: proves the socket setup and reading, not
        // the network. (Not 2021: a running Bambu Studio holds it, and a direct packet reaches
        // only one of the sockets sharing a port, where a printer's broadcast reaches all.)
        let handle = std::thread::spawn(|| listen_on(&[47021], Duration::from_millis(600)));
        std::thread::sleep(Duration::from_millis(200));
        let tx = UdpSocket::bind("127.0.0.1:0").unwrap();
        tx.send_to(NOTIFY.as_bytes(), "127.0.0.1:47021").unwrap();
        let found = handle.join().unwrap().unwrap();
        assert!(found.iter().any(|a| a.serial == "01P00A123456789"), "{found:?}");
    }
}
