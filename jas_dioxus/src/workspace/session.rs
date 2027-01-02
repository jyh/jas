//! Session persistence: the open documents, kept between two starts on a
//! [`Shelf`] (the page's local storage; a folder on Windows).
//!
//! On `beforeunload` and every 30 seconds, all open tabs are serialized in the
//! binary document format (MessagePack + deflate). On startup they come back.
//!
//! Storage layout:
//!   - `"jas_session"` — JSON manifest listing tab filenames and keys
//!   - `"jas_doc:0"`, `"jas_doc:1"`, … — base64-encoded binary document data

use crate::document::document::Document;
use crate::geometry::binary::{binary_to_document, document_to_binary};

use super::kept::Shelf;

const SESSION_KEY: &str = "jas_session";
const DOC_KEY_PREFIX: &str = "jas_doc:";

// ---------------------------------------------------------------------------
// Base64 encode / decode
// ---------------------------------------------------------------------------

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = s.bytes().filter(|&b| b != b'=' && b != b'\n' && b != b'\r').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 { break; }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push(((a << 2) | (b >> 4)) as u8);
        if chunk.len() > 2 {
            let c = val(chunk[2])?;
            out.push((((b & 0xF) << 4) | (c >> 2)) as u8);
            if chunk.len() > 3 {
                let d = val(chunk[3])?;
                out.push((((c & 0x3) << 6) | d) as u8);
            }
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// The page's storage
// ---------------------------------------------------------------------------

/// The local storage of the page's site. Outside a browser it keeps nothing.
#[cfg(feature = "web")]
pub(crate) struct PageShelf;

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(feature = "web")]
impl Shelf for PageShelf {
    fn get(&self, _key: &str) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        return storage()?.get_item(_key).ok()?;
        #[cfg(not(target_arch = "wasm32"))]
        None
    }
    fn set(&self, _key: &str, _text: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        return storage().is_some_and(|s| s.set_item(_key, _text).is_ok());
        #[cfg(not(target_arch = "wasm32"))]
        false
    }
    fn remove(&self, _key: &str) {
        #[cfg(target_arch = "wasm32")]
        if let Some(s) = storage() { let _ = s.remove_item(_key); }
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// One open drawing as the manifest names it: the key its document is stored
/// under, and whether it had changes that no file holds.
#[derive(Debug, Clone, PartialEq)]
struct ManifestTab {
    filename: String,
    key: String,
    modified: bool,
    /// The file it was opened from or saved to, in an app that writes files.
    path: Option<String>,
}

/// An open drawing, to be stored.
pub(crate) struct OpenTab<'a> {
    pub(crate) filename: &'a str,
    pub(crate) document: &'a Document,
    pub(crate) modified: bool,
    pub(crate) path: Option<&'a str>,
}

/// A drawing that comes back from the last session.
#[derive(Debug, Clone)]
pub(crate) struct RestoredTab {
    pub(crate) filename: String,
    pub(crate) document: Document,
    /// It had unsaved changes when it was stored, and still has them.
    pub(crate) modified: bool,
    /// Its file ([`ManifestTab::path`]); a page knows none.
    #[cfg_attr(not(feature = "ffi"), allow(dead_code))]
    pub(crate) path: Option<String>,
}

fn write_manifest(tabs: &[ManifestTab], active_tab: usize) -> String {
    let tabs: Vec<_> = tabs.iter().map(|t| {
        let mut row = serde_json::json!({ "filename": t.filename, "key": t.key, "modified": t.modified });
        if let Some(path) = &t.path { row["path"] = path.as_str().into(); }
        row
    }).collect();
    serde_json::json!({ "version": 1, "active_tab": active_tab, "tabs": tabs }).to_string()
}

/// The front tab and the tabs of a manifest, or `None` when it is not one. A
/// manifest from before 2026-12-30 does not say whether a tab was modified:
/// such a tab counts as modified, because one question too many costs less
/// than a drawing.
fn read_manifest(text: &str) -> Option<(usize, Vec<ManifestTab>)> {
    let manifest: serde_json::Value = serde_json::from_str(text).ok()?;
    let version = manifest.get("version")?.as_u64()?;
    if version > 1 {
        log::warn!("session: unsupported version {}", version);
        return None;
    }
    let active_tab = manifest.get("active_tab")?.as_u64()? as usize;
    let tabs = manifest.get("tabs")?.as_array()?.iter()
        .map(|t| Some(ManifestTab {
            filename: t.get("filename")?.as_str()?.to_string(),
            key: t.get("key")?.as_str()?.to_string(),
            modified: t.get("modified").and_then(|m| m.as_bool()).unwrap_or(true),
            path: t.get("path").and_then(|p| p.as_str()).map(str::to_string),
        }))
        .collect::<Option<Vec<_>>>()?;
    Some((active_tab, tabs))
}

