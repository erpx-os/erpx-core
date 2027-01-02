use std::net::{Ipv4Addr, SocketAddr};

fn reserved_port(port: u16) -> bool {
    port == 0
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
        )
}

pub fn validate_foundation_address(address: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_LOOPBACK_ADDRESS_REQUIRED")?;
    if addr.to_string() != address {
        return Err("EXPLICIT_LOOPBACK_ADDRESS_REQUIRED".to_owned());
    }
    if !addr.ip().is_loopback() || reserved_port(addr.port()) {
        return Err("DISPOSABLE_FOUNDATION_PORT_REQUIRED".to_owned());
    }
    Ok(addr)
}

pub fn validate_lan_address(address: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_LAN_ADDRESS_REQUIRED".to_owned())?;
    if addr.to_string() != address {
        return Err("EXPLICIT_LAN_ADDRESS_REQUIRED".to_owned());
    }
    let private = match addr.ip() {
        std::net::IpAddr::V4(value) => {
            matches!(
                value.octets(),
                [10, ..] | [172, 16..=31, ..] | [192, 168, ..]
            )
        }
        std::net::IpAddr::V6(_) => false,
    };
    if !private || reserved_port(addr.port()) {
        return Err("PRIVATE_LAN_PORT_REQUIRED".to_owned());
    }
    Ok(addr)
}

pub fn is_tailscale_ipv4(ip: &Ipv4Addr) -> bool {
    matches!(ip.octets(), [100, 64..=127, ..])
}

pub fn validate_tailscale_lan_listen(address: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_TAILSCALE_LAN_ADDRESS_REQUIRED".to_owned())?;
    if addr.to_string() != address {
        return Err("EXPLICIT_TAILSCALE_LAN_ADDRESS_REQUIRED".to_owned());
    }
    let tailscale = match addr.ip() {
        std::net::IpAddr::V4(value) => is_tailscale_ipv4(&value),
        std::net::IpAddr::V6(_) => false,
    };
    if !tailscale || reserved_port(addr.port()) {
        return Err("TAILSCALE_LAN_PORT_REQUIRED".to_owned());
    }
    Ok(addr)
}

pub fn validate_tailscale_lan_address(
    address: &str,
    local_ipv4s: &[Ipv4Addr],
) -> Result<SocketAddr, String> {
    let addr = validate_tailscale_lan_listen(address)?;
    let local = match addr.ip() {
        std::net::IpAddr::V4(value) => local_ipv4s.contains(&value),
        std::net::IpAddr::V6(_) => false,
    };
    if !local {
        return Err("TAILSCALE_LAN_ADDRESS_NOT_LOCAL".to_owned());
    }
    Ok(addr)
}

pub fn validate_tailscale_node_key(key: &str) -> Result<(), String> {
    let hex = key
        .strip_prefix("nodekey:")
        .ok_or_else(|| "TAILSCALE_PEER_NODE_KEY_INVALID".to_owned())?;
    let valid = hex.len() == 64
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !valid {
        return Err("TAILSCALE_PEER_NODE_KEY_INVALID".to_owned());
    }
    Ok(())
}

pub fn tailscale_peer_allowed(confirmed: &str, observed: Option<&str>) -> bool {
    validate_tailscale_node_key(confirmed).is_ok() && observed == Some(confirmed)
}

pub fn tailscale_local_ipv4s(output: &str) -> Vec<Ipv4Addr> {
    output
        .lines()
        .filter_map(|line| line.trim().parse::<Ipv4Addr>().ok())
        .filter(|ip| is_tailscale_ipv4(ip))
        .collect()
}

fn tailscale_key_of(peer: &serde_json::Value) -> Option<String> {
    for field in ["Key", "NodeKey", "PublicKey"] {
        if let Some(key) = peer.get(field).and_then(|value| value.as_str()) {
            if validate_tailscale_node_key(key).is_ok() {
                return Some(key.to_owned());
            }
            return None;
        }
    }
    None
}

fn tailscale_ips_contain(peer: &serde_json::Value, ip: &Ipv4Addr) -> bool {
    let want = ip.to_string();
    peer.get("TailscaleIPs")
        .and_then(|value| value.as_array())
        .is_some_and(|ips| {
            ips.iter()
                .any(|value| value.as_str() == Some(want.as_str()))
        })
}

