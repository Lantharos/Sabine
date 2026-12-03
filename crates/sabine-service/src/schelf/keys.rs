use std::{collections::BTreeMap, time::SystemTime};

use serde::{Deserialize, Serialize};

use super::hybrid::HybridKey;
use crate::release::signing::app_release_payload;
use crate::{AppReleaseManifest, ServiceError, ServiceResult};

const ROOT_KEY: &str = include_str!("../../schelf-root-key.txt");

/// The detached signature beside a signed file, `x.json.sig`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Envelope {
    pub key: String,
    pub sig: String,
}

impl Envelope {
    fn verifies(&self, key: &HybridKey, body: &[u8]) -> bool {
        key.signed(body, &self.sig)
    }
}

#[derive(Deserialize)]
struct StoreKeysFile {
    version: u32,
    issued: String,
    keys: Vec<StoreKeyEntry>,
    #[serde(default)]
    revoked: Vec<String>,
}

#[derive(Deserialize)]
struct StoreKeyEntry {
    id: String,
    public_key: String,
    not_before: String,
    expires: String,
}

/// The store signing keys the root vouches for at one moment.
pub(crate) struct StoreKeys {
    pub issued: SystemTime,
    keys: BTreeMap<String, HybridKey>,
}

impl StoreKeys {
    /// Reads `store-keys.json`, keeping the keys that `root` signed, that
    /// aren't revoked and that are valid at `now`.
    pub fn verify(
        root: &HybridKey,
        body: &[u8],
        envelope: &Envelope,
        now: SystemTime,
    ) -> ServiceResult<Self> {
        if envelope.key != root.id() || !envelope.verifies(root, body) {
            return Err(untrusted(
                "store-keys.json isn't signed by the Schelf root key",
            ));
        }
        let file: StoreKeysFile = serde_json::from_slice(body)
            .map_err(|error| untrusted(&format!("store-keys.json is invalid: {error}")))?;
        if file.version != 2 {
            return Err(untrusted(&format!(
                "store-keys.json has unsupported version {}",
                file.version
            )));
        }
        let mut keys = BTreeMap::new();
        for entry in file.keys {
            if file.revoked.contains(&entry.id)
                || timestamp(&entry.not_before)? > now
                || timestamp(&entry.expires)? <= now
            {
                continue;
            }
            let key = verifying_key(&entry.public_key)?;
            if key.id() != entry.id {
                return Err(untrusted(&format!(
                    "store key {} doesn't match its public key",
                    entry.id
                )));
            }
            keys.insert(entry.id, key);
        }
        Ok(Self {
            issued: timestamp(&file.issued)?,
            keys,
        })
    }

    /// Whether a current store key signed `body`, as `envelope` says.
    pub fn signed(&self, body: &[u8], envelope: &Envelope) -> bool {
        self.keys
            .get(&envelope.key)
            .is_some_and(|key| envelope.verifies(key, body))
    }

    /// Whether a current store key signed the update feed `release`: the one
    /// it names, or any of them when it names none.
    pub fn signed_feed(&self, release: &AppReleaseManifest) -> bool {
        let Ok(payload) = app_release_payload(release) else {
            return false;
        };
        let signed = |key: &HybridKey| key.signed(&payload, &release.signature);
        match &release.key {
            Some(id) => self.keys.get(id).is_some_and(signed),
            None => self.keys.values().any(signed),
        }
    }
}

pub(crate) fn root_key() -> HybridKey {
    HybridKey::read(ROOT_KEY).expect("the built-in Schelf root key is valid")
}

pub(crate) fn timestamp(value: &str) -> ServiceResult<SystemTime> {
    value
        .parse::<jiff::Timestamp>()
        .and_then(SystemTime::try_from)
        .map_err(|error| untrusted(&format!("invalid timestamp {value}: {error}")))
}

fn verifying_key(encoded: &str) -> ServiceResult<HybridKey> {
    HybridKey::read(encoded).ok_or_else(|| untrusted("a Schelf public key is invalid"))
}

