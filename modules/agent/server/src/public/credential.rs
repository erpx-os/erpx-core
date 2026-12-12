//! AES-GCM BYOK credential sealing/opening facade. The sealed form and
//! key ring are deployment configuration; plaintext keys never cross
//! this boundary in logs or errors.
pub use crate::adapters::credential::{
    CredentialKeys, open_ai_key, seal_ai_key, seal_ai_key_random,
};
