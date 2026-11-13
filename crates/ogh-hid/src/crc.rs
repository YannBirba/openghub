//! CRC-16/CCITT (poly 0x1021, init 0xFFFF, no reflection, no final xor —
//! a.k.a. CRC-16/CCITT-FALSE), used by HID++ onboard-profile sectors: the
//! last two bytes of each sector hold the CRC of the preceding bytes, big
//! endian. Same algorithm as libratbag `hidpp_crc_ccitt` (seed 0xFFFF) and
//! Solaar `common.crc16`.

/// Computes the CRC-16/CCITT-FALSE of `data`.
pub fn crc_ccitt(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFFu16, |mut crc, &b| {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
        crc
    })
}

/// Checks a sector whose last two bytes are its big-endian CRC.
/// Returns `(stored, computed)` on mismatch.
pub fn check_sector(sector: &[u8]) -> Result<(), (u16, u16)> {
    if sector.len() < 2 {
        return Err((0, 0));
    }
    let (body, tail) = sector.split_at(sector.len() - 2);
    let stored = u16::from_be_bytes([tail[0], tail[1]]);
    let computed = crc_ccitt(body);
    if stored == computed {
        Ok(())
    } else {
        Err((stored, computed))
    }
}

/// Writes the CRC of `sector[..len-2]` into its last two bytes.
pub fn seal_sector(sector: &mut [u8]) {
    if sector.len() < 2 {
        return;
    }
    let n = sector.len() - 2;
    let crc = crc_ccitt(&sector[..n]);
    sector[n..].copy_from_slice(&crc.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_value() {
        // Standard check value of CRC-16/CCITT-FALSE.
        assert_eq!(crc_ccitt(b"123456789"), 0x29B1);
        assert_eq!(crc_ccitt(b""), 0xFFFF);
    }

    #[test]
    fn seal_and_check() {
        let mut s = vec![0xAB; 255];
        assert!(check_sector(&s).is_err());
        seal_sector(&mut s);
        assert!(check_sector(&s).is_ok());
        s[10] ^= 1;
        assert!(check_sector(&s).is_err());
    }
}