pub(crate) fn untrusted(message: &str) -> ServiceError {
    ServiceError::Update(format!("Schelf: {message}"))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::hybrid::signer::Signer;
    use super::*;

    fn signing_key(seed: u8) -> Signer {
        Signer::new([seed; 64])
    }

    /// Someone who broke one of the two algorithms: they hold that half of
    /// key `seed` and a key of their own for the other.
    fn half_of(seed: u8, half: usize) -> Signer {
        let mut stolen = [0xee; 64];
        stolen[half * 32..(half + 1) * 32].fill(seed);
        Signer::new(stolen)
    }

    fn public(key: &Signer) -> HybridKey {
        HybridKey::read(&key.public()).unwrap()
    }

    fn envelope(key: &Signer, body: &[u8]) -> Envelope {
        Envelope {
            key: key.id(),
            sig: key.sign(body),
        }
    }

    fn store_keys_body(store: &Signer, revoked: &[&str]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": 2,
            "issued": "2026-11-03T10:00:00.000Z",
            "keys": [{
                "id": store.id(),
                "public_key": store.public(),
                "not_before": "2026-11-01T00:00:00.000Z",
                "expires": "2027-11-01T00:00:00Z",
            }],
            "revoked": revoked,
        }))
        .unwrap()
    }

    fn now() -> SystemTime {
        timestamp("2026-11-03T12:00:00Z").unwrap()
    }

    fn feed() -> AppReleaseManifest {
        serde_json::from_value(serde_json::json!({
            "app_id": "com.example.tern",
            "version": "1.1.0",
            "published_at": "1793491200",
            "artifacts": {},
            "rollout": 25,
        }))
        .unwrap()
    }

    fn sign_feed(release: &mut AppReleaseManifest, key: &Signer) {
        release.signature.clear();
        release.signature = key.sign(&app_release_payload(release).unwrap());
    }

    fn trusted(root: &Signer, store: &Signer) -> StoreKeys {
        let body = store_keys_body(store, &[]);
        StoreKeys::verify(&public(root), &body, &envelope(root, &body), now()).unwrap()
    }

    #[test]
    fn trusts_store_keys_only_through_the_root() {
        let root = signing_key(1);
        let store = signing_key(2);
        let body = store_keys_body(&store, &[]);
        let keys = trusted(&root, &store);
        let mut release = feed();
        sign_feed(&mut release, &store);
        assert!(keys.signed_feed(&release));

        let impostor = signing_key(3);
        assert!(
            StoreKeys::verify(&public(&root), &body, &envelope(&impostor, &body), now()).is_err()
        );
        let mut tampered = body.clone();
        tampered.extend_from_slice(b" ");
        assert!(
            StoreKeys::verify(&public(&root), &tampered, &envelope(&root, &body), now()).is_err()
        );
    }

    #[test]
    fn breaking_one_of_the_two_algorithms_forges_nothing() {
        let root = signing_key(1);
        let store = signing_key(2);
        let keys = trusted(&root, &store);
        let planted = store_keys_body(&signing_key(3), &[]);
        for half in [0, 1] {
            let forged = Envelope {
                key: root.id(),
                ..envelope(&half_of(1, half), &planted)
            };
            assert!(StoreKeys::verify(&public(&root), &planted, &forged, now()).is_err());
            let mut release = feed();
            release.key = Some(store.id());
            sign_feed(&mut release, &half_of(2, half));
            assert!(!keys.signed_feed(&release));
        }
    }

    #[test]
    fn drops_revoked_and_expired_store_keys() {
        let root = signing_key(1);
        let store = signing_key(2);
        let mut release = feed();
        sign_feed(&mut release, &store);

        let revoked = store_keys_body(&store, &[&store.id()]);
        let keys =
            StoreKeys::verify(&public(&root), &revoked, &envelope(&root, &revoked), now()).unwrap();
        assert!(!keys.signed_feed(&release));

        let body = store_keys_body(&store, &[]);
        let later = now() + Duration::from_secs(400 * 24 * 60 * 60);
        let keys =
            StoreKeys::verify(&public(&root), &body, &envelope(&root, &body), later).unwrap();
        assert!(!keys.signed_feed(&release));
    }

    #[test]
    fn feeds_name_the_key_that_signed_them() {
        let root = signing_key(1);
        let store = signing_key(2);
        let keys = trusted(&root, &store);
        let mut release = feed();
        release.key = Some(store.id());
        sign_feed(&mut release, &store);
        assert!(keys.signed_feed(&release));

        release.key = Some("0000000000000000".into());
        sign_feed(&mut release, &store);
        assert!(!keys.signed_feed(&release));

        release.key = None;
        release.rollout = Some(100);
        assert!(!keys.signed_feed(&release));
    }

    #[test]
    fn key_ids_match_the_stores() {
        assert_eq!(root_key().id(), "268e9bd7b71d8108");
    }
}
