//! Deciding whether a published version is newer, and checking that a
//! downloaded file is the one that was published.
//!
//! Nothing here touches the network or the disk.

use std::fmt;

/// A version number of the form `MAJOR.MINOR.PATCH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Reads `1.2.3`, with or without a leading `v` and surrounding blanks.
    /// Anything else, including pre-release suffixes, is refused: an update
    /// is only offered for a version the program is sure to understand.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut parts = text.split('.');
        let mut next = || {
            let part = parts.next()?;
            // `u32::from_str` accepts a leading `+`; a version does not.
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            part.parse::<u32>().ok()
        };
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The published version, when it is strictly newer than the running one.
/// Text that is not a version, on either side, means no update.
#[must_use]
pub fn newer(running: &str, published: &str) -> Option<Version> {
    let running = Version::parse(running)?;
    let published = Version::parse(published)?;
    (published > running).then_some(published)
}

/// SHA-256 of `data` (FIPS 180-4).
#[must_use]
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    // The message, a 1 bit, zeros, then the length in bits on 64 bits, up
    // to a multiple of 64 bytes.
    let bit_len = u64::try_from(data.len())
        .unwrap_or(u64::MAX)
        .wrapping_mul(8);
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for block in message.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (value, add) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *value = value.wrapping_add(add);
        }
    }

    let mut digest = [0u8; 32];
    for (bytes, value) in digest.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *bytes = value.to_be_bytes();
    }
    digest
}

/// Lower-case hexadecimal text of a digest.
#[must_use]
pub fn hex(digest: &[u8]) -> String {
    use fmt::Write;
    digest.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Whether `data` has the SHA-256 given by a checksum file, whose first
/// word is the digest in hexadecimal (the `sha256sum` format).
#[must_use]
pub fn matches_checksum(data: &[u8], checksum_file: &str) -> bool {
    let Some(expected) = checksum_file.split_whitespace().next() else {
        return false;
    };
    // A full digest, and nothing shorter that would match by accident.
    expected.len() == 64 && expected.eq_ignore_ascii_case(&hex(&sha256(data)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_with_or_without_the_tag_prefix() {
        let expected = Version {
            major: 1,
            minor: 20,
            patch: 3,
        };
        assert_eq!(Version::parse("1.20.3"), Some(expected));
        assert_eq!(Version::parse("v1.20.3"), Some(expected));
        assert_eq!(Version::parse("  1.20.3\r\n"), Some(expected));
        assert_eq!(expected.to_string(), "1.20.3");
    }

    #[test]
    fn anything_that_is_not_a_plain_version_is_refused() {
        for text in [
            "",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1..3",
            "1.2.3-beta",
            "+1.2.3",
            "1.2.+3",
            "latest",
            "<html>",
            "1.2.99999999999",
        ] {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn numbers_are_compared_as_numbers_not_as_text() {
        assert_eq!(
            newer("0.9.0", "0.10.0").map(|v| v.to_string()),
            Some("0.10.0".to_owned())
        );
        assert_eq!(
            newer("0.1.9", "0.2.0").map(|v| v.to_string()),
            Some("0.2.0".to_owned())
        );
        assert_eq!(
            newer("1.0.0", "v1.0.1").map(|v| v.to_string()),
            Some("1.0.1".to_owned())
        );
    }

    #[test]
    fn the_same_or_an_older_version_is_not_an_update() {
        assert_eq!(newer("0.2.0", "0.2.0"), None);
        assert_eq!(newer("0.2.0", "0.1.9"), None);
        assert_eq!(newer("1.0.0", "0.99.99"), None);
    }

    #[test]
    fn an_unreadable_answer_is_not_an_update() {
        // An error page, an empty file, a version scheme from the future.
        assert_eq!(newer("0.1.0", "<!DOCTYPE html>"), None);
        assert_eq!(newer("0.1.0", ""), None);
        assert_eq!(newer("0.1.0", "2.0.0-rc1"), None);
        assert_eq!(newer("not a version", "9.9.9"), None);
    }

    #[test]
    fn sha256_matches_the_published_test_vectors() {
        // FIPS 180-4 examples, and one message longer than a block.
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            hex(&sha256(&[b'a'; 1_000])),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    #[test]
    fn a_download_is_accepted_only_with_its_exact_checksum() {
        let file = b"abc";
        let good =
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD *OmniVolume.exe\n";
        assert!(matches_checksum(file, good));
        // One byte off, a truncated digest, an empty or unrelated answer.
        assert!(!matches_checksum(b"abd", good));
        assert!(!matches_checksum(file, "ba7816bf  OmniVolume.exe"));
        assert!(!matches_checksum(file, ""));
        assert!(!matches_checksum(file, "<html>Not Found</html>"));
    }
}
