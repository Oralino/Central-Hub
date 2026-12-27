//! Notifications on paired phones (T-190): the same ones Windows shows, sent straight to Apple's,
//! Google's or Mozilla's push service. Each is encrypted for one phone (RFC 8291), so the service
//! can't read it, and signed with this PC's own key (VAPID, RFC 8292), kept in Windows Credential
//! Manager. `Sender` is one of the two `ToastSender`s in `lib.rs`; `job_progress` is called for each
//! finished task.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, KeyType, Prk, Salt};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::pairing::{Phones, now_ms};
use super::passkey::{decode, encode, random, sha256};
use crate::notify::{Target, Toast, ToastSender};
use crate::orchestrator::{Job, TaskStatus};
use crate::providers::credentials::CredentialStore;
use crate::providers::http;

const KEY_TARGET: &str = "CentralHub:phone-push";
const TIMEOUT: Duration = Duration::from_secs(15);
/// How long a push service keeps a message for a phone that is off or out of reach.
const KEEP_SECONDS: u32 = 4 * 3600;
/// Push services accept 4096 bytes; the encryption adds about 100.
const MAX_TEXT: usize = 3000;

/// Where and how to reach one phone, from its browser. Saved in `phones.json`; useless to anyone
/// without this PC's signing key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subscription {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    /// Also one quiet notification per running job that counts its tasks.
    #[serde(default)]
    pub progress: bool,
}

/// The push services of Safari, Chrome, Firefox and Edge. The address comes from the phone, so
/// anything else is refused: Central must not be talked into calling other machines.
fn is_push_service(endpoint: &str) -> bool {
    let Some(rest) = endpoint.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Nothing but a plain name: no user, port or backslash that another reader takes differently.
    if !host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return false;
    }
    host == "fcm.googleapis.com"
        || [
            ".push.apple.com",
            ".push.services.mozilla.com",
            ".notify.windows.com",
        ]
        .iter()
        .any(|s| host.ends_with(s))
}

impl Subscription {
    pub fn check(&self) -> Result<(), String> {
        let sized = |text: &str, len: usize| decode(text).is_ok_and(|b| b.len() == len);
        if self.endpoint.len() < 1000
            && is_push_service(&self.endpoint)
            && sized(&self.p256dh, 65)
            && sized(&self.auth, 16)
        {
            Ok(())
        } else {
            Err("This browser's notifications aren't supported.".into())
        }
    }
}

struct Len(usize);
impl KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand<const N: usize>(prk: &Prk, info: &[u8]) -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    prk.expand(&[info], Len(N))
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| "The notification couldn't be encrypted.")?;
    Ok(out)
}

/// The body of one push message: `text` readable only by the phone behind `to`.
fn encrypt(text: &[u8], to: &Subscription) -> Result<Vec<u8>, String> {
    let bad = |_| "The notification couldn't be encrypted.".to_string();
    let (phone_key, auth) = (decode(&to.p256dh)?, decode(&to.auth)?);
    let own = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).map_err(bad)?;
    let own_key = own.compute_public_key().map_err(bad)?;
    let info = [b"WebPush: info\0".as_slice(), &phone_key, own_key.as_ref()].concat();
    let peer = UnparsedPublicKey::new(&ECDH_P256, &phone_key);
    let ikm: [u8; 32] = agree_ephemeral(own, &peer, |shared| {
        expand(&Salt::new(HKDF_SHA256, &auth).extract(shared), &info)
    })
    .map_err(bad)??;
    let salt = random::<16>()?;
    seal(text, &ikm, &salt, own_key.as_ref())
}

fn seal(text: &[u8], ikm: &[u8], salt: &[u8; 16], own_key: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |_| "The notification couldn't be encrypted.".to_string();
    let prk = Salt::new(HKDF_SHA256, salt).extract(ikm);
    let key: [u8; 16] = expand(&prk, b"Content-Encoding: aes128gcm\0")?;
    let nonce: [u8; 12] = expand(&prk, b"Content-Encoding: nonce\0")?;
    let mut body = [text, &[2]].concat();
    LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).map_err(bad)?)
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut body)
        .map_err(bad)?;
    let mut out = salt.to_vec();
    out.extend(4096u32.to_be_bytes());
    out.push(own_key.len() as u8);
    out.extend(own_key);
    out.extend(body);
    Ok(out)
}

