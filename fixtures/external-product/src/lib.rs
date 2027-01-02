use erpx_catalog::{Dependency, Manifest, Migration, ProductId, Surface, Version, package_digest};

pub const PACKAGE: &[u8] = b"example-kitchen-package-v1";

pub fn manifest() -> Manifest {
    Manifest {
        schema: 1,
        product_id: ProductId::new("external.example.kitchen").unwrap(),
        owner: "kitchen-team".to_string(),
        publisher: "Example Kitchen Ltd".to_string(),
        version: Version::new(1, 4, 0),
        digest: package_digest(PACKAGE),
        signature: None,
        provides_api_major: 3,
        requires_api_major_min: 2,
        surfaces: vec![Surface::Standalone, Surface::Shell, Surface::Window],
        permissions: vec!["kitchen.read".to_string(), "kitchen.write".to_string()],
        routes: vec!["/kitchen".to_string(), "/kitchen/orders".to_string()],
        entrypoint: "/kitchen".to_string(),
        depends_on: vec![Dependency {
            module: "pos".to_string(),
            min_version: Version::new(2, 0, 0),
        }],
        companies: vec!["acme".to_string()],
        migration: Migration {
            id: "kitchen-0001".to_string(),
            reversible: true,
        },
        default_workflow: None,
    }
}

pub fn unsigned() -> Result<(String, &'static [u8]), erpx_catalog::Error> {
    Ok((manifest().to_json()?, PACKAGE))
}
