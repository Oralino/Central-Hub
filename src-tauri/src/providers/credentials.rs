//! Windows Credential Manager wrapper for provider API keys (`CentralHub:<provider>`).
//! Keys never leave this module for config files, logs, errors, or UI payloads; only
//! `configured: bool` and an optional last-4 mask cross to the UI. Unit tests use
//! `MemoryCredentialStore` so they never touch the owner's real Credential Manager.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use serde::Serialize;

use crate::store::model::ProviderKind;

/// Target name prefix in Windows Credential Manager.
pub const TARGET_PREFIX: &str = "CentralHub:";

/// An API key kept in memory only for immediate use on an outgoing request header.
/// `Debug` is redacted and memory is zeroed on drop.
#[derive(Clone)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        // SAFETY: overwriting the string's byte buffer before deallocation keeps valid UTF-8
        // (all zeros) until the backing Vec is freed immediately after `drop`.
        unsafe {
            for byte in self.0.as_mut_vec() {
                std::ptr::write_volatile(byte, 0);
            }
        }
    }
}

/// Safe UI-facing status of one provider's API key. Never contains the secret itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyStatus {
    pub provider: String,
    pub configured: bool,
    pub masked: Option<String>,
}

/// Backing store for provider credentials. Production uses `WindowsCredentialStore`;
/// tests use `MemoryCredentialStore`.
pub trait CredentialStore: Send + Sync {
    fn save(&self, target: &str, secret: &str) -> Result<(), String>;
    fn load(&self, target: &str) -> Result<Option<SecretString>, String>;
    fn delete(&self, target: &str) -> Result<(), String>;
}

/// In-memory credential store for unit tests.
#[derive(Debug, Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<HashMap<String, String>>,
}

impl MemoryCredentialStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn save(&self, target: &str, secret: &str) -> Result<(), String> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(target.to_string(), secret.to_string());
        Ok(())
    }

    fn load(&self, target: &str) -> Result<Option<SecretString>, String> {
        Ok(self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(target)
            .cloned()
            .map(SecretString::new))
    }

    fn delete(&self, target: &str) -> Result<(), String> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(target);
        Ok(())
    }
}

/// Windows Credential Manager store backed by `CredWriteW` / `CredReadW` / `CredDeleteW`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsCredentialStore;

impl CredentialStore for WindowsCredentialStore {
    fn save(&self, target: &str, secret: &str) -> Result<(), String> {
        win::write(target, secret)
    }

    fn load(&self, target: &str) -> Result<Option<SecretString>, String> {
        win::read(target)
    }

    fn delete(&self, target: &str) -> Result<(), String> {
        win::delete(target)
    }
}

/// Maps accepted provider aliases onto canonical credential keys.
pub fn canonical_provider(provider: &str) -> Result<&'static str, String> {
    match ProviderKind::from_id(provider) {
        Some(ProviderKind::AnthropicApi) => Ok("anthropic"),
        Some(ProviderKind::OpenAi | ProviderKind::Codex) => Ok("openai"),
        Some(ProviderKind::GrokApi) => Ok("xai"),
        Some(ProviderKind::FreeLlmApi) => Ok("freellm"),
        _ => Err(
            "Unknown API key provider. Expected 'anthropic', 'openai', 'xai', or 'freellm'.".into(),
        ),
    }
}

/// Credential Manager target name (`CentralHub:<provider>`).
pub fn target_name(provider: &str) -> Result<String, String> {
    let canon = canonical_provider(provider)?;
    Ok(format!("{TARGET_PREFIX}{canon}"))
}

/// Returns a safe last-4 mask for keys of at least 8 characters, or `••••` for shorter
/// non-empty keys so short keys are never exposed in full.
pub fn mask_key(key: &str) -> Option<String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let count = trimmed.chars().count();
    if count >= 8 {
        let tail: String = trimmed.chars().skip(count - 4).collect();
        Some(format!("••••{tail}"))
    } else {
        Some("••••".to_string())
    }
}

/// Validates and stores an API key, returning only its safe `KeyStatus`.
pub fn save_provider_key(
    store: &dyn CredentialStore,
    provider: &str,
    key: &str,
) -> Result<KeyStatus, String> {
    let canon = canonical_provider(provider)?;
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("API key cannot be empty.".into());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("API key contains invalid control characters.".into());
    }
    let target = format!("{TARGET_PREFIX}{canon}");
    store.save(&target, trimmed)?;
    Ok(KeyStatus {
        provider: canon.to_string(),
        configured: true,
        masked: mask_key(trimmed),
    })
}

/// Loads an API key from `store` without logging or leaking it.
pub fn load_provider_key(
    store: &dyn CredentialStore,
    provider: &str,
) -> Result<Option<SecretString>, String> {
    let target = target_name(provider)?;
    store.load(&target)
}

/// Deletes an API key from `store` (idempotent if already absent).
pub fn delete_provider_key_with(
    store: &dyn CredentialStore,
    provider: &str,
) -> Result<KeyStatus, String> {
    let canon = canonical_provider(provider)?;
    let target = format!("{TARGET_PREFIX}{canon}");
    store.delete(&target)?;
    Ok(KeyStatus {
        provider: canon.to_string(),
        configured: false,
        masked: None,
    })
}

