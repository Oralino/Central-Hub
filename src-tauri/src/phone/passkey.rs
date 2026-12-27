//! Checks the fingerprint or face confirmation a phone sends (WebAuthn, T-188). The phone's
//! passkey signs a one-time challenge; `Challenges` ties each challenge to one phone and one exact
//! action, so a signature can't be reused for something else. Called by `server`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LIFETIME: Duration = Duration::from_secs(120);
const MAX_OPEN: usize = 200;
/// The fixed start of a P-256 public key in SPKI DER; the 65-byte point follows it.
const P256_SPKI: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

pub fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn decode(text: &str) -> Result<Vec<u8>, String> {
    URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| "The phone sent something unreadable.".into())
}

pub fn sha256(bytes: &[u8]) -> Vec<u8> {
    digest(&SHA256, bytes).as_ref().to_vec()
}

pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    SystemRandom::new()
        .fill(&mut out)
        .map_err(|_| "Windows gave no random numbers.")?;
    Ok(out)
}

/// A phone's passkey as saved in `phones.json`. Only the public half, so it is no secret.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passkey {
    pub id: String,
    pub public_key: String,
}

/// What the phone sends back after the owner confirmed.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    pub challenge: String,
    pub id: String,
    pub client_data: String,
    pub auth_data: String,
    pub signature: String,
}

struct Open {
    phone: String,
    action: Vec<u8>,
    until: Instant,
}

/// The challenges handed out and not used yet.
#[derive(Default)]
pub struct Challenges(HashMap<String, Open>);

/// What a confirmation is for: the command and its exact arguments.
pub fn action(cmd: &str, args: &Value) -> Vec<u8> {
    sha256(format!("{cmd}\n{args}").as_bytes())
}

impl Challenges {
    pub fn issue(&mut self, phone: &str, action: Vec<u8>) -> Result<String, String> {
        let now = Instant::now();
        self.0.retain(|_, o| o.until > now);
        if self.0.len() >= MAX_OPEN {
            return Err("Too many confirmations are open. Try again in two minutes.".into());
        }
        let challenge = encode(&random::<32>()?);
        self.0.insert(
            challenge.clone(),
            Open {
                phone: phone.into(),
                action,
                until: now + LIFETIME,
            },
        );
        Ok(challenge)
    }

    /// Uses up `challenge`: true only for the phone and the action it was issued for, in time.
    fn take(&mut self, challenge: &str, phone: &str, action: &[u8]) -> bool {
        self.0
            .remove(challenge)
            .is_some_and(|o| o.phone == phone && o.action == action && o.until > Instant::now())
    }

    /// Checks the page's part of an answer (kind, challenge, address) and uses the challenge up.
    /// Returns the raw bytes, which the signature covers.
    pub fn check_client_data(
        &mut self,
        encoded: &str,
        kind: &str,
        phone: &str,
        action: &[u8],
        origin: &str,
    ) -> Result<Vec<u8>, String> {
        let raw = decode(encoded)?;
        let data: Value =
            serde_json::from_slice(&raw).map_err(|_| "The phone sent something unreadable.")?;
        if !self.take(data["challenge"].as_str().unwrap_or(""), phone, action) {
            return Err("The confirmation expired. Try again.".into());
        }
        if data["type"] != kind || data["origin"] != origin {
            return Err("The confirmation came from another page.".into());
        }
        Ok(raw)
    }

    /// Checks a whole confirmation. `origin` is the address the request came in on.
    pub fn verify(
        &mut self,
        proof: &Proof,
        key: &Passkey,
        phone: &str,
        action: &[u8],
        origin: &str,
    ) -> Result<(), String> {
        let client =
            self.check_client_data(&proof.client_data, "webauthn.get", phone, action, origin)?;
        if proof.id != key.id {
            return Err("That passkey isn't this phone's. Set it up again.".into());
        }
        let auth = decode(&proof.auth_data)?;
        let host = origin.split("://").nth(1).unwrap_or("");
        let host = host.split(':').next().unwrap_or("");
        // 32 bytes of address hash, one of flags (1 = present, 4 = fingerprint, face or PIN).
        if auth.len() < 37 || auth[..32] != sha256(host.as_bytes())[..] {
            return Err("The confirmation came from another page.".into());
        }
        if auth[32] & 0x05 != 0x05 {
            return Err("The phone didn't check that it was you.".into());
        }
        let mut signed = auth;
        signed.extend(sha256(&client));
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point(&key.public_key)?)
            .verify(&signed, &decode(&proof.signature)?)
            .map_err(|_| "The confirmation didn't match this phone's passkey.".into())
    }
}

