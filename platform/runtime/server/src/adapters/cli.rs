use std::net::SocketAddr;

pub fn validate_foundation_address(address: &str) -> Result<SocketAddr, String> {
    let address: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_LOOPBACK_ADDRESS_REQUIRED")?;
    if !address.ip().is_loopback()
        || address.port() == 0
        || matches!(
            address.port(),
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
        )
    {
        return Err("DISPOSABLE_FOUNDATION_PORT_REQUIRED".to_owned());
    }
    Ok(address)
}

pub fn validate_lan_address(address: &str) -> Result<SocketAddr, String> {
    let address: SocketAddr = address
        .parse()
        .map_err(|_| "EXPLICIT_LAN_ADDRESS_REQUIRED".to_owned())?;
    let private = match address.ip() {
        std::net::IpAddr::V4(value) => value.is_private(),
        std::net::IpAddr::V6(_) => false,
    };
    if !private
        || address.port() == 0
        || matches!(
            address.port(),
            3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
        )
    {
        return Err("PRIVATE_LAN_PORT_REQUIRED".to_owned());
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_lan_addresses_are_accepted() {
        for address in ["192.168.1.50:3443", "10.0.0.8:8443", "172.16.0.9:9443"] {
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
            "192.168.1.50:3100",
            "192.168.1.50:5432",
            "192.168.1.50:3201",
            "192.168.1.50:0",
            "[fe80::1]:3443",
            "192.168.1.50",
            "lan.example.test:3443",
        ] {
            assert!(validate_lan_address(address).is_err(), "{address}");
        }
    }
}