fn tailscale_addresses_contain(peer: &serde_json::Value, ip: &Ipv4Addr) -> bool {
    let want = ip.to_string();
    peer.get("Addresses")
        .and_then(|value| value.as_array())
        .is_some_and(|addresses| {
            addresses.iter().any(|value| {
                value.as_str().is_some_and(|entry| {
                    entry == want
                        || entry
                            .rsplit_once(':')
                            .is_some_and(|(host, _port)| host == want)
                })
            })
        })
}

fn tailscale_node_binding(node: &serde_json::Value, ip: &Ipv4Addr) -> bool {
    let Some(addresses) = node.get("Addresses").and_then(|value| value.as_array()) else {
        return false;
    };
    if addresses.is_empty() {
        return false;
    }
    let mut matched = false;
    for value in addresses {
        let Some(entry) = value.as_str() else {
            return false;
        };
        let host = if let Ok(addr) = entry.parse::<SocketAddr>() {
            if addr.port() == 0 || addr.to_string() != entry {
                return false;
            }
            addr.ip()
        } else if let Ok(bare) = entry.parse::<Ipv4Addr>() {
            if bare.to_string() != entry {
                return false;
            }
            std::net::IpAddr::V4(bare)
        } else if let Some(stripped) = entry.strip_suffix("/32") {
            let Ok(bare) = stripped.parse::<Ipv4Addr>() else {
                return false;
            };
            if bare.to_string() != stripped {
                return false;
            }
            std::net::IpAddr::V4(bare)
        } else if let Some(stripped) = entry.strip_suffix("/128") {
            let Ok(v6) = stripped.parse::<std::net::Ipv6Addr>() else {
                return false;
            };
            std::net::IpAddr::V6(v6)
        } else if let Some((host, raw)) = entry.rsplit_once(':') {
            let Ok(port) = raw.parse::<u16>() else {
                return false;
            };
            let Ok(v6) = host.parse::<std::net::Ipv6Addr>() else {
                return false;
            };
            if port == 0 || port.to_string() != raw {
                return false;
            }
            std::net::IpAddr::V6(v6)
        } else {
            return false;
        };
        if host == std::net::IpAddr::V4(*ip) {
            matched = true;
        }
    }
    matched
}

fn tailscale_binding_matches(peer: &serde_json::Value, ip: &Ipv4Addr) -> bool {
    let has_ips = peer.get("TailscaleIPs").is_some();
    let has_addresses = peer.get("Addresses").is_some();
    if !has_ips && !has_addresses {
        return false;
    }
    (has_ips && tailscale_ips_contain(peer, ip))
        || (has_addresses && tailscale_addresses_contain(peer, ip))
}

