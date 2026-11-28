//! The link in the QR code:
//! `https://fenek.to/take#<key>.<addresses>.<secret>`.
//!
//! - `<key>` is the computer's endpoint key, 32 bytes in unpadded base64url.
//! - `<addresses>` are its addresses in the home network, `ip:port` (an IPv6
//!   one in brackets) separated by `,`, at most [`MAX_ADDRS`]. The phone
//!   takes only private addresses (10/8, 172.16/12, 192.168/16, fd00::/8), so
//!   a forged code cannot send it to a host in the internet.
//! - `<secret>` is the one-time secret, 16 bytes in unpadded base64url.
//!
//! Everything after `#` stays in the phone: a browser never sends it to the
//! site, so the page `fenek.to/take` never learns it either. The whole link
//! fits the QR code's 256 bytes; addresses that would not fit are left out.

use std::net::{IpAddr, SocketAddr};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use iroh::{EndpointAddr, PublicKey};

/// What every link starts with.
pub const PREFIX: &str = "https://fenek.to/take#";
/// Bytes of the one-time secret: 128 bits.
pub const SECRET_BYTES: usize = 16;
/// Addresses a link names at most.
pub const MAX_ADDRS: usize = 8;
/// The QR code holds at most this (`auth::qr::encode`).
pub const MAX_LINK: usize = 256;

#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    pub key: PublicKey,
    pub addrs: Vec<SocketAddr>,
    pub secret: [u8; SECRET_BYTES],
}

// The secret never goes into a log line, not even a debug one.
impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("addrs", &self.addrs.len())
            .finish_non_exhaustive()
    }
}

/// An address of a home network: what a link may name.
pub fn home_network(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
        }
        IpAddr::V6(v6) => v6.octets()[0] == 0xfd,
    }
}

/// A fresh one-time secret.
pub fn fresh_secret() -> [u8; SECRET_BYTES] {
    let mut secret = [0u8; SECRET_BYTES];
    getrandom::fill(&mut secret).expect("the system's random numbers");
    secret
}

/// Compares two secrets in a time that does not depend on where they differ.
pub fn same_secret(a: &[u8], b: &[u8; SECRET_BYTES]) -> bool {
    if a.len() != SECRET_BYTES {
        return false;
    }
    a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn secret_text(secret: &[u8; SECRET_BYTES]) -> String {
    URL_SAFE_NO_PAD.encode(secret)
}

pub fn secret_of(text: &str) -> Option<[u8; SECRET_BYTES]> {
    if text.len() != 22 {
        return None;
    }
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

impl Link {
    /// The link for the QR code: the home-network addresses that fit, in order.
    pub fn text(&self) -> String {
        let key = URL_SAFE_NO_PAD.encode(self.key.as_bytes());
        let secret = secret_text(&self.secret);
        let room = MAX_LINK - PREFIX.len() - key.len() - secret.len() - 2;
        let mut addrs = String::new();
        for addr in self
            .addrs
            .iter()
            .filter(|a| home_network(a.ip()))
            .take(MAX_ADDRS)
        {
            let text = addr.to_string();
            let needed = text.len() + usize::from(!addrs.is_empty());
            if addrs.len() + needed > room {
                continue;
            }
            if !addrs.is_empty() {
                addrs.push(',');
            }
            addrs.push_str(&text);
        }
        format!("{PREFIX}{key}.{addrs}.{secret}")
    }

    /// Reads a link from the camera. `None` for anything else than a link of
    /// [`Link::text`]'s shape with home-network addresses only.
    pub fn parse(text: &str) -> Option<Link> {
        if text.len() > MAX_LINK {
            return None;
        }
        let rest = text.strip_prefix(PREFIX)?;
        Self::parse_fragment(rest)
    }

    /// The part after `#`, as the phone's app link hands it over.
    pub fn parse_fragment(rest: &str) -> Option<Link> {
        if rest.len() > MAX_LINK || !rest.is_ascii() {
            return None;
        }
        let (key, rest) = rest.split_once('.')?;
        let (addrs, secret) = rest.rsplit_once('.')?;
        if key.len() != 43 {
            return None;
        }
        let key: [u8; 32] = URL_SAFE_NO_PAD.decode(key).ok()?.try_into().ok()?;
        let key = PublicKey::from_bytes(&key).ok()?;
        let secret = secret_of(secret)?;
        let mut parsed = Vec::new();
        if !addrs.is_empty() {
            for addr in addrs.split(',') {
                let addr: SocketAddr = addr.parse().ok()?;
                if !home_network(addr.ip()) || addr.port() == 0 || parsed.contains(&addr) {
                    return None;
                }
                parsed.push(addr);
                if parsed.len() > MAX_ADDRS {
                    return None;
                }
            }
        }
        Some(Link {
            key,
            addrs: parsed,
            secret,
        })
    }

    /// Where the phone dials: the key at its addresses, no relay.
    pub fn endpoint_addr(&self) -> EndpointAddr {
        self.addrs
            .iter()
            .fold(EndpointAddr::new(self.key), |a, ip| a.with_ip_addr(*ip))
    }
}