/// Store all open drawings; with none open the session is taken away.
///
/// A full storage may refuse one. Its copy from before stays, if it is of the
/// same drawing. A copy of another one must never come back under this one's
/// name and file, where the next Save would put it: such a tab is left out.
pub(crate) fn save_session(shelf: &dyn Shelf, tabs: &[OpenTab], active_tab: usize) {
    if tabs.is_empty() {
        shelf.remove(SESSION_KEY);
        remove_documents_from(shelf, 0);
        return;
    }
    let before = shelf.get(SESSION_KEY).and_then(|m| read_manifest(&m)).map_or_else(Vec::new, |(_, tabs)| tabs);
    let same = |a: &ManifestTab, b: &ManifestTab| (&a.key, &a.filename, &a.path) == (&b.key, &b.filename, &b.path);
    let (mut entries, mut front, mut stored) = (Vec::new(), 0, false);
    for (i, tab) in tabs.iter().enumerate() {
        let entry = ManifestTab {
            filename: tab.filename.to_string(), key: format!("{DOC_KEY_PREFIX}{i}"),
            modified: tab.modified, path: tab.path.map(str::to_string),
        };
        if i == active_tab { front = entries.len(); }
        let done = shelf.set(&entry.key, &base64_encode(&document_to_binary(tab.document, true)));
        stored |= done;
        if done || before.iter().any(|b| same(b, &entry)) { entries.push(entry); }
    }
    // Nothing could be stored: the whole session from before is still right.
    if !stored { return; }
    let moved = before.len() != entries.len() || !before.iter().zip(&entries).all(|(a, b)| same(a, b));
    if !shelf.set(SESSION_KEY, &write_manifest(&entries, front.min(entries.len() - 1))) && moved {
        shelf.remove(SESSION_KEY);
        return;
    }
    remove_documents_from(shelf, tabs.len());
}

/// Take away the documents stored under `first` and the numbers after it.
fn remove_documents_from(shelf: &dyn Shelf, first: usize) {
    for key in (first..).map(|i| format!("{DOC_KEY_PREFIX}{i}")) {
        if shelf.get(&key).is_none() { break; }
        shelf.remove(&key);
    }
}

