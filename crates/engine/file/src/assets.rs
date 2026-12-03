//! Attachments the host keeps: assets addressed by the SHA-256 of their bytes.
//!
//! An attachment value whose `url` is `kition-asset:<sha256>` ([`asset_url`]) names an asset the
//! host keeps in its store (Kit UI protocol section 7k, `asset.put` and `asset.get`: the
//! workspace's `.kition/objects/` on the person's machine, the object store on Kition One). The
//! file holds only the reference, never the bytes, so the engine (headless, offline) cannot read
//! them: the editor reads them through the host, and a copy sent to someone else is packed with
//! them by the host.

use serde_json::{Value, json};

use crate::blobs::is_blob_hash;

/// The URL scheme of an attachment value that names an asset the host keeps.
pub const ASSET_URL_SCHEME: &str = "kition-asset:";

/// The attachment URL that names the asset `hash`.
pub fn asset_url(hash: &str) -> String {
    format!("{ASSET_URL_SCHEME}{hash}")
}

/// The asset hash an attachment URL names (64 lowercase hex characters), when it names one.
pub fn asset_hash_of_url(url: &str) -> Option<&str> {
    url.trim().strip_prefix(ASSET_URL_SCHEME).filter(|hash| is_blob_hash(hash))
}

/// The attachment value (an attachment cell's list item) for the asset `hash`, named `name`.
pub fn asset_attachment_value(hash: &str, name: &str, mime: &str, size: u64) -> Value {
    json!({
        "url": asset_url(hash),
        "name": if name.trim().is_empty() { "attachment" } else { name.trim() },
        "mimeType": if mime.trim().is_empty() { "application/octet-stream" } else { mime.trim() },
        "sizeBytes": size,
        "sha256": hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_urls_name_a_hash() {
        let hash = "0123456789abcdef".repeat(4);
        assert_eq!(asset_hash_of_url(&asset_url(&hash)), Some(hash.as_str()));
        assert_eq!(asset_hash_of_url(&format!(" {} ", asset_url(&hash))), Some(hash.as_str()));
        assert_eq!(asset_hash_of_url("kition-asset:abc"), None);
        assert_eq!(asset_hash_of_url(&format!("kition-blob:{hash}")), None);
        assert_eq!(asset_hash_of_url(&format!("kition-asset:{}", hash.to_uppercase())), None);
        let value = asset_attachment_value(&hash, " cat.png ", "image/png", 3);
        assert_eq!(value, json!({ "url": asset_url(&hash), "name": "cat.png", "mimeType": "image/png", "sizeBytes": 3, "sha256": hash }));
        assert_eq!(asset_attachment_value(&hash, "", "", 0)["name"], "attachment");
    }
}
