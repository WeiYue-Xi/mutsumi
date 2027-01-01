//! The Windows user vault owns this one small record. Keep the endpoint and
//! its bearer key together, separate from configuration backups and logs.
use windows_sys::Win32::Security::Credentials::*;

#[derive(Clone, Copy, Debug, thiserror::Error)]
#[error("Windows credential manager is unavailable")]
pub struct CredentialError;

fn target(production: bool) -> Vec<u16> {
    let name = if production {
        "com.ayangweb.bongo-cat/MutsumiChat/production"
    } else {
        "com.ayangweb.bongo-cat/MutsumiChat/development"
    };
    name.encode_utf16().chain([0]).collect()
}

pub fn read_chat_credential(production: bool) -> Result<Option<Vec<u8>>, CredentialError> {
    let mut ptr = std::ptr::null_mut();
    // SAFETY: the target is null terminated, and CredReadW initializes the
    // output on success. Copy its binary blob before releasing the allocation.
    unsafe {
        if CredReadW(target(production).as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
            return missing().map(|_| None);
        }
        let c = &*ptr;
        let data = if c.CredentialBlobSize == 0 || c.CredentialBlob.is_null() {
            Err(CredentialError)
        } else {
            Ok(Some(
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)
                    .to_vec(),
            ))
        };
        CredFree(ptr.cast());
        data
    }
}

fn missing() -> Result<(), CredentialError> {
    if std::io::Error::last_os_error().raw_os_error() == Some(1168) {
        Ok(())
    } else {
        Err(CredentialError)
    }
}

pub fn write_chat_credential(production: bool, data: Option<&[u8]>) -> Result<(), CredentialError> {
    let mut target = target(production);
    let Some(data) = data else {
        // SAFETY: CredDeleteW borrows the null-terminated name synchronously.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            return missing();
        }
        return Ok(());
    };
    if data.is_empty() || data.len() > 2560 {
        return Err(CredentialError);
    }
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        CredentialBlobSize: data.len() as u32,
        CredentialBlob: data.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: the credential's inputs remain live until CredWriteW returns.
    if unsafe { CredWriteW(&c, 0) } == 0 {
        Err(CredentialError)
    } else {
        Ok(())
    }
}
