use std::net::SocketAddr;

fn reserved_port(port: u16) -> bool {
    port == 0
        || matches!(
            port,
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
        )
}

pub fn validate_foundation_address(address: &str) -> Result<SocketAddr, String> {
    let address: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_LOOPBACK_ADDRESS_REQUIRED")?;
    if !address.ip().is_loopback() || reserved_port(address.port()) {
        return Err("DISPOSABLE_FOUNDATION_PORT_REQUIRED".to_owned());
    }
    Ok(address)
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
            matches!(value.octets(), [10, ..] | [172, 16..=31, ..] | [192, 168, ..])
        }
        std::net::IpAddr::V6(_) => false,
    };
    if !private || reserved_port(addr.port()) {
        return Err("PRIVATE_LAN_PORT_REQUIRED".to_owned());
    }
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
