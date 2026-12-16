//! Native R3 payment-batch write slice
//! (`POST people/payments/batches`,
//! `POST people/payments/batches/{id}/retry|approve|export|confirm|import-result`):
//! Pg owner reads/units, finance/file/statutory ports and router.
//! Composition mounts `router_with_ports_external`; `router`
//! answers 503 from the fail-closed ports until bound. No
//! TypeScript SQL remains here.

pub use crate::adapters::native_r3_payment_batches::*;
