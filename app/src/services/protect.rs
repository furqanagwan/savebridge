//! Encrypts small secrets so that only this Windows user can read them (DPAPI).

use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
};
use windows::core::PCWSTR;

pub fn seal(secret: &[u8]) -> anyhow::Result<Vec<u8>> {
    convert(secret, |input, output| {
        // SAFETY: both point to values that outlive the call.
        unsafe { CryptProtectData(input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, output) }
    })
}

pub fn open(sealed: &[u8]) -> anyhow::Result<Vec<u8>> {
    convert(sealed, |input, output| {
        // SAFETY: both point to values that outlive the call.
        unsafe { CryptUnprotectData(input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, output) }
    })
}

fn convert(
    data: &[u8],
    call: impl FnOnce(&CRYPT_INTEGER_BLOB, &mut CRYPT_INTEGER_BLOB) -> windows::core::Result<()>,
) -> anyhow::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into()?, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    call(&input, &mut output)?;
    // SAFETY: Windows allocated the output, which is copied and then freed once.
    unsafe {
        let copy = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_what_it_sealed() {
        let sealed = seal(b"secret").unwrap();
        assert!(!sealed.windows(6).any(|part| part == b"secret"));
        assert_eq!(open(&sealed).unwrap(), b"secret");
        assert!(open(b"nonsense").is_err());
    }
}
