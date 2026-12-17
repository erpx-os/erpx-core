use ring::hmac;
use std::net::IpAddr;

pub const HEADER: &str = "x-erpx-edge-proof";
pub const ENV_KEY: &str = "ERPX_EDGE_IDENTITY_KEY_HEX";
pub const MAX_SKEW_SECS: u64 = 30;

const DOMAIN: &[u8] = b"erpx-edge-identity-v1";
const VERSION: &str = "v1";

#[derive(Clone)]
pub struct EdgeKey {
    key: [u8; 32],
}

impl EdgeKey {
    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 64 {
            return None;
        }
        let v = hex::decode(s).ok()?;
        let mut key = [0u8; 32];
        key.copy_from_slice(&v);
        if key.iter().all(|b| *b == 0) {
            return None;
        }
        Some(Self { key })
    }

    pub fn from_env() -> Option<Self> {
        Self::from_hex(&std::env::var(ENV_KEY).ok()?)
    }

    pub fn sign(
        &self,
        method: &str,
        authority: &str,
        path_and_query: &str,
        ip: IpAddr,
        now_secs: u64,
    ) -> String {
        let tag = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.key),
            &payload(method, authority, path_and_query, ip, now_secs),
        );
        format!("{VERSION}:{now_secs}:{}", hex::encode(tag.as_ref()))
    }

    pub fn verify(
        &self,
        method: &str,
        authority: &str,
        path_and_query: &str,
        ip: IpAddr,
        now_secs: u64,
        proof: &str,
    ) -> bool {
        if method.is_empty() || authority.is_empty() || path_and_query.is_empty() {
            return false;
        }
        let mut parts = proof.split(':');
        let Some(v) = parts.next() else { return false };
        let Some(ts_str) = parts.next() else {
            return false;
        };
        let Some(tag_hex) = parts.next() else {
            return false;
        };
        if parts.next().is_some() || v != VERSION {
            return false;
        }
        let Ok(ts) = ts_str.parse::<u64>() else {
            return false;
        };
        if ts_str != ts.to_string() {
            return false;
        }
        let skew = if ts >= now_secs {
            ts - now_secs
        } else {
            now_secs - ts
        };
        if skew > MAX_SKEW_SECS {
            return false;
        }
        let Ok(tag) = hex::decode(tag_hex) else {
            return false;
        };
        if tag.len() != 32 || hex::encode(&tag) != tag_hex {
            return false;
        }
        let expected = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &self.key),
            &payload(method, authority, path_and_query, ip, ts),
        );
        ct_eq(expected.as_ref(), &tag)
    }
}

fn payload(method: &str, authority: &str, path_and_query: &str, ip: IpAddr, ts: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + method.len() + authority.len() + path_and_query.len());
    push(&mut out, DOMAIN);
    push(&mut out, VERSION.as_bytes());
    push(&mut out, &ts.to_be_bytes());
    push(&mut out, method.as_bytes());
    push(&mut out, authority.as_bytes());
    push(&mut out, path_and_query.as_bytes());
    let mut ip_bytes = Vec::with_capacity(17);
    match ip {
        IpAddr::V4(v4) => {
            ip_bytes.push(4);
            ip_bytes.extend_from_slice(&v4.octets());
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => {
                ip_bytes.push(4);
                ip_bytes.extend_from_slice(&v4.octets());
            }
            None => {
                ip_bytes.push(6);
                ip_bytes.extend_from_slice(&v6.octets());
            }
        },
    }
    push(&mut out, &ip_bytes);
    out
}

fn push(out: &mut Vec<u8>, field: &[u8]) {
    out.extend_from_slice(&(field.len() as u64).to_be_bytes());
    out.extend_from_slice(field);
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0u8;
    for i in 0..a.len() {
        d |= a[i] ^ b[i];
    }
    d == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn key() -> EdgeKey {
        EdgeKey::from_hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
            .unwrap()
    }

    #[test]
    fn roundtrip_v4_and_v6() {
        let k = key();
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
        let p = k.sign(
            "POST",
            "acme.example.com",
            "/api/public/booking/acme?x=1",
            ip,
            1000,
        );
        assert!(k.verify(
            "POST",
            "acme.example.com",
            "/api/public/booking/acme?x=1",
            ip,
            1000,
            &p
        ));
        let ip6 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1));
        let p6 = k.sign("GET", "acme.example.com:443", "/a?b=c", ip6, 2000);
        assert!(k.verify("GET", "acme.example.com:443", "/a?b=c", ip6, 2000, &p6));
        let mapped = IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 51968, 28935));
        let pm = k.sign("GET", "h", "/p", mapped, 3000);
        assert!(k.verify("GET", "h", "/p", ip, 3000, &pm));
    }

    #[test]
    fn tamper_rejected() {
        let k = key();
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
        let p = k.sign("POST", "acme.example.com", "/api/x?a=1", ip, 1000);
        assert!(!k.verify("GET", "acme.example.com", "/api/x?a=1", ip, 1000, &p));
        assert!(!k.verify("POST", "other.example.com", "/api/x?a=1", ip, 1000, &p));
        assert!(!k.verify("POST", "acme.example.com", "/api/x?a=2", ip, 1000, &p));
        assert!(!k.verify(
            "POST",
            "acme.example.com",
            "/api/x?a=1",
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8)),
            1000,
            &p
        ));
        let mut bad = p.clone();
        bad.replace_range(bad.len() - 1.., if bad.ends_with('0') { "1" } else { "0" });
        assert!(!k.verify("POST", "acme.example.com", "/api/x?a=1", ip, 1000, &bad));
        assert!(!k.verify(
            "POST",
            "acme.example.com",
            "/api/x?a=1",
            ip,
            1000,
            &p.replace("v1:", "v2:")
        ));
        assert!(!k.verify("POST", "", "/api/x?a=1", ip, 1000, &p));
        assert!(!k.verify("POST", "acme.example.com", "/api/x?a=1", ip, 1000, ""));
    }

    #[test]
    fn skew_boundary() {
        let k = key();
        let ip = IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4));
        let p = k.sign("GET", "h", "/p", ip, 1000);
        assert!(k.verify("GET", "h", "/p", ip, 1030, &p));
        assert!(k.verify("GET", "h", "/p", ip, 970, &p));
        assert!(!k.verify("GET", "h", "/p", ip, 1031, &p));
        assert!(!k.verify("GET", "h", "/p", ip, 969, &p));
    }

    #[test]
    fn key_parsing() {
        assert!(EdgeKey::from_hex("00").is_none());
        assert!(EdgeKey::from_hex(
            "zz0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
        )
        .is_none());
        assert!(EdgeKey::from_hex(
            "0000000000000000000000000000000000000000000000000000000000000000"
        )
        .is_none());
        assert!(EdgeKey::from_hex(
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1F"
        )
        .is_some());
        let _clone = key().clone();
    }
}
