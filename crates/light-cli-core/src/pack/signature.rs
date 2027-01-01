//! Signature Strategy for packs (Ed25519 via `ring`, feature `signature`).

use crate::error::{Error, Result};

/// Strategy: verify a detached signature over `message`.
pub trait SignatureVerifier {
    /// Verify `signature` over `message`; error on mismatch/invalid key.
    fn verify(&self, message: &[u8], signature: &[u8]) -> Result<()>;
}

#[cfg(feature = "signature")]
mod ed25519 {
    use super::*;
    use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};

    /// Ed25519 verifier backed by `ring`.
    #[derive(Debug, Clone)]
    pub struct Ed25519Verifier {
        pubkey: [u8; 32],
    }

    impl Ed25519Verifier {
        /// Build from a 32-byte public key.
        pub fn from_pubkey_bytes(bytes: &[u8]) -> Result<Self> {
            if bytes.len() != 32 {
                return Err(Error::PackKeyInvalid(
                    "public key must be 32 bytes".to_owned(),
                ));
            }
            let mut pubkey = [0u8; 32];
            pubkey.copy_from_slice(bytes);
            Ok(Self { pubkey })
        }

        /// Build from a hex 32-byte public key string.
        pub fn from_hex_pubkey(hex_str: &str) -> Result<Self> {
            Self::from_pubkey_bytes(&crate::pack::parse_hex_key(hex_str)?)
        }
    }

    impl SignatureVerifier for Ed25519Verifier {
        fn verify(&self, message: &[u8], signature: &[u8]) -> Result<()> {
            if signature.len() != 64 {
                return Err(Error::PackSignatureInvalid(
                    "signature must be 64 bytes".to_owned(),
                ));
            }
            let key = UnparsedPublicKey::new(&ED25519, &self.pubkey);
            key.verify(message, signature).map_err(|_| {
                Error::PackSignatureInvalid("signature verification failed".to_owned())
            })?;
            Ok(())
        }
    }

    /// Sign `message` with a 32-byte Ed25519 seed.
    pub fn sign_bytes(seed: &[u8], message: &[u8]) -> Result<Vec<u8>> {
        if seed.len() != 32 {
            return Err(Error::PackKeyInvalid(
                "signing key seed must be 32 bytes".to_owned(),
            ));
        }
        let mut seed32 = [0u8; 32];
        seed32.copy_from_slice(seed);
        let key_pair = Ed25519KeyPair::from_seed_unchecked(&seed32)
            .map_err(|e| Error::PackKeyInvalid(e.to_string()))?;
        Ok(key_pair.sign(message).as_ref().to_vec())
    }

    /// Generate a random 32-byte seed and its derived public key.
    pub fn generate_keypair() -> Result<([u8; 32], [u8; 32])> {
        use ring::rand::{SecureRandom, SystemRandom};
        let mut seed = [0u8; 32];
        SystemRandom::new()
            .fill(&mut seed)
            .map_err(|e| Error::PackKeyInvalid(e.to_string()))?;
        let pubkey = pubkey_from_seed(&seed)?;
        Ok((seed, pubkey))
    }

    /// Derive the public key from a 32-byte seed.
    pub fn pubkey_from_seed(seed: &[u8]) -> Result<[u8; 32]> {
        if seed.len() != 32 {
            return Err(Error::PackKeyInvalid(
                "signing key seed must be 32 bytes".to_owned(),
            ));
        }
        let mut seed32 = [0u8; 32];
        seed32.copy_from_slice(seed);
        let key_pair = Ed25519KeyPair::from_seed_unchecked(&seed32)
            .map_err(|e| Error::PackKeyInvalid(e.to_string()))?;
        let mut out = [0u8; 32];
        out.copy_from_slice(key_pair.public_key().as_ref());
        Ok(out)
    }
}

#[cfg(feature = "signature")]
pub use ed25519::{Ed25519Verifier, generate_keypair, pubkey_from_seed, sign_bytes};

#[cfg(not(feature = "signature"))]
mod disabled {
    use super::*;

    /// Placeholder verifier: signature feature disabled.
    #[derive(Debug, Clone)]
    pub struct Ed25519Verifier;

    impl Ed25519Verifier {
        /// Always errors: signature feature is disabled.
        pub fn from_pubkey_bytes(_bytes: &[u8]) -> Result<Self> {
            Err(Error::PackSignatureInvalid(
                "signature feature not enabled".to_owned(),
            ))
        }
        /// Always errors: signature feature is disabled.
        pub fn from_hex_pubkey(_hex_str: &str) -> Result<Self> {
            Err(Error::PackSignatureInvalid(
                "signature feature not enabled".to_owned(),
            ))
        }
    }

    impl SignatureVerifier for Ed25519Verifier {
        fn verify(&self, _message: &[u8], _signature: &[u8]) -> Result<()> {
            Err(Error::PackSignatureInvalid(
                "signature feature not enabled".to_owned(),
            ))
        }
    }

    /// Signing requires the `signature` feature.
    pub fn sign_bytes(_seed: &[u8], _message: &[u8]) -> Result<Vec<u8>> {
        Err(Error::PackSignatureInvalid(
            "signature feature not enabled".to_owned(),
        ))
    }

    /// Key generation requires the `signature` feature.
    pub fn generate_keypair() -> Result<([u8; 32], [u8; 32])> {
        Err(Error::PackSignatureInvalid(
            "signature feature not enabled".to_owned(),
        ))
    }

    /// Public-key derivation requires the `signature` feature.
    pub fn pubkey_from_seed(_seed: &[u8]) -> Result<[u8; 32]> {
        Err(Error::PackSignatureInvalid(
            "signature feature not enabled".to_owned(),
        ))
    }
}

#[cfg(not(feature = "signature"))]
pub use disabled::{Ed25519Verifier, generate_keypair, pubkey_from_seed, sign_bytes};