/// The front tab and the drawings of the last session, or `None` without one. A
/// drawing that is missing or cannot be read is left out.
pub(crate) fn load_session(shelf: &dyn Shelf) -> Option<(usize, Vec<RestoredTab>)> {
    let (active_tab, tabs) = read_manifest(&shelf.get(SESSION_KEY)?)?;
    let (mut restored, mut front) = (Vec::new(), 0);
    for (i, ManifestTab { filename, key, modified, path }) in tabs.into_iter().enumerate() {
        if i == active_tab { front = restored.len(); }
        let Some(encoded) = shelf.get(&key) else {
            log::warn!("session: missing document key '{}'", key);
            continue;
        };
        let Some(bytes) = base64_decode(&encoded) else {
            log::warn!("session: base64 decode failed for '{}'", key);
            continue;
        };
        match binary_to_document(&bytes) {
            Ok(mut document) => {
                // A session stored before 2026-12-18 holds no artboard. Run the
                // at-least-one-artboard repair here per ARTBOARDS.md
                // §At-least-one-artboard invariant: without it the restored tab
                // has no artboard and center_view_on_current_artboard returns
                // early, leaving the canvas blank.
                crate::document::artboard::ensure_artboards_invariant(&mut document.artboards, None);
                restored.push(RestoredTab { filename, document, modified, path });
            }
            Err(e) => log::warn!("session: binary decode failed for '{}': {}", key, e),
        }
    }
    (!restored.is_empty()).then(|| (front.min(restored.len() - 1), restored))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_says_which_drawings_were_unsaved() {
        let tab = |f: &str, k: &str, modified| ManifestTab { filename: f.into(), key: k.into(), modified, path: None };
        let tabs = vec![tab("a \"b\".svg", "k0", true), tab("Untitled-2", "k1", false)];
        assert_eq!(read_manifest(&write_manifest(&tabs, 1)), Some((1, tabs)));
        // An app that writes files keeps which one it is.
        let filed = vec![ManifestTab { path: Some(r"C:\d\a.svg".into()), ..tabs_row() }];
        assert_eq!(read_manifest(&write_manifest(&filed, 0)), Some((0, filed)));
        // One from before it was written down: ask rather than lose it.
        let old = r#"{"version":1,"active_tab":0,"tabs":[{"filename":"o.svg","key":"k0"}]}"#;
        assert_eq!(read_manifest(old), Some((0, vec![tab("o.svg", "k0", true)])));
        assert_eq!(read_manifest(r#"{"version":2,"active_tab":0,"tabs":[]}"#), None);
        assert_eq!(read_manifest("not json"), None);
    }

    fn tabs_row() -> ManifestTab { ManifestTab { filename: "a.svg".into(), key: "k".into(), modified: false, path: None } }

    /// The drawings come back with their names and their unsaved mark; one that
    /// cannot be read is left out; fewer drawings leave none of the old behind.
    #[test]
    fn a_session_is_stored_and_comes_back() {
        let shelf = crate::workspace::kept::tests::Memory::default();
        let doc = Document::default();
        let tab = |filename, modified, path| OpenTab { filename, document: &doc, modified, path };
        save_session(&shelf, &[tab("a.svg", false, Some("/d/a.svg")), tab("Untitled-2", true, None), tab("c", false, None)], 1);
        let names = |shelf: &dyn Shelf| load_session(shelf).map(|(at, tabs)| {
            (at, tabs.into_iter().map(|t| (t.filename, t.modified, t.path)).collect::<Vec<_>>())
        });
        assert_eq!(names(&shelf), Some((1, vec![("a.svg".into(), false, Some("/d/a.svg".into())),
            ("Untitled-2".into(), true, None), ("c".into(), false, None)])));
        shelf.set("jas_doc:1", "garbage");
        assert_eq!(names(&shelf).unwrap().1.len(), 2);
        save_session(&shelf, &[tab("a.svg", false, None)], 0);
        assert_eq!(shelf.0.borrow().keys().cloned().collect::<Vec<_>>(), ["jas_doc:0", "jas_session"]);
        save_session(&shelf, &[], 0);
        assert!(shelf.0.borrow().is_empty());
    }

    /// A storage that is full for some keys.
    struct Full<'a>(&'a crate::workspace::kept::tests::Memory, &'a [&'a str]);
    impl Shelf for Full<'_> {
        fn get(&self, key: &str) -> Option<String> { self.0.get(key) }
        fn set(&self, key: &str, text: &str) -> bool { !self.1.contains(&key) && self.0.set(key, text) }
        fn remove(&self, key: &str) { self.0.remove(key) }
    }

    /// On a full storage no drawing comes back under the name and the file of
    /// another: the next Save would put it there.
    #[test]
    fn a_full_storage_never_mixes_drawings_up() {
        let page = |w: f64| {
            let mut d = Document::default();
            crate::document::artboard::ensure_artboards_invariant(&mut d.artboards, None);
            d.artboards[0].width = w;
            d
        };
        let (a, b, a2) = (page(1.0), page(2.0), page(3.0));
        fn tab<'a>(filename: &'a str, document: &'a Document) -> OpenTab<'a> {
            OpenTab { filename, document, modified: true, path: Some(filename) }
        }
        let back = |shelf: &dyn Shelf| load_session(shelf).map(|(at, tabs)| {
            (at, tabs.into_iter().map(|t| (t.path.unwrap(), t.document.artboards[0].width)).collect::<Vec<_>>())
        });
        let start = || {
            let m = crate::workspace::kept::tests::Memory::default();
            save_session(&m, &[tab("a", &a), tab("b", &b)], 1);
            m
        };
        // The same tabs: the copy from before is the best there is.
        let m = start();
        save_session(&Full(&m, &["jas_doc:0"]), &[tab("a", &a2), tab("b", &b)], 1);
        assert_eq!(back(&m), Some((1, vec![("a".into(), 1.0), ("b".into(), 2.0)])));
        // `a` was closed: its copy is not `b`.
        let m = start();
        save_session(&Full(&m, &["jas_doc:0"]), &[tab("b", &b), tab("c", &a2)], 0);
        assert_eq!(back(&m), Some((0, vec![("c".into(), 3.0)])));
        // The list of tabs itself does not fit: none rather than a wrong one.
        let m = start();
        save_session(&Full(&m, &["jas_session"]), &[tab("b", &b)], 0);
        assert_eq!(back(&m), None);
        // Nothing fits: all is as it was.
        let m = start();
        save_session(&Full(&m, &["jas_doc:0", "jas_session"]), &[tab("b", &b)], 0);
        assert_eq!(back(&m), Some((1, vec![("a".into(), 1.0), ("b".into(), 2.0)])));
    }

    #[test]
    fn base64_roundtrip_empty() {
        let encoded = base64_encode(&[]);
        let decoded = base64_decode(&encoded).unwrap();
        assert_eq!(decoded, Vec::<u8>::new());
    }

    #[test]
    fn base64_roundtrip_small() {
        for len in 1..=20 {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 + 13) as u8).collect();
            let encoded = base64_encode(&data);
            let decoded = base64_decode(&encoded).unwrap();
            assert_eq!(decoded, data, "roundtrip failed for len={}", len);
        }
    }

    #[test]
    fn base64_roundtrip_binary_document() {
        let doc = Document::default();
        let binary = document_to_binary(&doc, true);
        let encoded = base64_encode(&binary);
        let decoded = base64_decode(&encoded).unwrap();
        assert_eq!(decoded, binary);
        let doc2 = binary_to_document(&decoded).unwrap();
        assert_eq!(doc.selected_layer, doc2.selected_layer);
        // Its one page is the same page, not another like it.
        assert_eq!(doc.artboards.len(), 1);
        assert_eq!(doc.artboards, doc2.artboards);
    }
}
