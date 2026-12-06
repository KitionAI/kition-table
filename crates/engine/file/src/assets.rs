//! Attachments the host keeps: assets addressed by the SHA-256 of their bytes.
//!
//! An attachment value whose `url` is `kition-asset:<sha256>` ([`asset_url`]) names an asset the
//! host keeps in its store (Kit UI protocol section 7k, `asset.put` and `asset.get`: the
//! workspace's `.kition/objects/` on the person's machine, the object store on Kition One). The
//! file holds only the reference, never the bytes, so the engine (headless, offline) cannot read
//! them: the editor reads them through the host, and a copy sent to someone else is packed with
//! them by the host.
//!
//! In the document an attachment is an asset reference, `kition_kdm::asset::AssetRef`
//! (`KitModel` M30: `{"asset": "kition-asset:<sha256>", "mime", "name"?, "size"?}`), whatever
//! keeps its bytes; the attachment values of commands, the API and the editor
//! (`{url, name, mimeType, sizeBytes, sha256}`) are made from it when it is read
//! ([`attachment_to_stored`], [`attachment_from_stored`]). A reference to bytes the session holds
//! ([`crate::blobs`], `url` `kition-blob:<sha256>`), which a saved package carries under
//! `assets/<sha256>`, also has the kit's own member `packed: true`.

use kition_kdm::asset::{AssetRef, asset_hash_of, is_asset_ref_value};
use serde_json::{Map, Value, json};

use crate::blobs::{blob_hash_of_url, blob_url, is_blob_hash};

/// The kit's own member of an asset reference (`KitModel` M30) whose bytes travel in the
/// document's package (`assets/<sha256>`, [`crate::container`]): they were added where no host
/// keeps assets (`attachment.add`, `url` `kition-blob:<sha256>`), so an engine saves the document
/// as a package carrying them (plan D4) and every session opened from it holds them. It says
/// where the document's own copy of the bytes is, as an attachment value's `url` did; it is left
/// out of a reference to an asset a host keeps.
pub const PACKED: &str = "packed";

/// The MIME type of an attachment whose value gives none.
const UNKNOWN_MIME: &str = "application/octet-stream";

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

/// The stored form of an attachment value (an attachment cell's list item) that names bytes by
/// hash (`kition-asset:` or `kition-blob:`): its asset reference. `None` for any other value,
/// which is stored as it is.
pub fn attachment_to_stored(item: &Value) -> Option<Value> {
    let map = item.as_object()?;
    let url = map.get("url")?.as_str()?;
    let (hash, packed) = match (blob_hash_of_url(url), asset_hash_of_url(url)) {
        (Some(hash), _) => (hash, true),
        (None, Some(hash)) => (hash, false),
        (None, None) => return None,
    };
    let mime = ["mimeType", "mime_type"]
        .iter()
        .find_map(|key| map.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|mime| !mime.is_empty())
        .unwrap_or(UNKNOWN_MIME);
    let mut reference = AssetRef::new(hash, mime);
    if let Some(name) = map.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()) {
        reference = reference.with_name(name);
    }
    if let Some(size) = ["sizeBytes", "size"].iter().find_map(|key| map.get(*key).and_then(Value::as_u64)) {
        reference = reference.with_size(size);
    }
    let mut value = serde_json::to_value(reference).ok()?;
    if packed && let Value::Object(members) = &mut value {
        members.insert(PACKED.to_owned(), Value::Bool(true));
    }
    Some(value)
}

/// The attachment value of a stored asset reference: `{url, name?, mimeType, sizeBytes?,
/// sha256}`, `url` naming the bytes the session holds (`kition-blob:`) for a packed reference
/// and the host's asset (`kition-asset:`) otherwise. `None` for a value that is no asset
/// reference.
pub fn attachment_from_stored(value: &Value) -> Option<Value> {
    if !is_asset_ref_value(value) {
        return None;
    }
    let map = value.as_object()?;
    let hash = map.get("asset").and_then(Value::as_str).and_then(asset_hash_of)?;
    let packed = map.get(PACKED) == Some(&Value::Bool(true));
    let mut out = Map::new();
    out.insert("url".into(), json!(if packed { blob_url(hash) } else { asset_url(hash) }));
    if let Some(name) = map.get("name") {
        out.insert("name".into(), name.clone());
    }
    out.insert("mimeType".into(), map.get("mime").cloned().unwrap_or(Value::Null));
    if let Some(size) = map.get("size") {
        out.insert("sizeBytes".into(), size.clone());
    }
    out.insert("sha256".into(), json!(hash));
    Some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_are_stored_as_asset_references() {
        let hash = "0123456789abcdef".repeat(4);
        let hosted = asset_attachment_value(&hash, "cat.png", "image/png", 3);
        let stored = attachment_to_stored(&hosted).unwrap();
        assert_eq!(stored, json!({ "asset": format!("kition-asset:{hash}"), "mime": "image/png", "name": "cat.png", "size": 3 }));
        assert_eq!(attachment_from_stored(&stored), Some(hosted));
        let held = json!({ "url": blob_url(&hash), "name": "dog.png", "mimeType": "image/png", "sizeBytes": 4, "sha256": hash });
        let stored = attachment_to_stored(&held).unwrap();
        assert_eq!(stored, json!({ "asset": format!("kition-asset:{hash}"), "mime": "image/png", "name": "dog.png", "size": 4, "packed": true }));
        assert_eq!(attachment_from_stored(&stored), Some(held));
        // A value that names no bytes by hash is no reference.
        assert_eq!(attachment_to_stored(&json!({ "url": "https://example.com/a.png", "name": "a.png" })), None);
        assert_eq!(attachment_from_stored(&json!({ "url": "https://example.com/a.png" })), None);
        let bare = attachment_to_stored(&json!({ "url": asset_url(&hash) })).unwrap();
        assert_eq!(bare, json!({ "asset": format!("kition-asset:{hash}"), "mime": "application/octet-stream" }));
    }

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
