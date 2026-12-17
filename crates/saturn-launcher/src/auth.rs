//! Offline-mode identity.
//!
//! A cracked server does not ask Mojang who you are, so the client has to invent
//! an identity and be consistent about it. Vanilla's rule is a version-3 UUID
//! derived from `OfflinePlayer:<name>`; the server derives the same value, which
//! is why inventories and player data survive restarts. Getting this wrong means
//! everyone spawns as a fresh player every session.

use md5::{Digest, Md5};

/// Deterministic offline UUID for a username, formatted the way Java prints it.
pub fn offline_uuid(name: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{name}").as_bytes());
    let mut bytes = hasher.finalize();

    // Version 3 (name-based MD5) and the RFC 4122 variant bits.
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
    )
}

/// Undashed form, which is what the game wants for `${auth_uuid}`.
pub fn offline_uuid_undashed(name: &str) -> String {
    offline_uuid(name).replace('-', "")
}

/// A username the game will accept. Vanilla allows 3..=16 of `[A-Za-z0-9_]`.
pub fn validate_username(name: &str) -> Result<(), String> {
    if name.len() < 3 {
        return Err("Username needs at least 3 characters.".into());
    }
    if name.len() > 16 {
        return Err("Username can be at most 16 characters.".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Only letters, numbers and underscores.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ground truth: the first value is vanilla's published derivation, the rest
    // are read from this server's own usercache.json, i.e. what Paper computed.
    #[test]
    fn known_offline_uuids() {
        assert_eq!(offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
        assert_eq!(offline_uuid("player"), "b1033201-7292-3cac-9bf0-2059ac139adc");
        assert_eq!(offline_uuid("rhyssniffing-coder"), "b5057035-95de-33fe-a747-d6cdb4602354");
        assert_eq!(offline_uuid("jeb_"), "a762f560-4fce-3236-812a-b80efff0b62b");
    }

    #[test]
    fn uuid_shape() {
        let u = offline_uuid("player");
        assert_eq!(u.len(), 36);
        assert_eq!(u.chars().nth(14), Some('3'));
    }

    #[test]
    fn username_rules() {
        assert!(validate_username("Waffy").is_ok());
        assert!(validate_username("ab").is_err());
        assert!(validate_username("has space").is_err());
        assert!(validate_username("seventeen_chars_x").is_err());
    }
}