/// This PC's signing key, made on first use.
struct Signer(EcdsaKeyPair);

impl Signer {
    fn load(store: &dyn CredentialStore) -> Result<Self, String> {
        let saved = store.load(KEY_TARGET)?;
        let der = match saved.and_then(|s| URL_SAFE_NO_PAD.decode(s.expose()).ok()) {
            Some(der) => der,
            None => {
                let new = EcdsaKeyPair::generate_pkcs8(
                    &ECDSA_P256_SHA256_FIXED_SIGNING,
                    &SystemRandom::new(),
                )
                .map_err(|_| "Windows gave no random numbers.")?;
                store.save(KEY_TARGET, &encode(new.as_ref()))?;
                new.as_ref().to_vec()
            }
        };
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &SystemRandom::new())
            .map(Self)
            .map_err(|_| "The saved notification key can't be read.".into())
    }

    fn public_key(&self) -> String {
        encode(self.0.public_key().as_ref())
    }

    /// The `Authorization` header for one push service, valid for 12 hours.
    fn authorization(&self, endpoint: &str) -> Result<String, String> {
        let origin: String = endpoint
            .splitn(4, '/')
            .take(3)
            .collect::<Vec<_>>()
            .join("/");
        let part = |v: Value| encode(v.to_string().as_bytes());
        let unsigned = format!(
            "{}.{}",
            part(json!({ "typ": "JWT", "alg": "ES256" })),
            part(json!({
                "aud": origin,
                "exp": now_ms() / 1000 + 12 * 3600,
                // Services want a contact; a personal address must not be sent.
                "sub": "mailto:notifications@example.com",
            })),
        );
        let signature = self
            .0
            .sign(&SystemRandom::new(), unsigned.as_bytes())
            .map_err(|_| "The notification couldn't be signed.")?;
        Ok(format!(
            "vapid t={unsigned}.{}, k={}",
            encode(signature.as_ref()),
            self.public_key()
        ))
    }
}