/// Checks whether a key is stored and returns only `configured` + masked last 4.
pub fn provider_key_status(
    store: &dyn CredentialStore,
    provider: &str,
) -> Result<KeyStatus, String> {
    let canon = canonical_provider(provider)?;
    let target = format!("{TARGET_PREFIX}{canon}");
    let secret = store.load(&target)?;
    let (configured, masked) = match secret {
        Some(s) => (true, mask_key(s.expose())),
        None => (false, None),
    };
    Ok(KeyStatus {
        provider: canon.to_string(),
        configured,
        masked,
    })
}

/// Tauri command: saves a provider API key into Windows Credential Manager (`CentralHub:<provider>`).
#[tauri::command]
pub async fn set_provider_key(provider: String, key: String) -> Result<KeyStatus, String> {
    crate::guard::answered(async move {
        tauri::async_runtime::spawn_blocking(move || {
            save_provider_key(&WindowsCredentialStore, &provider, &key)
        })
        .await
        .map_err(|e| format!("Failed to store credential: {e}"))?
    })
    .await
}

/// Tauri command: deletes a provider API key from Windows Credential Manager.
#[tauri::command]
pub async fn delete_provider_key(provider: String) -> Result<KeyStatus, String> {
    crate::guard::answered(async move {
        tauri::async_runtime::spawn_blocking(move || {
            delete_provider_key_with(&WindowsCredentialStore, &provider)
        })
        .await
        .map_err(|e| format!("Failed to delete credential: {e}"))?
    })
    .await
}

#[cfg(windows)]
mod win {
    use super::SecretString;
    use std::ffi::c_void;
    use std::io;
    use std::ptr;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
    const CRED_MAX_CREDENTIAL_BLOB_SIZE: usize = 5 * 512;
    const ERROR_NOT_FOUND: i32 = 1168;

    #[allow(clippy::upper_case_acronyms)]
    #[repr(C)]
    struct FILETIME {
        low_date_time: u32,
        high_date_time: u32,
    }

    #[allow(clippy::upper_case_acronyms)]
    #[repr(C)]
    struct CREDENTIALW {
        flags: u32,
        cred_type: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FILETIME,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const CREDENTIALW, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            cred_type: u32,
            flags: u32,
            credential: *mut *mut CREDENTIALW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    struct CredGuard(*mut CREDENTIALW);
    impl Drop for CredGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `CredReadW` and is freed once on drop.
                unsafe { CredFree(self.0.cast()) };
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn write(target: &str, secret: &str) -> Result<(), String> {
        let mut target_w = to_wide(target);
        let mut user_w = to_wide("CentralHub");
        // Windows Generic Credentials store password blobs as UTF-16LE without trailing NUL.
        let mut blob: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if blob.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE {
            for b in &mut blob {
                // SAFETY: wipe before returning an error.
                unsafe { std::ptr::write_volatile(b, 0) };
            }
            return Err("API key exceeds Windows Credential Manager maximum size.".into());
        }

        let cred = CREDENTIALW {
            flags: 0,
            cred_type: CRED_TYPE_GENERIC,
            target_name: target_w.as_mut_ptr(),
            comment: ptr::null_mut(),
            last_written: FILETIME {
                low_date_time: 0,
                high_date_time: 0,
            },
            credential_blob_size: blob.len() as u32,
            credential_blob: blob.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null_mut(),
            target_alias: ptr::null_mut(),
            user_name: user_w.as_mut_ptr(),
        };

        // SAFETY: all pointers inside `cred` point to live buffers for the duration of the call.
        let ok = unsafe { CredWriteW(&cred, 0) };
        for b in &mut blob {
            // SAFETY: clear temporary key bytes after writing.
            unsafe { std::ptr::write_volatile(b, 0) };
        }
        if ok == 0 {
            let err = io::Error::last_os_error();
            return Err(format!(
                "Could not save credential to Windows Credential Manager: {err}"
            ));
        }
        Ok(())
    }

