//! Pairing identifiers. By default they are derived from the photo's content, so converting the same file twice
//! gives the same pair, and no source of randomness is needed on any platform.
use crate::error::{Error, Result};
use crate::source::View;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn block(h: &mut [u32; 8], b: &[u8]) {
    let mut w: Vec<u32> = b
        .chunks_exact(4)
        .map(|c| c.iter().fold(0, |a, x| (a << 8) | u32::from(*x)))
        .collect();
    for i in 16..64 {
        let at = |k: usize| w.get(i - k).copied().unwrap_or(0);
        let (x, y) = (at(15), at(2));
        let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        w.push(at(16).wrapping_add(s0).wrapping_add(at(7)).wrapping_add(s1));
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut i] = *h;
    for (k, w) in K.iter().zip(&w) {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let t1 = i
            .wrapping_add(s1)
            .wrapping_add((e & f) ^ (!e & g))
            .wrapping_add(*k)
            .wrapping_add(*w);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
        (i, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
    }
    for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, i]) {
        *x = x.wrapping_add(y);
    }
}

fn sha256(v: View<'_>) -> Result<[u32; 8]> {
    let mut h = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut at = 0;
    loop {
        let n = (v.len() - at).min(1 << 18);
        let mut buf = v.read(at, n)?;
        at += n;
        let last = at == v.len();
        if last {
            buf.push(0x80);
            while buf.len() % 64 != 56 {
                buf.push(0);
            }
            buf.extend((v.len() * 8).to_be_bytes());
        }
        buf.chunks_exact(64).for_each(|b| block(&mut h, b));
        if last {
            return Ok(h);
        }
    }
}

/// A custom (version 8) UUID made from the SHA-256 of the file.
pub(crate) fn from_content(v: View<'_>) -> Result<String> {
    let [a, b, c, d, ..] = sha256(v)?;
    let (b, c) = ((b & 0xffff_0fff) | 0x8000, (c & 0x3fff_ffff) | 0x8000_0000);
    Ok(format!(
        "{a:08X}-{:04X}-{:04X}-{:04X}-{:04X}{d:08X}",
        b >> 16,
        b & 0xffff,
        c >> 16,
        c & 0xffff
    ))
}

pub(crate) fn check(id: &str) -> Result<String> {
    let ok = id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        });
    ok.then(|| id.to_ascii_uppercase())
        .ok_or(Error::InvalidContentId)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_digests() {
        for (text, want) in [
            ("", 0xe3b0c442u32),
            ("abc", 0xba7816bf),
            (
                "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                0x248d6a61,
            ),
        ] {
            let b = text.as_bytes();
            assert_eq!(sha256(View::new(&b)).unwrap()[0], want);
            check(&from_content(View::new(&b)).unwrap()).unwrap();
        }
        assert!(check("not-a-uuid").is_err());
    }
}