/// One notification as the phone's service worker reads it (`public/phone-sw.js`).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Message {
    pub title: String,
    pub body: String,
    /// A newer one with the same tag takes its place.
    pub tag: String,
    /// The screen it opens, as the page's hash.
    pub open: String,
    /// Shown without a sound: a running job's count.
    pub quiet: bool,
    /// The request Allow and Deny on the notification answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn message(toast: &Toast) -> Message {
    let (open, tag) = match &toast.target {
        Target::Job { job_id } => (
            format!("#/job/{}", encoded(job_id)),
            format!("job-{job_id}"),
        ),
        Target::Task { job_id, task_id } => (
            format!("#/job/{}/{}", encoded(job_id), encoded(task_id)),
            format!("job-{job_id}"),
        ),
        Target::Chat { chat_id } => (
            "#/needs".into(),
            format!(
                "chat-{}",
                toast
                    .approval
                    .as_ref()
                    .or(chat_id.as_ref())
                    .map_or("", |s| s)
            ),
        ),
    };
    Message {
        title: toast.title.clone(),
        body: toast.body.clone(),
        tag,
        open,
        quiet: false,
        approval: toast.approval.clone(),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sends to every phone that turned notifications on. Cheap to clone; sending is off the caller's
/// thread, because a push service can take seconds.
#[derive(Clone)]
pub struct Sender {
    phones: Arc<Mutex<Phones>>,
    store: Arc<dyn CredentialStore>,
    /// Finished tasks last shown per job, so one count isn't sent twice.
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

impl Sender {
    pub fn new(phones: Arc<Mutex<Phones>>, store: Arc<dyn CredentialStore>) -> Self {
        Self {
            phones,
            store,
            counts: Arc::default(),
        }
    }

    /// The key a phone subscribes with.
    pub fn public_key(&self) -> Result<String, String> {
        Signer::load(self.store.as_ref()).map(|s| s.public_key())
    }

    fn targets(&self, progress_only: bool) -> Vec<(String, Subscription)> {
        let phones = lock(&self.phones);
        if !phones.enabled() {
            return Vec::new();
        }
        phones
            .list()
            .iter()
            .filter_map(|p| Some((p.id.clone(), p.push.clone()?)))
            .filter(|(_, s)| s.progress || !progress_only)
            .collect()
    }

    fn send_later(&self, message: Message, progress_only: bool) {
        let targets = self.targets(progress_only);
        if targets.is_empty() {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            crate::guard::caught("a phone notification", || {
                for (phone, to) in targets {
                    if let Err(e) = me.send(&phone, &to, &message) {
                        eprintln!("[phone] a notification wasn't sent: {e}");
                    }
                }
            });
        });
    }

    /// Sends one message now. A phone whose browser gave the address up is not asked again.
    pub fn send(&self, phone: &str, to: &Subscription, message: &Message) -> Result<(), String> {
        let mut message = message.clone();
        while serde_json::to_vec(&message).map_or(0, |v| v.len()) > MAX_TEXT {
            message.body = message
                .body
                .chars()
                .take(message.body.chars().count() / 2)
                .collect();
            if message.body.is_empty() {
                break;
            }
        }
        let text = serde_json::to_vec(&message).map_err(|e| e.to_string())?;
        let body = encrypt(&text, to)?;
        let authorization = Signer::load(self.store.as_ref())?.authorization(&to.endpoint)?;
        let keep = KEEP_SECONDS.to_string();
        // The service swaps a waiting message for a newer one with the same topic.
        let topic = encode(&sha256(message.tag.as_bytes())[..18]);
        let (status, _) = http::post_json(
            &to.endpoint,
            &[
                ("Authorization", &authorization),
                ("Content-Encoding", "aes128gcm"),
                ("Content-Type", "application/octet-stream"),
                ("TTL", &keep),
                ("Urgency", if message.quiet { "normal" } else { "high" }),
                ("Topic", &topic),
            ],
            &body,
            TIMEOUT,
        )?;
        match status {
            200..=299 => Ok(()),
            404 | 410 => {
                let _ = lock(&self.phones).set_push(phone, None);
                Err("this phone turned notifications off".into())
            }
            other => Err(format!("the push service answered {other}")),
        }
    }

    /// A task of a job ended: phones that want progress get the new count. The job's own end comes
    /// through `show`, which takes this notification's place.
    pub fn job_progress(&self, job: &Job) {
        let done = job
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        let total = job.tasks.len();
        if done == 0 || done >= total {
            return;
        }
        {
            let mut counts = lock(&self.counts);
            if counts.get(&job.id) == Some(&done) {
                return;
            }
            counts.insert(job.id.clone(), done);
        }
        let now = job.tasks.iter().find(|t| t.status == TaskStatus::Running);
        self.send_later(
            Message {
                title: format!("{done} of {total} tasks done"),
                body: match now {
                    Some(t) => format!("{}: {}", job.title.trim(), t.title.trim()),
                    None => job.title.trim().to_string(),
                },
                tag: format!("job-{}", job.id),
                open: format!("#/job/{}", encoded(&job.id)),
                quiet: true,
                approval: None,
            },
            true,
        );
    }
}

impl ToastSender for Sender {
    fn show(&self, toast: &Toast) -> Result<(), String> {
        self.send_later(message(toast), false);
        Ok(())
    }
}

/// Windows and the phones get the same notifications.
pub struct Everywhere(pub Vec<Arc<dyn ToastSender>>);

impl ToastSender for Everywhere {
    fn show(&self, toast: &Toast) -> Result<(), String> {
        let results: Vec<_> = self.0.iter().map(|s| s.show(toast)).collect();
        results.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::ToastKind;
    use crate::providers::credentials::MemoryCredentialStore;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey as Verify};

    /// Decrypts like a phone would.
    fn open(body: &[u8], own: EphemeralPrivateKey, own_key: &[u8], auth: &[u8]) -> Vec<u8> {
        let (salt, sender) = (&body[..16], &body[21..86]);
        assert_eq!(body[20], 65);
        let info = [b"WebPush: info\0".as_slice(), own_key, sender].concat();
        let ikm: [u8; 32] =
            agree_ephemeral(own, &UnparsedPublicKey::new(&ECDH_P256, sender), |shared| {
                expand(&Salt::new(HKDF_SHA256, auth).extract(shared), &info).unwrap()
            })
            .unwrap();
        let prk = Salt::new(HKDF_SHA256, salt).extract(&ikm);
        let key: [u8; 16] = expand(&prk, b"Content-Encoding: aes128gcm\0").unwrap();
        let nonce: [u8; 12] = expand(&prk, b"Content-Encoding: nonce\0").unwrap();
        let mut text = body[86..].to_vec();
        let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).unwrap());
        let plain = key
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut text)
            .unwrap();
        assert_eq!(plain.last(), Some(&2));
        plain[..plain.len() - 1].to_vec()
    }

    #[test]
    fn a_phone_can_read_what_is_sent_to_it() {
        let own = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).unwrap();
        let own_key = own.compute_public_key().unwrap();
        let to = Subscription {
            endpoint: "https://web.push.apple.com/x".into(),
            p256dh: encode(own_key.as_ref()),
            auth: encode(&[7; 16]),
            progress: false,
        };
        to.check().unwrap();
        let body = encrypt(b"hello", &to).unwrap();
        assert_eq!(open(&body, own, own_key.as_ref(), &[7; 16]), b"hello");
    }

    /// The last steps against the worked example in RFC 8291, appendix A.
    #[test]
    fn matches_the_rfc_example() {
        let ikm = decode("S4lYMb_L0FxCeq0WhDx813KgSYqU26kOyzWUdsXYyrg").unwrap();
        let salt: [u8; 16] = decode("DGv6ra1nlYgDCS1FRnbzlw")
            .unwrap()
            .try_into()
            .unwrap();
        let key = decode("BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8").unwrap();
        let body = seal(
            b"When I grow up, I want to be a watermelon",
            &ikm,
            &salt,
            &key,
        )
        .unwrap();
        assert_eq!(
            encode(&body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn only_push_services_are_called() {
        for ok in [
            "https://fcm.googleapis.com/fcm/send/a",
            "https://web.push.apple.com/a",
            "https://updates.push.services.mozilla.com/wpush/v2/a",
        ] {
            assert!(is_push_service(ok), "{ok}");
        }
        for bad in [
            "http://fcm.googleapis.com/a",
            "https://fcm.googleapis.com.evil.example/a",
            "https://evilpush.apple.com/a",
            "https://evil.example/.push.apple.com",
            "https://a@b.push.apple.com/a",
            "https://x.push.apple.com:8080/a",
            "https://127.0.0.1/a",
            "https://127.0.0.1\\.push.apple.com/a",
        ] {
            assert!(!is_push_service(bad), "{bad}");
        }
    }

    #[test]
    fn the_signature_is_this_pcs_and_the_key_stays() {
        let store = MemoryCredentialStore::new();
        let signer = Signer::load(&store).unwrap();
        assert_eq!(
            signer.public_key(),
            Signer::load(&store).unwrap().public_key()
        );
        let header = signer
            .authorization("https://web.push.apple.com/abc/def")
            .unwrap();
        let token = header
            .strip_prefix("vapid t=")
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        let (unsigned, signature) = token.rsplit_once('.').unwrap();
        Verify::new(
            &ECDSA_P256_SHA256_FIXED,
            decode(&signer.public_key()).unwrap(),
        )
        .verify(unsigned.as_bytes(), &decode(signature).unwrap())
        .unwrap();
        let claims: Value =
            serde_json::from_slice(&decode(unsigned.split('.').nth(1).unwrap()).unwrap()).unwrap();
        assert_eq!(claims["aud"], "https://web.push.apple.com");
    }

    #[test]
    fn a_notification_opens_its_screen() {
        let toast = |target, approval| Toast {
            kind: ToastKind::Blocked,
            title: "t".into(),
            body: "b".into(),
            target,
            approval,
        };
        let task = Target::Task {
            job_id: "job 1".into(),
            task_id: "t-2".into(),
        };
        assert_eq!(message(&toast(task, None)).open, "#/job/job%201/t-2");
        let chat = Target::Chat {
            chat_id: Some("c".into()),
        };
        let m = message(&toast(chat, Some("a-1".into())));
        assert_eq!((m.open.as_str(), m.tag.as_str()), ("#/needs", "chat-a-1"));
        assert_eq!(m.approval.as_deref(), Some("a-1"));
    }
}