    pub fn read(target: &str) -> Result<Option<SecretString>, String> {
        let target_w = to_wide(target);
        let mut raw: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: `target_w` is NUL-terminated and `raw` receives an allocated credential on success.
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) };
        if ok == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND) {
                return Ok(None);
            }
            return Err(format!(
                "Could not read credential from Windows Credential Manager: {err}"
            ));
        }
        let _guard = CredGuard(raw);
        // SAFETY: `CredReadW` succeeded so `raw` is non-null and valid until `_guard` drops.
        let cred = unsafe { &*raw };
        if cred.credential_blob.is_null() || cred.credential_blob_size == 0 {
            return Ok(None);
        }
        // SAFETY: `credential_blob` has `credential_blob_size` readable bytes.
        let bytes = unsafe {
            std::slice::from_raw_parts(cred.credential_blob, cred.credential_blob_size as usize)
        };
        decode_blob(bytes).map(Some)
    }

    pub fn delete(target: &str) -> Result<(), String> {
        let target_w = to_wide(target);
        // SAFETY: `target_w` is NUL-terminated.
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NOT_FOUND) {
                return Ok(());
            }
            return Err(format!(
                "Could not delete credential from Windows Credential Manager: {err}"
            ));
        }
        Ok(())
    }

    pub(super) fn decode_blob(bytes: &[u8]) -> Result<SecretString, String> {
        // Support UTF-8 blobs written by external tools (contain no NUL bytes) as well as
        // standard Windows UTF-16LE blobs.
        if !bytes.contains(&0)
            && let Ok(s) = std::str::from_utf8(bytes)
        {
            return Ok(SecretString::new(s.trim_end_matches('\0')));
        }
        if bytes.len().is_multiple_of(2) {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            if let Ok(s) = String::from_utf16(&units) {
                return Ok(SecretString::new(s.trim_end_matches('\0')));
            }
        }
        String::from_utf8(bytes.to_vec())
            .map(|s| SecretString::new(s.trim_end_matches('\0')))
            .map_err(|_| "Stored credential could not be decoded.".to_string())
    }
}

#[cfg(not(windows))]
mod win {
    use super::SecretString;

    pub fn write(_target: &str, _secret: &str) -> Result<(), String> {
        Err("Windows Credential Manager is only available on Windows.".into())
    }

    pub fn read(_target: &str) -> Result<Option<SecretString>, String> {
        Err("Windows Credential Manager is only available on Windows.".into())
    }

    pub fn delete(_target: &str) -> Result<(), String> {
        Err("Windows Credential Manager is only available on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_save_load_delete_and_mask() {
        let store = MemoryCredentialStore::new();
        assert_eq!(
            provider_key_status(&store, "anthropic").unwrap(),
            KeyStatus {
                provider: "anthropic".into(),
                configured: false,
                masked: None,
            }
        );

        let saved =
            save_provider_key(&store, "anthropic_api", "  sk-ant-api03-secret-9876  ").unwrap();
        assert_eq!(saved.provider, "anthropic");
        assert!(saved.configured);
        assert_eq!(saved.masked.as_deref(), Some("••••9876"));

        let loaded = load_provider_key(&store, "anthropic").unwrap().unwrap();
        assert_eq!(loaded.expose(), "sk-ant-api03-secret-9876");
        assert_eq!(format!("{loaded:?}"), "[REDACTED]");

        let deleted = delete_provider_key_with(&store, "anthropic").unwrap();
        assert!(!deleted.configured);
        assert_eq!(deleted.masked, None);
        assert!(load_provider_key(&store, "anthropic").unwrap().is_none());
        // Deleting again is a no-op.
        assert!(delete_provider_key_with(&store, "anthropic").is_ok());
    }

    #[test]
    fn short_or_empty_keys_are_handled_safely() {
        let store = MemoryCredentialStore::new();
        assert!(save_provider_key(&store, "openai", "   ").is_err());
        assert!(save_provider_key(&store, "openai", "sk-123\n456").is_err());
        assert!(save_provider_key(&store, "unknown", "sk-12345678").is_err());

        let short = save_provider_key(&store, "openai", "123456").unwrap();
        assert_eq!(short.masked.as_deref(), Some("••••"));
        assert!(!short.masked.as_deref().unwrap().contains("1234"));

        let fl = save_provider_key(&store, "freeLlmApi", "gw-token-abcdef12").unwrap();
        assert_eq!(fl.provider, "freellm");
        assert!(fl.configured);
        assert_eq!(fl.masked.as_deref(), Some("••••ef12"));

        let xai = save_provider_key(&store, "grokApi", "xai-secret-9012").unwrap();
        assert_eq!(xai.provider, "xai");
        assert!(xai.configured);
        assert_eq!(xai.masked.as_deref(), Some("••••9012"));
        assert_eq!(canonical_provider("xai").unwrap(), "xai");
        assert_eq!(canonical_provider("grok_api").unwrap(), "xai");
        assert_eq!(canonical_provider("grokApi").unwrap(), "xai");
        assert_eq!(
            load_provider_key(&store, "grok_api")
                .unwrap()
                .unwrap()
                .expose(),
            "xai-secret-9012"
        );
        assert!(canonical_provider("unknown").unwrap_err().contains("'xai'"));
    }

    #[test]
    fn key_status_serialization_never_leaks_secret() {
        let status = KeyStatus {
            provider: "openai".into(),
            configured: true,
            masked: mask_key("sk-proj-supersecret-abcd"),
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(!json.contains("supersecret"));
        assert!(json.contains("••••abcd"));
    }

    #[cfg(windows)]
    #[test]
    fn decodes_utf16le_and_utf8_credential_blobs() {
        let utf16: Vec<u8> = "sk-ant-1234"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(win::decode_blob(&utf16).unwrap().expose(), "sk-ant-1234");
        assert_eq!(
            win::decode_blob(b"sk-openai-5678").unwrap().expose(),
            "sk-openai-5678"
        );
    }
}