pub fn tailscale_observed_node_key(json: &str, remote_ip: Ipv4Addr) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(json).ok()?;
    if let Some(node) = doc.get("Node") {
        if !tailscale_node_binding(node, &remote_ip) {
            return None;
        }
        return tailscale_key_of(node);
    }
    if let Some(peers) = doc.get("Peer").and_then(|value| value.as_object()) {
        return peers
            .values()
            .find(|peer| tailscale_binding_matches(peer, &remote_ip))
            .and_then(tailscale_key_of);
    }
    if doc.get("TailscaleIPs").is_some() || doc.get("Addresses").is_some() {
        if !tailscale_binding_matches(&doc, &remote_ip) {
            return None;
        }
        return tailscale_key_of(&doc);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_addresses_are_accepted() {
        for address in [
            "127.0.0.1:3443",
            "127.0.0.2:3443",
            "[::1]:3443",
            "127.0.0.1:3199",
            "127.0.0.1:3300",
        ] {
            assert_eq!(
                validate_foundation_address(address).map(|value| value.to_string()),
                Ok(address.to_owned()),
                "{address}"
            );
        }
    }

    #[test]
    fn non_loopback_reserved_and_noncanonical_loopback_addresses_are_rejected() {
        for address in [
            "0.0.0.0:3443",
            "192.168.1.50:3443",
            "10.0.0.8:3443",
            "172.16.0.9:3443",
            "192.168.1.50:3100",
            "8.8.8.8:3443",
            "[::]:3443",
            "[fe80::1]:3443",
            "[fd00::1]:3443",
            "[::ffff:127.0.0.1]:3443",
            "[::ffff:192.168.1.50]:3443",
            "http://192.168.1.50:3443",
            " 127.0.0.1:3443",
            "127.0.0.1:3443 ",
            "127.0.0.1:3100",
            "127.0.0.1:3201",
            "127.0.0.1:0",
            "127.0.0.1:+3443",
            "127.0.0.1:03443",
            "[0:0:0:0:0:0:0:1]:3443",
            "127.000.0.1:3443",
            "localhost:3443",
            "127.0.0.1",
            "",
        ] {
            assert!(validate_foundation_address(address).is_err(), "{address}");
        }
    }

    #[test]
    fn private_lan_addresses_are_accepted() {
        for address in [
            "192.168.1.50:3443",
            "10.0.0.8:8443",
            "172.16.0.9:9443",
            "172.31.255.255:65535",
            "10.255.0.1:3443",
            "192.168.1.50:3199",
            "192.168.1.50:3300",
        ] {
            assert_eq!(
                validate_lan_address(address).map(|value| value.to_string()),
                Ok(address.to_owned()),
                "{address}"
            );
        }
    }

    #[test]
    fn non_private_and_reserved_lan_addresses_are_rejected() {
        for address in [
            "0.0.0.0:3443",
            "127.0.0.1:3443",
            "127.0.0.2:3443",
            "8.8.8.8:3443",
            "169.254.1.1:3443",
            "224.0.0.1:3443",
            "255.255.255.255:3443",
            "100.64.0.1:3443",
            "192.0.2.1:3443",
            "198.51.100.1:3443",
            "192.168.1.50:3100",
            "192.168.1.50:5432",
            "192.168.1.50:3201",
            "192.168.1.50:0",
            "9.255.255.255:3443",
            "11.0.0.0:3443",
            "172.15.255.255:3443",
            "172.32.0.0:3443",
            "192.167.255.255:3443",
            "192.169.0.0:3443",
            "100.127.255.255:3443",
            "192.168.1.50:+3443",
            "192.168.1.50:03443",
            "192.168.001.50:3443",
            "192.168.1.50:3000",
            "192.168.1.50:3001",
            "192.168.1.50:3101",
            "192.168.1.50:3103",
            "192.168.1.50:5433",
            "192.168.1.50:5435",
            "192.168.1.50:8080",
            "192.168.1.50:3200",
            "192.168.1.50:3299",
            "[fe80::1]:3443",
            "[fd00::1]:3443",
            "[::1]:3443",
            "[::ffff:192.168.1.50]:3443",
            "192.168.1.50",
            "lan.example.test:3443",
            " 192.168.1.50:3443",
            "192.168.1.50:3443 ",
            "192.168.1.50:99999",
            "",
        ] {
            assert!(validate_lan_address(address).is_err(), "{address}");
        }
    }

    fn node_key(byte: u8) -> String {
        format!("nodekey:{}", (byte as char).to_string().repeat(64))
    }

    #[test]
    fn tailscale_lan_addresses_are_accepted_when_local() {
        let local: Vec<Ipv4Addr> = ["100.64.0.1", "100.127.255.255"]
            .iter()
            .map(|value| value.parse().unwrap())
            .collect();
        for address in ["100.64.0.1:3443", "100.127.255.255:65535"] {
            assert_eq!(
                validate_tailscale_lan_address(address, &local).map(|value| value.to_string()),
                Ok(address.to_owned()),
                "{address}"
            );
            assert_eq!(
                validate_tailscale_lan_listen(address).map(|value| value.to_string()),
                Ok(address.to_owned()),
                "{address}"
            );
        }
    }

    #[test]
    fn tailscale_lan_addresses_are_rejected_when_not_local_or_not_tailscale() {
        let local: Vec<Ipv4Addr> = ["100.64.0.1"]
            .iter()
            .map(|value| value.parse().unwrap())
            .collect();
        for address in [
            "100.64.0.2:3443",
            "192.168.1.50:3443",
            "10.0.0.8:3443",
            "172.16.0.9:3443",
            "8.8.8.8:3443",
            "127.0.0.1:3443",
            "100.63.255.255:3443",
            "100.128.0.1:3443",
            "100.64.0.1:3100",
            "100.64.0.1:3201",
            "100.64.0.1:0",
            "100.064.0.1:3443",
            "100.64.0.1:+3443",
            "100.64.0.1:03443",
            "[fd7a:115c:a1e0::1]:3443",
            "[::ffff:100.64.0.1]:3443",
            "100.64.0.1",
            "",
        ] {
            assert!(
                validate_tailscale_lan_address(address, &local).is_err(),
                "{address}"
            );
        }
        assert!(validate_tailscale_lan_listen("192.168.1.50:3443").is_err());
        assert!(validate_tailscale_lan_listen("100.64.0.1:3100").is_err());
        assert!(is_tailscale_ipv4(&"100.64.0.1".parse().unwrap()));
        assert!(is_tailscale_ipv4(&"100.127.0.1".parse().unwrap()));
        assert!(!is_tailscale_ipv4(&"100.63.0.1".parse().unwrap()));
        assert!(!is_tailscale_ipv4(&"100.128.0.1".parse().unwrap()));
        assert!(!is_tailscale_ipv4(&"192.168.1.50".parse().unwrap()));
    }

    #[test]
    fn plain_lan_validation_still_rejects_tailscale_range() {
        assert!(validate_lan_address("100.64.0.1:3443").is_err());
        assert!(validate_lan_address("100.127.255.255:3443").is_err());
    }

    #[test]
    fn tailscale_node_keys_require_canonical_lowercase_hex() {
        assert!(validate_tailscale_node_key(&node_key(b'a')).is_ok());
        assert!(validate_tailscale_node_key(&node_key(b'9')).is_ok());
        for key in [
            node_key(b'A'),
            "a".repeat(64),
            format!("nodekey:{}", "a".repeat(63)),
            format!("nodekey:{}", "a".repeat(65)),
            format!("nodekey:{}", "g".repeat(64)),
            format!("mkey:{}", "a".repeat(64)),
            String::new(),
            " nodekey:".to_owned(),
        ] {
            assert!(validate_tailscale_node_key(&key).is_err(), "{key}");
        }
    }

    #[test]
    fn tailscale_peer_decision_requires_exact_confirmed_key() {
        let confirmed = node_key(b'a');
        let changed = node_key(b'b');
        assert!(tailscale_peer_allowed(&confirmed, Some(&confirmed)));
        assert!(!tailscale_peer_allowed(&confirmed, Some(&changed)));
        assert!(!tailscale_peer_allowed(&confirmed, None));
        assert!(!tailscale_peer_allowed(
            "not-a-node-key",
            Some("not-a-node-key")
        ));
        assert!(!tailscale_peer_allowed(&confirmed, Some("not-a-node-key")));
    }

    #[test]
    fn tailscale_local_listing_keeps_only_tailscale_ipv4() {
        let parsed = tailscale_local_ipv4s("100.64.0.1\n192.168.1.50\nnot-an-ip\n100.99.0.2\n");
        assert_eq!(
            parsed,
            vec![
                "100.64.0.1".parse::<Ipv4Addr>().unwrap(),
                "100.99.0.2".parse::<Ipv4Addr>().unwrap(),
            ]
        );
        assert!(tailscale_local_ipv4s("").is_empty());
    }

    #[test]
    fn tailscale_observed_key_binds_whois_node_to_remote_ip() {
        let key = node_key(b'a');
        let ips_only =
            format!("{{\"Node\":{{\"NodeKey\":\"{key}\",\"TailscaleIPs\":[\"100.64.0.2\"]}}}}");
        assert_eq!(
            tailscale_observed_node_key(&ips_only, "100.64.0.2".parse().unwrap()),
            None
        );
        let public = format!("{{\"Node\":{{\"PublicKey\":\"{key}\"}}}}");
        assert_eq!(
            tailscale_observed_node_key(&public, "100.64.0.2".parse().unwrap()),
            None
        );
        let bound =
            format!("{{\"Node\":{{\"NodeKey\":\"{key}\",\"Addresses\":[\"100.64.0.2:41641\"]}}}}");
        assert_eq!(
            tailscale_observed_node_key(&bound, "100.64.0.2".parse().unwrap()),
            Some(key)
        );
        assert_eq!(
            tailscale_observed_node_key(&bound, "100.64.0.3".parse().unwrap()),
            None
        );
    }

    #[test]
    fn tailscale_observed_key_binds_real_whois_node_shape() {
        let key = node_key(b'a');
        let whois = format!(
            "{{\"CapMap\":{{}},\"Node\":{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:41641\",\"fd7a:115c:a1e0::2:41641\"]}},\"UserProfile\":{{}}}}"
        );
        assert_eq!(
            tailscale_observed_node_key(&whois, "100.64.0.2".parse().unwrap()),
            Some(key.clone())
        );
        assert_eq!(
            tailscale_observed_node_key(&whois, "100.64.0.3".parse().unwrap()),
            None
        );
        let bare = format!("{{\"Node\":{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2\"]}}}}");
        assert_eq!(
            tailscale_observed_node_key(&bare, "100.64.0.2".parse().unwrap()),
            Some(key.clone())
        );
        let cidr = format!(
            "{{\"CapMap\":{{}},\"Node\":{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2/32\",\"fd7a:115c:a1e0::2/128\"]}},\"UserProfile\":{{}}}}"
        );
        assert_eq!(
            tailscale_observed_node_key(&cidr, "100.64.0.2".parse().unwrap()),
            Some(key)
        );
        assert_eq!(
            tailscale_observed_node_key(&cidr, "100.64.0.3".parse().unwrap()),
            None
        );
    }

    #[test]
    fn tailscale_observed_key_rejects_node_without_valid_addresses_binding() {
        let key = node_key(b'a');
        let remote = "100.64.0.2".parse().unwrap();
        for node in [
            format!("{{\"Key\":\"{key}\"}}"),
            format!("{{\"Key\":\"{key}\",\"TailscaleIPs\":[\"100.64.0.2\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":\"100.64.0.2:41641\"}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":null}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[100]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:41641\",100]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:41641\",\"garbage\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:0\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:99999\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:+41641\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2:041641\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.064.0.2:41641\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\" 100.64.0.2:41641\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.3:41641\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"fd7a:115c:a1e0::2:41641\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2/31\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2/33\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2/032\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.064.0.2/32\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.3/32\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"100.64.0.2/32\",\"garbage\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"fd7a:115c:a1e0::2/127\"]}}"),
            format!("{{\"Key\":\"{key}\",\"Addresses\":[\"fd7a:115c:a1e0::2/128\"]}}"),
        ] {
            let whois = format!("{{\"Node\":{node}}}");
            assert_eq!(tailscale_observed_node_key(&whois, remote), None, "{node}");
        }
        for whois in ["{\"Node\":\"x\"}", "{\"Node\":null}", "{\"Node\":[]}"] {
            assert_eq!(tailscale_observed_node_key(whois, remote), None, "{whois}");
        }
    }

    #[test]
    fn tailscale_observed_key_reads_status_peers_by_ip() {
        let key = node_key(b'a');
        let other = node_key(b'b');
        let status = format!(
            "{{\"Peer\":{{\"k1\":{{\"NodeKey\":\"{other}\",\"TailscaleIPs\":[\"100.64.0.9\"]}},\"k2\":{{\"PublicKey\":\"{key}\",\"TailscaleIPs\":[\"100.64.0.2\",\"fd7a:115c:a1e0::2\"]}}}}}}"
        );
        assert_eq!(
            tailscale_observed_node_key(&status, "100.64.0.2".parse().unwrap()),
            Some(key)
        );
        assert_eq!(
            tailscale_observed_node_key(&status, "100.64.0.4".parse().unwrap()),
            None
        );
        assert_eq!(
            tailscale_observed_node_key("not json", "100.64.0.2".parse().unwrap()),
            None
        );
        assert_eq!(
            tailscale_observed_node_key("{}", "100.64.0.2".parse().unwrap()),
            None
        );
        let malformed =
            format!("{{\"Node\":{{\"NodeKey\":\"bogus\",\"TailscaleIPs\":[\"100.64.0.2\"]}}}}");
        assert_eq!(
            tailscale_observed_node_key(&malformed, "100.64.0.2".parse().unwrap()),
            None
        );
    }
}
