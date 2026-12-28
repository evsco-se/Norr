//! Profile-local password storage. DPAPI uses the signed-in Windows account.
//! The index is encrypted at rest. Each password is protected separately so
//! opening the manager only decrypts metadata and the selected login, if any.

use crate::navigation::Settings;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use url::Url;
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, CRYPT_INTEGER_BLOB,
            CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::PCWSTR,
};
use zeroize::{Zeroize, Zeroizing};

const FILE: &str = "passwords.dpapi";
const MAX_FILE: usize = 16 * 1024 * 1024;
const READ_ERROR: &str = "Det gick inte att öppna lösenordsvalvet med det här Windows-kontot.";
const SAVE_ERROR: &str = "Det gick inte att spara lösenordsvalvet.";
const FULL: &str = "Lösenordsvalvet är fullt.";
const INVALID_SITE: &str = "Ange en giltig HTTPS-adress utan inloggningsuppgifter.";
const MISSING: &str = "Inloggningen finns inte för den här webbplatsen.";

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub origin: String,
    pub username: String,
}

#[derive(Serialize, Deserialize)]
struct Login {
    entry: Entry,
    protected: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
enum Index {
    V1(Vec<Login>),
}

impl Default for Index {
    fn default() -> Self {
        Self::V1(Vec::new())
    }
}

pub fn origin(url: &str) -> Option<String> {
    // URL parsers can silently discard empty userinfo or normalize ambiguous
    // separators. Only accept an explicit HTTPS authority.
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if !scheme.eq_ignore_ascii_case("https")
        || authority.is_empty()
        || authority.contains('@')
        || url.contains('\\')
        || url.chars().any(char::is_control)
    {
        return None;
    }
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?.trim_end_matches('.');
    if host.is_empty() || host == "invalid" || host.ends_with(".invalid") {
        return None;
    }
    Some(parsed.origin().ascii_serialization())
}

pub fn list(dir: &Path) -> Result<Vec<Entry>, String> {
    Ok(load(dir)?.into_iter().map(|login| login.entry).collect())
}

pub fn put(
    dir: &Path,
    id: Option<&str>,
    site: &str,
    username: &str,
    password: &str,
) -> Result<(), String> {
    let origin = origin(site).ok_or(INVALID_SITE)?;
    if password.is_empty() {
        return Err("Ange ett lösenord.".into());
    }
    if username.len() > 4096 || password.len() > 16384 || origin.len() > 4096 {
        return Err("Webbadressen, användarnamnet eller lösenordet är för långt.".into());
    }
    let _lock = writer_lock(dir, "passwords.lock")?;
    let mut logins = load(dir)?;
    if logins.iter().any(|l| {
        l.entry.origin == origin && l.entry.username == username && Some(l.entry.id.as_str()) != id
    }) {
        return Err("Inloggningen finns redan. Redigera den i stället.".into());
    }
    let protected = protect(password.as_bytes())?;
    if let Some(id) = id {
        let login = logins
            .iter_mut()
            .find(|l| l.entry.id == id && l.entry.origin == origin)
            .ok_or(MISSING)?;
        login.entry.username = username.to_owned();
        login.protected = protected;
    } else {
        logins.push(Login {
            entry: Entry {
                id: random_id()?,
                origin,
                username: username.to_owned(),
            },
            protected,
        });
    }
    save(dir, logins)
}

pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
    let _lock = writer_lock(dir, "passwords.lock")?;
    let mut logins = load(dir)?;
    let index = logins
        .iter()
        .position(|l| l.entry.id == id)
        .ok_or(MISSING)?;
    logins.remove(index);
    save(dir, logins)
}

pub fn get(dir: &Path, id: &str, site: &str) -> Result<(String, Zeroizing<String>), String> {
    let origin = origin(site).ok_or(INVALID_SITE)?;
    let login = load(dir)?
        .into_iter()
        .find(|l| l.entry.id == id && l.entry.origin == origin)
        .ok_or(MISSING)?;
    let mut bytes = unprotect(&login.protected)?;
    let password = std::str::from_utf8(bytes.bytes()).map_err(|_| READ_ERROR)?;
    Ok((login.entry.username, Zeroizing::new(password.to_owned())))
}

fn random(bytes: &mut [u8]) -> Result<(), String> {
    // SAFETY: null handle selects the system RNG. The writable slice lives
    // through this synchronous call.
    unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|_| "Det gick inte att hämta säkra slumptal från Windows.".into())
}

