use aws_lc_rs::signature::{ED25519, ML_DSA_65, UnparsedPublicKey};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

const ED25519_PUBLIC: usize = 32;
const PUBLIC: usize = ED25519_PUBLIC + 1952;
const ED25519_SIGNATURE: usize = 64;
const SIGNATURE: usize = ED25519_SIGNATURE + 3309;

/// A schelf.store key: an Ed25519 key and an ML-DSA-65 key. Each of its
/// signatures is one by both, and holds only when both do.
pub(crate) struct HybridKey([u8; PUBLIC]);

impl HybridKey {
    pub fn read(encoded: &str) -> Option<Self> {
        let bytes: [u8; PUBLIC] = STANDARD.decode(encoded.trim()).ok()?.try_into().ok()?;
        let (ed25519, ml_dsa) = bytes.split_at(ED25519_PUBLIC);
        UnparsedPublicKey::new(&ED25519, ed25519).parse().ok()?;
        UnparsedPublicKey::new(&ML_DSA_65, ml_dsa).parse().ok()?;
        Some(Self(bytes))
    }

    /// The key's id: the first 16 hex digits of the SHA-256 of its public key.
    pub fn id(&self) -> String {
        Sha256::digest(self.0)[..8]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// Whether `signature`, in base64, is this key's over `body`.
    pub fn signed(&self, body: &[u8], signature: &str) -> bool {
        let Some(signature) = STANDARD
            .decode(signature.trim())
            .ok()
            .filter(|signature| signature.len() == SIGNATURE)
        else {
            return false;
        };
        let (ed25519_key, ml_dsa_key) = self.0.split_at(ED25519_PUBLIC);
        let (ed25519, ml_dsa) = signature.split_at(ED25519_SIGNATURE);
        UnparsedPublicKey::new(&ED25519, ed25519_key)
            .verify(body, ed25519)
            .is_ok()
            && UnparsedPublicKey::new(&ML_DSA_65, ml_dsa_key)
                .verify(body, ml_dsa)
                .is_ok()
    }
}

#[cfg(test)]
pub(crate) mod signer {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair};
    use base64::{Engine, engine::general_purpose::STANDARD};

    use super::HybridKey;

    /// A key the way schelf.store makes one, from a 64-byte seed.
    pub struct Signer {
        ed25519: Ed25519KeyPair,
        ml_dsa: PqdsaKeyPair,
    }

    impl Signer {
        pub fn new(seed: [u8; 64]) -> Self {
            Self {
                ed25519: Ed25519KeyPair::from_seed_unchecked(&seed[..32]).unwrap(),
                ml_dsa: PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, &seed[32..]).unwrap(),
            }
        }

        pub fn public(&self) -> String {
            STANDARD.encode(
                [
                    self.ed25519.public_key().as_ref(),
                    self.ml_dsa.public_key().as_ref(),
                ]
                .concat(),
            )
        }

        pub fn id(&self) -> String {
            HybridKey::read(&self.public()).unwrap().id()
        }

        pub fn sign(&self, body: &[u8]) -> String {
            let mut ml_dsa = vec![0; super::SIGNATURE - super::ED25519_SIGNATURE];
            self.ml_dsa.sign(body, &mut ml_dsa).unwrap();
            STANDARD.encode([self.ed25519.sign(body).as_ref(), &ml_dsa].concat())
        }
    }
}
