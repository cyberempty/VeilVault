//! Reed-Solomon error correction over GF(256): RS(255, 223), 32 parity bytes, so up to
//! 16 damaged bytes per 255-byte block are repaired. Parameters (polynomial 0x11d,
//! generator 2, first root 0) match the Python "reedsolo" library used by the first
//! versions of VeilVault, so older files stay readable.

use std::sync::OnceLock;

pub const NSYM: usize = 32;
/// Data bytes per block.
pub const CHUNK: usize = 255 - NSYM;

struct Tables {
    exp: [u8; 512],
    log: [u8; 256],
}

fn t() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut exp = [0u8; 512];
        let mut log = [0u8; 256];
        let mut x: u32 = 1;
        for i in 0..255 {
            exp[i] = x as u8;
            log[x as usize] = i as u8;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= 0x11d;
            }
        }
        for i in 255..512 {
            exp[i] = exp[i - 255];
        }
        Tables { exp, log }
    })
}

fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        let t = t();
        t.exp[t.log[a as usize] as usize + t.log[b as usize] as usize]
    }
}

fn div(a: u8, b: u8) -> u8 {
    debug_assert!(b != 0);
    if a == 0 {
        0
    } else {
        let t = t();
        t.exp[(t.log[a as usize] as usize + 255 - t.log[b as usize] as usize) % 255]
    }
}

fn alpha_pow(p: usize) -> u8 {
    t().exp[p % 255]
}

fn generator() -> Vec<u8> {
    // product of (x - alpha^i), highest degree first
    let mut g = vec![1u8];
    for i in 0..NSYM {
        let r = alpha_pow(i);
        let mut next = vec![0u8; g.len() + 1];
        for (j, &c) in g.iter().enumerate() {
            next[j] ^= c;
            next[j + 1] ^= mul(c, r);
        }
        g = next;
    }
    g
}

/// message (1..=223 bytes) -> message + 32 parity bytes
pub fn encode(msg: &[u8]) -> Vec<u8> {
    assert!(!msg.is_empty() && msg.len() <= CHUNK);
    let g = generator();
    let mut out = vec![0u8; msg.len() + NSYM];
    out[..msg.len()].copy_from_slice(msg);
    for i in 0..msg.len() {
        let coef = out[i];
        if coef != 0 {
            for j in 1..g.len() {
                out[i + j] ^= mul(g[j], coef);
            }
        }
    }
    out[..msg.len()].copy_from_slice(msg);
    out
}

fn syndromes(cw: &[u8]) -> [u8; NSYM] {
    let mut s = [0u8; NSYM];
    for (i, si) in s.iter_mut().enumerate() {
        let x = alpha_pow(i);
        let mut y = 0u8;
        for &c in cw {
            y = mul(y, x) ^ c;
        }
        *si = y;
    }
    s
}

fn eval_low(poly: &[u8], x: u8) -> u8 {
    // lowest degree first
    let mut y = 0u8;
    for &c in poly.iter().rev() {
        y = mul(y, x) ^ c;
    }
    y
}

/// message + parity -> repaired message, or None when it is damaged beyond repair.
pub fn decode(block: &[u8]) -> Option<Vec<u8>> {
    let n = block.len();
    if n <= NSYM || n > 255 {
        return None;
    }
    let mut cw = block.to_vec();
    let s = syndromes(&cw);
    if s.iter().all(|&v| v == 0) {
        return Some(cw[..n - NSYM].to_vec());
    }

    // Berlekamp-Massey: error locator c (lowest degree first)
    let mut c = vec![1u8];
    let mut b = vec![1u8];
    let (mut l, mut m, mut bb) = (0usize, 1usize, 1u8);
    for i in 0..NSYM {
        let mut d = s[i];
        for k in 1..=l {
            if k < c.len() {
                d ^= mul(c[k], s[i - k]);
            }
        }
        if d == 0 {
            m += 1;
            continue;
        }
        let coef = div(d, bb);
        let old = c.clone();
        if c.len() < b.len() + m {
            c.resize(b.len() + m, 0);
        }
        for (k, &bv) in b.iter().enumerate() {
            c[k + m] ^= mul(coef, bv);
        }
        if 2 * l <= i {
            l = i + 1 - l;
            b = old;
            bb = d;
            m = 1;
        } else {
            m += 1;
        }
    }
    while c.len() > l + 1 && *c.last().unwrap() == 0 {
        c.pop();
    }
    if l == 0 || l > NSYM / 2 {
        return None;
    }

    // Chien search: error at power p (position n-1-p) when locator(alpha^-p) == 0
    let mut powers = Vec::new();
    for p in 0..n {
        if eval_low(&c, alpha_pow(255 - (p % 255))) == 0 {
            powers.push(p);
        }
    }
    if powers.len() != l {
        return None;
    }

    // Forney: error values (first root 0 -> multiply by X)
    let mut omega = vec![0u8; NSYM];
    for (k, o) in omega.iter_mut().enumerate() {
        let mut v = 0u8;
        for j in 0..=k.min(c.len() - 1) {
            v ^= mul(s[k - j], c[j]);
        }
        *o = v;
    }
    let deriv: Vec<u8> = (1..c.len()).map(|i| if i % 2 == 1 { c[i] } else { 0 }).collect(); // coefficient of x^(i-1)
    for &p in &powers {
        let xinv = alpha_pow(255 - (p % 255));
        let den = eval_low(&deriv, xinv);
        if den == 0 {
            return None;
        }
        let e = mul(alpha_pow(p), div(eval_low(&omega, xinv), den));
        cw[n - 1 - p] ^= e;
    }
    if syndromes(&cw).iter().any(|&v| v != 0) {
        return None;
    }
    Some(cw[..n - NSYM].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed >> 33
    }

    #[test]
    fn roundtrip_and_repair() {
        let mut seed = 7u64;
        for len in [1usize, 2, 50, 100, 222, 223] {
            let msg: Vec<u8> = (0..len).map(|_| lcg(&mut seed) as u8).collect();
            let cw = encode(&msg);
            assert_eq!(cw.len(), len + NSYM);
            assert_eq!(decode(&cw).unwrap(), msg);
            for errors in [1usize, 5, 16] {
                let mut bad = cw.clone();
                let mut hit = std::collections::HashSet::new();
                while hit.len() < errors {
                    let pos = lcg(&mut seed) as usize % bad.len();
                    if hit.insert(pos) {
                        bad[pos] ^= (lcg(&mut seed) as u8) | 1;
                    }
                }
                assert_eq!(decode(&bad).unwrap(), msg, "len {len} errors {errors}");
            }
        }
    }

    #[test]
    fn too_many_errors_is_not_silently_wrong_often() {
        let mut seed = 99u64;
        let msg: Vec<u8> = (0..223).map(|_| lcg(&mut seed) as u8).collect();
        let cw = encode(&msg);
        let mut wrong = 0;
        for _ in 0..200 {
            let mut bad = cw.clone();
            for pos in 0..40 {
                bad[pos * 5 % 255] ^= (lcg(&mut seed) as u8) | 1;
            }
            if let Some(m) = decode(&bad) {
                if m != msg {
                    wrong += 1;
                }
            }
        }
        assert!(wrong < 5, "miscorrections: {wrong}"); // the cipher tag catches them anyway
    }
}