fn random_id() -> Result<String, String> {
    let mut bytes = [0; 16];
    random(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

pub fn generate() -> Result<Zeroizing<String>, String> {
    // Exactly 64 symbols so every symbol is equally likely. Retry the whole
    // draw for mixed character classes without fixing any positions.
    const SYMBOLS: &[u8; 64] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!#$%*-_";
    let mut bytes = Zeroizing::new([0u8; 24]);
    loop {
        random(&mut bytes[..])?;
        for b in bytes.iter_mut() {
            *b = SYMBOLS[usize::from(*b & 63)];
        }
        if bytes.iter().any(u8::is_ascii_lowercase)
            && bytes.iter().any(u8::is_ascii_uppercase)
            && bytes.iter().any(u8::is_ascii_digit)
            && bytes.iter().any(u8::is_ascii_punctuation)
        {
            return Ok(Zeroizing::new(
                bytes.iter().copied().map(char::from).collect(),
            ));
        }
    }
}

// DPAPI documents both input pointers as read-only, despite the mutable
// pointer type on DATA_BLOB. Neither call retains a pointer to input.
fn input_blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| FULL)?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

struct Output(CRYPT_INTEGER_BLOB);

impl Output {
    fn bytes(&mut self) -> &mut [u8] {
        if self.0.pbData.is_null() || self.0.cbData == 0 {
            return &mut [];
        }
        // SAFETY: only constructed after DPAPI succeeds. We own the returned
        // buffer exclusively, and the slice cannot outlive this allocation.
        unsafe { std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize) }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.bytes().zeroize();
        // SAFETY: the DPAPI output is allocated by Windows and freed once.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.pbData.cast())));
        }
    }
}

fn protect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let input = input_blob(bytes)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input and output are valid for the duration of this call.
    // Omit CRYPTPROTECT_LOCAL_MACHINE so protection is user-scoped.
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    }
    .map_err(|_| SAVE_ERROR)?;
    Ok(Output(out).bytes().to_vec())
}

fn unprotect(bytes: &[u8]) -> Result<Output, String> {
    let input = input_blob(bytes)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input and output are valid for the duration of this call.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    }
    .map_err(|_| READ_ERROR)?;
    Ok(Output(out))
}

// Exclusive sharing serializes read-modify-write across browser processes.
// The lock file contains no data. Windows releases the handle even on a crash.
pub(crate) fn writer_lock(dir: &Path, lockfile: &str) -> Result<File, &'static str> {
    fs::create_dir_all(dir).map_err(|_| "Det gick inte att skapa profilmappen.")?;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(dir.join(lockfile))
        .map_err(|_| "Det gick inte att låsa filen. Försök igen.")
}

// A missing file is a new profile. Never silently replace unreadable data.
pub(crate) fn read_json<T: DeserializeOwned + Default>(
    dir: &Path,
    name: &str,
) -> Result<T, &'static str> {
    const ERROR: &str = "Det gick inte att läsa filen med det här Windows-kontot.";
    let file = match File::open(dir.join(name)) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(T::default()),
        Err(_) => return Err(ERROR),
    };
    let mut encrypted = Vec::new();
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut encrypted)
        .map_err(|_| ERROR)?;
    if encrypted.is_empty() || encrypted.len() > MAX_FILE {
        return Err(ERROR);
    }
    decode(&encrypted)
}

/// SQLite stores these same account-bound DPAPI envelopes, never vault keys.
pub(crate) fn decode<T: DeserializeOwned>(encrypted: &[u8]) -> Result<T, &'static str> {
    const ERROR: &str = "Det gick inte att läsa filen med det här Windows-kontot.";
    if encrypted.is_empty() || encrypted.len() > MAX_FILE {
        return Err(ERROR);
    }
    let mut data = unprotect(encrypted).map_err(|_| ERROR)?;
    serde_json::from_slice(data.bytes()).map_err(|_| ERROR)
}

pub(crate) fn encode<T: Serialize + ?Sized>(data: &T) -> Result<Vec<u8>, &'static str> {
    const ERROR: &str = "Det gick inte att spara filen.";
    let bytes = Zeroizing::new(serde_json::to_vec(data).map_err(|_| ERROR)?);
    let encrypted = protect(&bytes).map_err(|_| ERROR)?;
    if encrypted.len() > MAX_FILE {
        return Err("Filen är för stor.");
    }
    Ok(encrypted)
}

pub(crate) fn write_json<T: Serialize + ?Sized>(
    dir: &Path,
    name: &str,
    data: &T,
) -> Result<(), &'static str> {
    Settings::write_profile_file(dir, name, &encode(data)?)
        .map_err(|_| "Det gick inte att spara filen.")
}

fn load(dir: &Path) -> Result<Vec<Login>, String> {
    let Index::V1(logins) = read_json(dir, FILE).map_err(|_| READ_ERROR)?;
    Ok(logins)
}

