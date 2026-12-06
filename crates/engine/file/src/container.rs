//! The `.ktable` file: the Kition document file of kition-sdk's `KitModel` (M25 to M27), read and
//! written by kition-sdk's `kition-container` for the table's format ([`KTABLE`]). A ZIP whose
//! entries are, in this order,
//!
//! | Entry | Compression | Content |
//! | --- | --- | --- |
//! | `mimetype` | STORE, first, no extra field | the ASCII bytes `application/vnd.kition.table+zip` |
//! | `meta.json` | DEFLATE | [`Meta`] (`format` `kition.table`, `formatVersion`, `kit` `kit.table`, `kdm`, `schemaVersion`, `docId`) |
//! | `content.json` | DEFLATE (level 6) | the table document's content: the KDM content encoding (kition-sdk data model 7.4), its state and nothing else |
//!
//! The file holds no history (rule M16b): no change log, no origin log, no record history, no
//! deleted object, no projection. Any other entry with a safe name is kept byte for byte and
//! written back ([`Container::extra`]).
//!
//! A **package** is such a file with the bytes of the attachments its content names beside the
//! content, under `assets/<sha256>` ([`pack`], read back by [`packed_assets`]): the file an engine
//! that holds attachment bytes and has no host to keep them saves (a headless run, a sample, a
//! conformance fixture).
//!
//! The reader refuses, opening nothing and never panicking, what `kition-container` refuses
//! (`not-a-table`: no stored `mimetype` first entry naming the table's media type, or a
//! `meta.json` naming another format; `damaged`: a missing part, an unsafe or duplicate entry
//! name, encryption, ZIP64, a limit broken; `too-new`: a newer `formatVersion`) and, on top of it,
//! (`damaged`) a `meta.json` naming another kit or no document. The same parts give the same bytes.

use kition_kdm::asset::{is_asset_hash, sha256_hex};

pub use kition_container::{Container, ContainerError, FORMAT_VERSION, Format, Meta};

/// The file's media type, also its `mimetype` entry (and `kit.json`'s format `mime`).
pub const MIME: &str = "application/vnd.kition.table+zip";
/// `meta.json`'s `format`.
pub const FORMAT: &str = "kition.table";
/// `meta.json`'s `kit`.
pub const KIT: &str = "kit.table";
/// Where a package keeps the bytes of the attachments its content names.
pub const PACKED: &str = "assets/";

/// Kition Table's file format.
pub const KTABLE: Format = Format { media_type: MIME, name: FORMAT, kit: KIT, product: "Kition Table", not_ours: "not-a-table", too_new: "too-new" };

/// Whether `bytes` start like a `.ktable` file: a ZIP whose first local entry is a stored
/// `mimetype` holding the table's media type.
pub fn sniff(bytes: &[u8]) -> bool {
    KTABLE.is_container(bytes)
}

/// Reads a `.ktable` file's parts. Never writes, never panics on bad input.
pub fn read(bytes: &[u8]) -> Result<Container, ContainerError> {
    let container = KTABLE.read(bytes)?;
    if container.meta.kit != KIT {
        return Err(ContainerError::Damaged(format!("meta.json names the kit {:?}, not {KIT}", container.meta.kit)));
    }
    if container.meta.doc_id.is_empty() {
        return Err(ContainerError::Damaged("meta.json names no document".into()));
    }
    Ok(container)
}

/// Writes a `.ktable` file: the entries in the order of the module docs, unknown entries last.
/// `meta.format`, `meta.formatVersion` and `meta.kit` are set here.
pub fn write(container: &Container) -> Result<Vec<u8>, ContainerError> {
    KTABLE.write(container)
}

/// `container` packed with `assets` (each `(sha256, bytes)`) beside its content, as
/// `assets/<sha256>` entries sorted by name after the other entries; entries it already has, empty
/// assets and names that are no SHA-256 are left out.
pub fn pack(container: &mut Container, assets: impl IntoIterator<Item = (String, Vec<u8>)>) {
    let mut packed: Vec<(String, Vec<u8>)> = Vec::new();
    for (hash, bytes) in assets {
        let name = format!("{PACKED}{hash}");
        if !bytes.is_empty() && is_asset_hash(&hash) && !container.extra.iter().chain(&packed).any(|(known, _)| *known == name) {
            packed.push((name, bytes));
        }
    }
    packed.sort_by(|a, b| a.0.cmp(&b.0));
    container.extra.extend(packed);
}

/// Whether `name` is a package's asset entry (`assets/…`).
pub fn is_packed(name: &str) -> bool {
    name.starts_with(PACKED)
}

/// The assets a package carries (`assets/<sha256>`), as `(sha256, bytes)`; entries whose bytes do
/// not hash to their name are left out.
pub fn packed_assets(extra: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    extra
        .iter()
        .filter_map(|(name, bytes)| {
            let hash = name.strip_prefix(PACKED).filter(|hash| is_asset_hash(hash))?;
            (sha256_hex(bytes) == hash).then(|| (hash.to_owned(), bytes.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn sample() -> Container {
        Container {
            meta: Meta { kdm: 1, schema_version: 1, doc_id: "doc".into(), ..Meta::default() },
            content: b"content bytes".to_vec(),
            extra: Vec::new(),
        }
    }

    #[test]
    fn a_file_round_trips_byte_for_byte() {
        let bytes = write(&sample()).unwrap();
        assert!(sniff(&bytes));
        let back = read(&bytes).unwrap();
        assert_eq!(back.content, b"content bytes");
        assert_eq!((back.meta.format.as_str(), back.meta.kit.as_str()), (FORMAT, KIT));
        assert_eq!(write(&back).unwrap(), bytes);
    }

    #[test]
    fn files_of_other_formats_and_damaged_files_are_refused() {
        assert!(matches!(read(b"not a table"), Err(ContainerError::NotOurs { code: "not-a-table", .. })));
        let bytes = write(&sample()).unwrap();
        for cut in [10, bytes.len() / 2, bytes.len() - 1] {
            assert!(read(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        let nameless = Container { meta: Meta { doc_id: String::new(), ..sample().meta }, ..sample() };
        assert!(matches!(read(&write(&nameless).unwrap()), Err(ContainerError::Damaged(_))), "a file that names no document");
        let board = Format { media_type: "application/vnd.kition.board+zip", name: "kition.board", kit: "kit.board", ..KTABLE };
        assert!(matches!(read(&board.write(&sample()).unwrap()), Err(ContainerError::NotOurs { code: "not-a-table", .. })));
    }

    #[test]
    fn a_package_carries_the_assets_that_hash_to_their_names() {
        let picture = b"picture bytes".to_vec();
        let hash = sha256_hex(&picture);
        let mut file = sample();
        file.extra.push(("notes.txt".into(), b"kept".to_vec()));
        pack(
            &mut file,
            [(hash.clone(), picture.clone()), (hash.clone(), picture.clone()), ("abc".into(), b"x".to_vec()), (sha256_hex(b""), Vec::new())],
        );
        assert_eq!(file.extra, vec![("notes.txt".to_owned(), b"kept".to_vec()), (format!("assets/{hash}"), picture.clone())]);
        let back = read(&write(&file).unwrap()).unwrap();
        assert_eq!(packed_assets(&back.extra), vec![(hash.clone(), picture)]);
        assert!(packed_assets(&[(format!("assets/{hash}"), b"other".to_vec())]).is_empty(), "bytes that do not hash to their name");
    }
}
