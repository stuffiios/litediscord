use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedAccount {
    pub user: crate::model::User,
    #[serde(default)]
    pub bot: bool,
    pub label: String,
    pub last_used: i64,
    pub token_valid: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct AccountStore {
    pub accounts: Vec<SavedAccount>,
    pub active_user_id: Option<String>,
}

impl AccountStore {
    pub fn load() -> anyhow::Result<Self> {
        match std::fs::read(crate::config::dir().join("accounts.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let dir = crate::config::dir();
        std::fs::create_dir_all(&dir)?;
        let temp = dir.join("accounts.json.tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temp, dir.join("accounts.json"))?;
        Ok(())
    }
}

#[cfg(windows)]
mod credentials {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::*;

    fn target(id: &str) -> Vec<u16> {
        format!("discord-lite-client/{id}").encode_utf16().chain([0]).collect()
    }

    pub fn put(id: &str, token: &str) -> anyhow::Result<()> {
        let mut name = target(id);
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            CredentialBlob: token.as_ptr().cast_mut(),
            CredentialBlobSize: token.len().try_into()?,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // Windows copies the target and blob during the call.
        unsafe { CredWriteW(&credential, 0)?; }
        Ok(())
    }

    pub fn get(id: &str) -> anyhow::Result<Option<String>> {
        let name = target(id);
        let mut credential = std::ptr::null_mut();
        match unsafe { CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, 0, &mut credential) } {
            Ok(()) => {},
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        // Copy the secret before freeing Windows' allocation.
        unsafe {
            let blob = &*credential;
            let value = if blob.CredentialBlobSize == 0 {
                Ok(None)
            } else {
                let bytes = std::slice::from_raw_parts(blob.CredentialBlob, blob.CredentialBlobSize as usize);
                std::str::from_utf8(bytes).map(|token| Some(token.to_owned()))
            };
            CredFree(credential.cast());
            Ok(value?)
        }
    }

    pub fn remove(id: &str) -> anyhow::Result<()> {
        let name = target(id);
        match unsafe { CredDeleteW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, 0) } {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(not(windows))]
mod credentials {
    pub fn put(_: &str, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("Saved accounts require Windows Credential Manager in this build.")
    }
    pub fn get(_: &str) -> anyhow::Result<Option<String>> {
        anyhow::bail!("Saved accounts require Windows Credential Manager in this build.")
    }
    pub fn remove(_: &str) -> anyhow::Result<()> {
        anyhow::bail!("Saved accounts require Windows Credential Manager in this build.")
    }
}

pub use credentials::{get, put, remove};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_metadata_serializes_without_credentials() {
        let state = AccountStore {
            active_user_id: Some("42".to_owned()),
            accounts: vec![SavedAccount {
                user: serde_json::from_value(serde_json::json!({"id":"42","username":"alt"})).unwrap(),
                bot: false,
                label: "Alt".to_owned(),
                last_used: 100,
                token_valid: true,
            }],
        };
        let json = serde_json::to_value(&state).unwrap();
        assert!(json["accounts"][0].get("token").is_none());
        let loaded: AccountStore = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.active_user_id.as_deref(), Some("42"));
        assert_eq!(loaded.accounts[0].label, "Alt");
    }
}