fn save(dir: &Path, logins: Vec<Login>) -> Result<(), String> {
    write_json(dir, FILE, &Index::V1(logins)).map_err(|_| SAVE_ERROR.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Profile(PathBuf);

    impl Profile {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("norr-vault-{}", random_id().unwrap()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Profile {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join(FILE));
            let _ = fs::remove_file(self.0.join("passwords.lock"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    const SITE: &str = "https://login.example.test";
    const USER: &str = "synthetic-user";
    const SECRET: &str = "synthetic-Åäö-test-value-1234";

    #[test]
    fn normalizes_https_origins_only() {
        assert_eq!(
            origin("HTTPS://Login.EXAMPLE.test:443/a?q=@#b").as_deref(),
            Some(SITE)
        );
        assert_eq!(
            origin("https://BÜCHER.test:8443/path").as_deref(),
            Some("https://xn--bcher-kva.test:8443")
        );
        for invalid in [
            "http://login.example.test",
            "https://login.example.test@other.test",
            "https://user:pass@login.example.test",
            "https://@login.example.test",
            "https:///login.example.test",
            "https://norr.INVALID./",
            "https://other.invalid",
            "https://invalid",
            "data:text/html,test",
            "file:///C:/test",
            "javascript:alert(1)",
        ] {
            assert!(origin(invalid).is_none());
        }
    }

    #[test]
    fn dpapi_round_trip_is_origin_scoped_and_hides_secrets() {
        let profile = Profile::new();
        let dir = &profile.0;
        assert!(list(dir).unwrap().is_empty());
        put(dir, None, SITE, USER, SECRET).unwrap();
        let entries = list(dir).unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.origin, SITE);
        assert_eq!(entry.username, USER);
        let metadata = serde_json::to_value(entry).unwrap();
        assert_eq!(metadata.as_object().unwrap().len(), 3);
        let encrypted = fs::read(dir.join(FILE)).unwrap();
        for plaintext in [SECRET, USER, SITE] {
            assert!(
                !encrypted
                    .windows(plaintext.len())
                    .any(|w| w == plaintext.as_bytes())
            );
        }
        let mut index = unprotect(&encrypted).unwrap();
        assert!(
            !index
                .bytes()
                .windows(SECRET.len())
                .any(|w| w == SECRET.as_bytes())
        );
        let id = &entry.id;
        let (user, password) = get(dir, id, "https://login.example.test:443/login").unwrap();
        assert_eq!(user, USER);
        assert!(password.as_str() == SECRET);
        for other in [
            "http://login.example.test",
            "https://login.example.test:8443",
            "https://example.test",
            "https://sub.login.example.test",
            "https://login.example.test.attacker.test",
        ] {
            assert!(get(dir, id, other).is_err());
            assert!(put(dir, Some(id), other, USER, SECRET).is_err());
        }
        assert!(put(dir, None, SITE, USER, SECRET).is_err());
        assert!(put(dir, None, SITE, "second", "").is_err());
        put(dir, Some(id), SITE, "updated", " spaced ").unwrap();
        let (user, password) = get(dir, id, SITE).unwrap();
        assert_eq!(user, "updated");
        assert!(password.as_str() == " spaced ");
        delete(dir, id).unwrap();
        assert!(get(dir, id, SITE).is_err());
        assert!(list(dir).unwrap().is_empty());
    }

    #[test]
    fn busy_or_damaged_vault_is_never_overwritten() {
        let profile = Profile::new();
        let dir = &profile.0;
        let lock = writer_lock(dir, "passwords.lock").unwrap();
        assert!(put(dir, None, SITE, USER, SECRET).is_err());
        drop(lock);
        put(dir, None, SITE, USER, SECRET).unwrap();
        let path = dir.join(FILE);
        let mut bytes = fs::read(&path).unwrap();
        bytes.truncate(bytes.len() / 2);
        fs::write(&path, &bytes).unwrap();
        assert!(list(dir).is_err());
        assert!(put(dir, None, SITE, USER, SECRET).is_err());
        assert!(fs::read(path).unwrap() == bytes);
    }

    #[test]
    fn generated_passwords_are_mixed_and_fresh() {
        let first = generate().unwrap();
        let second = generate().unwrap();
        assert!(first != second);
        for password in [first, second] {
            let bytes = password.as_bytes();
            assert_eq!(bytes.len(), 24);
            assert!(bytes.iter().any(u8::is_ascii_uppercase));
            assert!(bytes.iter().any(u8::is_ascii_lowercase));
            assert!(bytes.iter().any(u8::is_ascii_digit));
            assert!(bytes.iter().any(u8::is_ascii_punctuation));
        }
    }
}
