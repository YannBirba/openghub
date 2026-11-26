// Archive of the installer's payload, shared by build.rs (pack) and the
// installer (unpack). Layout before deflate: for each file, u16 path
// length, the path (UTF-8, `/` separators, relative), u64 size, the bytes.

/// Packs `(relative path, bytes)` entries and deflates them.
#[allow(dead_code)]
pub fn pack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut raw = Vec::new();
    for (path, bytes) in files {
        let p = path.as_bytes();
        raw.extend_from_slice(&u16::try_from(p.len()).unwrap_or(u16::MAX).to_le_bytes());
        raw.extend_from_slice(p);
        raw.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        raw.extend_from_slice(bytes);
    }
    miniz_oxide::deflate::compress_to_vec(&raw, 9)
}

/// Inflates and splits a packed payload; `None` when it is damaged or a
/// path leaves the install folder.
#[allow(dead_code)]
pub fn unpack(packed: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let raw = miniz_oxide::inflate::decompress_to_vec(packed).ok()?;
    let mut out = Vec::new();
    let mut i = 0usize;
    let take = |i: &mut usize, n: usize| -> Option<&[u8]> {
        let s = raw.get(*i..i.checked_add(n)?)?;
        *i += n;
        Some(s)
    };
    while i < raw.len() {
        let len = u16::from_le_bytes(take(&mut i, 2)?.try_into().ok()?) as usize;
        let path = std::str::from_utf8(take(&mut i, len)?).ok()?.to_owned();
        if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c == ".." || c.is_empty() || c.contains(['\\', ':'])) {
            return None;
        }
        let size = usize::try_from(u64::from_le_bytes(take(&mut i, 8)?.try_into().ok()?)).ok()?;
        let bytes = take(&mut i, size)?.to_vec();
        out.push((path, bytes));
    }
    Some(out)
}
