//! Minimal HID report-descriptor parser (top-level collections + report ids).
//!
//! Item encoding per the USB "Device Class Definition for HID 1.11", §6.2.2:
//! prefix byte `tag(4) | type(2) | size(2)`, size code 3 meaning 4 bytes,
//! `0xFE` introducing a long item.

/// A top-level (application) collection found in a report descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TopLevelCollection {
    pub usage_page: u16,
    pub usage: u16,
    /// Report ids declared inside this collection.
    pub report_ids: Vec<u8>,
}

/// Parses the top-level collections of a report descriptor. Never panics;
/// truncated descriptors yield what was parsed so far.
pub fn parse_top_level_collections(desc: &[u8]) -> Vec<TopLevelCollection> {
    let mut out: Vec<TopLevelCollection> = Vec::new();
    let mut usage_page: u16 = 0;
    // (explicit page from a 4-byte usage, usage id)
    let mut local_usage: Option<(Option<u16>, u16)> = None;
    let mut depth: usize = 0;
    let mut i = 0usize;
    while i < desc.len() {
        let prefix = desc[i];
        if prefix == 0xFE {
            // long item: 0xFE, size, tag, data...
            let size = desc.get(i + 1).copied().unwrap_or(0) as usize;
            i += 3 + size;
            continue;
        }
        let size = match prefix & 0x03 {
            3 => 4,
            n => n as usize,
        };
        let kind = (prefix >> 2) & 0x03;
        let tag = prefix >> 4;
        let Some(data) = desc.get(i + 1..i + 1 + size) else {
            break;
        };
        let value = data
            .iter()
            .enumerate()
            .fold(0u32, |acc, (n, b)| acc | (u32::from(*b) << (8 * n)));
        i += 1 + size;
        match (kind, tag) {
            // Main / Collection
            (0, 0x0A) => {
                if depth == 0 {
                    let (page, usage) = match local_usage {
                        Some((Some(page), usage)) => (page, usage),
                        Some((None, usage)) => (usage_page, usage),
                        None => (usage_page, 0),
                    };
                    out.push(TopLevelCollection {
                        usage_page: page,
                        usage,
                        report_ids: Vec::new(),
                    });
                }
                depth += 1;
                local_usage = None;
            }
            // Main / End Collection
            (0, 0x0C) => {
                depth = depth.saturating_sub(1);
                local_usage = None;
            }
            // Other main items reset locals
            (0, _) => local_usage = None,
            // Global / Usage Page
            (1, 0x00) => usage_page = (value & 0xFFFF) as u16,
            // Global / Report ID
            (1, 0x08) => {
                if let Some(c) = out.last_mut() {
                    if depth > 0 {
                        c.report_ids.push((value & 0xFF) as u8);
                    }
                }
            }
            // Local / Usage (first one wins for the collection)
            (2, 0x00) if local_usage.is_none() => {
                let page = (size == 4).then_some((value >> 16) as u16);
                local_usage = Some((page, (value & 0xFFFF) as u16));
            }
            _ => {}
        }
    }
    out.iter_mut().for_each(|c| {
        c.report_ids.sort_unstable();
        c.report_ids.dedup();
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Descriptor shaped like a Logitech HID++ vendor interface: two
    /// vendor collections (short 0x10 / long 0x11) on usage page 0xFF00.
    const HIDPP_DESC: &[u8] = &[
        0x06, 0x00, 0xFF, // Usage Page (0xFF00)
        0x09, 0x01, // Usage (1)
        0xA1, 0x01, // Collection (Application)
        0x85, 0x10, //   Report ID 0x10
        0x75, 0x08, 0x95, 0x06, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x09, 0x01, 0x81, 0x00, 0x09, 0x01,
        0x91, 0x00, 0xC0, // End Collection
        0x06, 0x00, 0xFF, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x11, 0x75, 0x08, 0x95, 0x13, 0x09, 0x02,
        0x81, 0x00, 0x09, 0x02, 0x91, 0x00, 0xC0,
    ];

    #[test]
    fn parses_hidpp_collections() {
        let c = parse_top_level_collections(HIDPP_DESC);
        assert_eq!(c.len(), 2);
        assert_eq!(
            (c[0].usage_page, c[0].usage, c[0].report_ids.clone()),
            (0xFF00, 1, vec![0x10])
        );
        assert_eq!(
            (c[1].usage_page, c[1].usage, c[1].report_ids.clone()),
            (0xFF00, 2, vec![0x11])
        );
    }

    #[test]
    fn mouse_and_truncated() {
        // Generic desktop / mouse
        let mouse = [
            0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00, 0xC0, 0xC0,
        ];
        let c = parse_top_level_collections(&mouse);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].usage_page, c[0].usage), (1, 2));
        // truncated in the middle of an item: no panic
        let _ = parse_top_level_collections(&HIDPP_DESC[..HIDPP_DESC.len() - 9]);
        let _ = parse_top_level_collections(&[0x06, 0x00]);
        let _ = parse_top_level_collections(&[0xFE, 0xFF]);
    }
}