/// The curve point inside a stored SPKI key; anything but P-256 is refused.
pub fn point(public_key: &str) -> Result<Vec<u8>, String> {
    let der = decode(public_key)?;
    match der.strip_prefix(&P256_SPKI) {
        Some(p) if p.len() == 65 && p[0] == 4 => Ok(p.to_vec()),
        _ => Err("This phone's passkey type isn't supported.".into()),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
    use serde_json::json;

    pub const ORIGIN: &str = "https://pc.example.ts.net";

    /// A pretend phone: signs what a real one would.
    pub struct Phone {
        keys: EcdsaKeyPair,
        pub key: Passkey,
    }

    impl Phone {
        #[allow(clippy::new_without_default)]
        pub fn new() -> Self {
            let rng = SystemRandom::new();
            let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
            let keys =
                EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, der.as_ref(), &rng)
                    .unwrap();
            let mut spki = P256_SPKI.to_vec();
            spki.extend(keys.public_key().as_ref());
            let key = Passkey {
                id: "key-1".into(),
                public_key: encode(&spki),
            };
            Self { keys, key }
        }

        pub fn client_data(kind: &str, challenge: &str, origin: &str) -> String {
            encode(
                json!({ "type": kind, "challenge": challenge, "origin": origin })
                    .to_string()
                    .as_bytes(),
            )
        }

        pub fn sign(&self, challenge: &str, origin: &str, flags: u8) -> Proof {
            let client_data = Self::client_data("webauthn.get", challenge, origin);
            let mut auth = sha256(origin.trim_start_matches("https://").as_bytes());
            auth.extend([flags, 0, 0, 0, 0]);
            let mut signed = auth.clone();
            signed.extend(sha256(&decode(&client_data).unwrap()));
            let signature = self.keys.sign(&SystemRandom::new(), &signed).unwrap();
            Proof {
                challenge: challenge.into(),
                id: self.key.id.clone(),
                client_data,
                auth_data: encode(&auth),
                signature: encode(signature.as_ref()),
            }
        }
    }

    #[test]
    fn a_confirmation_works_once_for_its_phone_and_action() {
        let phone = Phone::new();
        let mut open = Challenges::default();
        let merge = action("merge_pr", &json!({ "jobId": "1" }));
        let other = action("merge_pr", &json!({ "jobId": "2" }));

        let c = open.issue("p1", merge.clone()).unwrap();
        let proof = phone.sign(&c, ORIGIN, 5);
        assert!(
            open.verify(&proof, &phone.key, "p1", &merge, ORIGIN)
                .is_ok()
        );
        assert!(
            open.verify(&proof, &phone.key, "p1", &merge, ORIGIN)
                .is_err(),
            "reused"
        );

        let c = open.issue("p1", merge.clone()).unwrap();
        let proof = phone.sign(&c, ORIGIN, 5);
        assert!(
            open.verify(&proof, &phone.key, "p1", &other, ORIGIN)
                .is_err(),
            "other action"
        );

        let c = open.issue("p1", merge.clone()).unwrap();
        let proof = phone.sign(&c, ORIGIN, 5);
        assert!(
            open.verify(&proof, &phone.key, "p2", &merge, ORIGIN)
                .is_err(),
            "other phone"
        );
    }

    #[test]
    fn refuses_no_fingerprint_another_page_and_another_key() {
        let phone = Phone::new();
        let mut open = Challenges::default();
        let act = action("merge_pr", &json!({}));
        let mut check = |sign: &dyn Fn(&str) -> Proof, key: &Passkey| {
            let c = open.issue("p", act.clone()).unwrap();
            open.verify(&sign(&c), key, "p", &act, ORIGIN)
        };
        assert!(
            check(&|c| phone.sign(c, ORIGIN, 1), &phone.key).is_err(),
            "not verified"
        );
        assert!(check(&|c| phone.sign(c, "https://evil.ts.net", 5), &phone.key).is_err());
        assert!(
            check(&|c| phone.sign(c, ORIGIN, 5), &Phone::new().key).is_err(),
            "other key"
        );
        assert!(check(&|c| phone.sign(c, ORIGIN, 5), &phone.key).is_ok());
    }

    #[test]
    fn only_p256_keys_are_accepted() {
        assert!(point(&Phone::new().key.public_key).is_ok());
        for bad in ["", "AAAA", "not base64!"] {
            assert!(point(bad).is_err(), "{bad}");
        }
    }
}
