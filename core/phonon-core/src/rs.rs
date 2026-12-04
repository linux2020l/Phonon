//! Reed-Solomon over GF(2^8) (PROTOCOL 1 and 7.1; the conventions of the `reedsolo`
//! library). Primitive polynomial 0x11D, generator alpha = 2, first root
//! alpha^0 (fcr = 0), systematic: message bytes, then parity bytes. A shortened code
//! (the segment header, the analog meta frame) is the same code with a shorter message.
//!
//! The decoder follows reedsolo's `rs_correct_msg` step by step (Forney syndromes ->
//! Berlekamp-Massey -> Chien search -> Forney magnitudes -> check), so that it gives the
//! same answer as reedsolo not only within the code's capacity but also where it
//! fails or miscorrects. Polynomials are stored highest degree first, as in reedsolo.

/// GF(2^8) log / exp tables, built at compile time.
struct Gf {
    exp: [u8; 512],
    log: [u8; 256],
}

const GF: Gf = {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x: u32 = 1;
    let mut i = 0;
    while i < 255 {
        exp[i] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11D;
        }
        i += 1;
    }
    while i < 512 {
        exp[i] = exp[i - 255];
        i += 1;
    }
    Gf { exp, log }
};

fn mul(x: u8, y: u8) -> u8 {
    if x == 0 || y == 0 {
        return 0;
    }
    GF.exp[GF.log[x as usize] as usize + GF.log[y as usize] as usize]
}

fn div(x: u8, y: u8) -> Option<u8> {
    if y == 0 {
        return None;
    }
    if x == 0 {
        return Some(0);
    }
    Some(GF.exp[(GF.log[x as usize] as usize + 255 - GF.log[y as usize] as usize) % 255])
}

/// alpha^power for any integer power (reedsolo: gf_pow(2, power); the power modulo 255
/// is taken non-negative).
fn alpha_pow(power: i64) -> u8 {
    GF.exp[power.rem_euclid(255) as usize]
}

/// x^power (reedsolo gf_pow): exp[(log[x] * power) mod 255].
fn pow(x: u8, power: i64) -> u8 {
    GF.exp[(GF.log[x as usize] as i64 * power).rem_euclid(255) as usize]
}

fn inverse(x: u8) -> u8 {
    GF.exp[255 - GF.log[x as usize] as usize]
}

/// Horner's scheme, highest degree first.
fn poly_eval(p: &[u8], x: u8) -> u8 {
    let mut y = p[0];
    for &c in &p[1..] {
        y = mul(y, x) ^ c;
    }
    y
}

fn poly_scale(p: &[u8], x: u8) -> Vec<u8> {
    p.iter().map(|&c| mul(c, x)).collect()
}

/// Sum of two polynomials of different lengths, aligned at the lowest degree (the end).
fn poly_add(p: &[u8], q: &[u8]) -> Vec<u8> {
    let n = p.len().max(q.len());
    let mut r = vec![0u8; n];
    for (i, &c) in p.iter().enumerate() {
        r[i + n - p.len()] = c;
    }
    for (i, &c) in q.iter().enumerate() {
        r[i + n - q.len()] ^= c;
    }
    r
}

fn poly_mul(p: &[u8], q: &[u8]) -> Vec<u8> {
    let mut r = vec![0u8; p.len() + q.len() - 1];
    for (j, &qj) in q.iter().enumerate() {
        if qj != 0 {
            for (i, &pi) in p.iter().enumerate() {
                r[i + j] ^= mul(pi, qj);
            }
        }
    }
    r
}

/// The generator polynomial prod (x - alpha^i), i = 0 .. nsym-1.
fn generator(nsym: usize) -> Vec<u8> {
    let mut g = vec![1u8];
    for i in 0..nsym {
        g = poly_mul(&g, &[1, alpha_pow(i as i64)]);
    }
    g
}

/// Why a codeword could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// message + parity longer than 255 bytes
    TooLong(usize),
}

/// message -> message + `nsym` parity bytes (reedsolo `rs_encode_msg`; also the shortened
/// code of `fec.encode_short`). `nsym` = 0 returns the message itself.
pub fn encode(message: &[u8], nsym: usize) -> Result<Vec<u8>, EncodeError> {
    if message.len() + nsym > 255 {
        return Err(EncodeError::TooLong(message.len() + nsym));
    }
    let gen = generator(nsym);
    let mut out = message.to_vec();
    out.resize(message.len() + nsym, 0);
    for i in 0..message.len() {
        let coef = out[i];
        if coef != 0 {
            for j in 1..gen.len() {
                out[i + j] ^= mul(gen[j], coef);
            }
        }
    }
    out[..message.len()].copy_from_slice(message);
    Ok(out)
}

/// Syndromes with reedsolo's leading 0: [0, S_0, ..., S_{nsym-1}].
fn syndromes(msg: &[u8], nsym: usize) -> Vec<u8> {
    let mut s = vec![0u8; nsym + 1];
    for i in 0..nsym {
        s[i + 1] = poly_eval(msg, alpha_pow(i as i64));
    }
    s
}

fn forney_syndromes(synd: &[u8], pos: &[usize], nmess: usize) -> Vec<u8> {
    let mut f = synd[1..].to_vec();
    for &p in pos {
        let x = alpha_pow((nmess - 1 - p) as i64);
        for j in 0..f.len().saturating_sub(1) {
            f[j] = mul(f[j], x) ^ f[j + 1];
        }
    }
    f
}

/// Berlekamp-Massey on the Forney syndromes (reedsolo `rs_find_error_locator` without
/// an erasure locator). None = too many errors.
fn error_locator(synd: &[u8], nsym: usize, erase_count: usize) -> Option<Vec<u8>> {
    let mut err_loc = vec![1u8];
    let mut old_loc = vec![1u8];
    let shift = synd.len().saturating_sub(nsym);
    for i in 0..nsym.saturating_sub(erase_count) {
        let k = i + shift;
        let mut delta = synd[k];
        for j in 1..err_loc.len() {
            // reedsolo (a Python library) indexes synd[K - j]; a negative index there
            // counts from the end of the list: kept as is, so the results match even in that corner.
            let idx = k as i64 - j as i64;
            let idx = if idx < 0 { (idx + synd.len() as i64) as usize } else { idx as usize };
            delta ^= mul(err_loc[err_loc.len() - (j + 1)], synd[idx]);
        }
        old_loc.push(0);
        if delta != 0 {
            if old_loc.len() > err_loc.len() {
                let new_loc = poly_scale(&old_loc, delta);
                old_loc = poly_scale(&err_loc, inverse(delta));
                err_loc = new_loc;
            }
            err_loc = poly_add(&err_loc, &poly_scale(&old_loc, delta));
        }
    }
    let first = err_loc.iter().position(|&c| c != 0).unwrap_or(err_loc.len());
    let err_loc = err_loc[first..].to_vec();
    let errs = err_loc.len() as i64 - 1;
    if (errs - erase_count as i64) * 2 + erase_count as i64 > nsym as i64 {
        return None;
    }
    Some(err_loc)
}

/// Chien search: positions where the (reversed) locator has its roots, or None if their
/// number is not its degree.
fn find_errors(err_loc_rev: &[u8], nmess: usize) -> Option<Vec<usize>> {
    let errs = err_loc_rev.len() - 1;
    let pos: Vec<usize> = (0..nmess)
        .filter(|&i| poly_eval(err_loc_rev, alpha_pow(i as i64)) == 0)
        .map(|i| nmess - 1 - i)
        .collect();
    (pos.len() == errs).then_some(pos)
}

/// Forney algorithm: the error values at `err_pos`, applied to `msg` (reedsolo
/// `rs_correct_errata`). None if the locator's derivative vanishes.
fn correct_errata(msg: &[u8], synd: &[u8], err_pos: &[usize]) -> Option<Vec<u8>> {
    let n = msg.len();
    let coef_pos: Vec<usize> = err_pos.iter().map(|&p| n - 1 - p).collect();
    let mut err_loc = vec![1u8];
    for &i in &coef_pos {
        err_loc = poly_mul(&err_loc, &[alpha_pow(i as i64), 1]);
    }
    // Error evaluator: (synd reversed * err_loc) mod x^(nsym'+1), nsym' = deg err_loc.
    let synd_rev: Vec<u8> = synd.iter().rev().cloned().collect();
    let prod = poly_mul(&synd_rev, &err_loc);
    let keep = (err_loc.len()).min(prod.len()); // the last (len(err_loc)-1)+1 coefficients
    let mut err_eval: Vec<u8> = prod[prod.len() - keep..].to_vec();
    err_eval.reverse();

    let x: Vec<u8> = coef_pos.iter().map(|&c| pow(2, -(255 - c as i64))).collect();
    let mut e = vec![0u8; n];
    for (i, &xi) in x.iter().enumerate() {
        let xi_inv = inverse(xi);
        let mut prime = 1u8;
        for (j, &xj) in x.iter().enumerate() {
            if j != i {
                prime = mul(prime, 1 ^ mul(xi_inv, xj));
            }
        }
        if prime == 0 {
            return None;
        }
        let rev: Vec<u8> = err_eval.iter().rev().cloned().collect();
        let y = mul(pow(xi, 1), poly_eval(&rev, xi_inv));
        e[err_pos[i]] = div(y, prime)?;
    }
    Some(msg.iter().zip(&e).map(|(a, b)| a ^ b).collect())
}

/// One decoding attempt (reedsolo `rs_correct_msg`): (message, errata count) or None.
fn correct(codeword: &[u8], nsym: usize, erase_pos: &[usize]) -> Option<(Vec<u8>, usize)> {
    if codeword.len() > 255 || nsym > codeword.len() || erase_pos.len() > nsym {
        return None;
    }
    let mut msg = codeword.to_vec();
    for &p in erase_pos {
        *msg.get_mut(p)? = 0; // an erasure outside the codeword: invalid input
    }
    let synd = syndromes(&msg, nsym);
    if synd.iter().all(|&s| s == 0) {
        let k = msg.len() - nsym;
        return Some((msg[..k].to_vec(), erase_pos.len()));
    }
    let fsynd = forney_syndromes(&synd, erase_pos, msg.len());
    let err_loc = error_locator(&fsynd, nsym, erase_pos.len())?;
    let rev: Vec<u8> = err_loc.iter().rev().cloned().collect();
    let err_pos = find_errors(&rev, msg.len())?;
    let all: Vec<usize> = erase_pos.iter().chain(&err_pos).cloned().collect();
    let fixed = correct_errata(&msg, &synd, &all)?;
    if syndromes(&fixed, nsym).iter().any(|&s| s != 0) {
        return None;
    }
    let k = fixed.len() - nsym;
    Some((fixed[..k].to_vec(), all.len()))
}

/// codeword -> (message, number of corrected bytes), or None if uncorrectable: with
/// erasures (byte positions known to be unreliable) first if there are 1..=nsym of them,
/// then without. `nsym` = 0: the codeword is the message.
pub fn decode(codeword: &[u8], nsym: usize, erasures: Option<&[usize]>) -> Option<(Vec<u8>, usize)> {
    if nsym == 0 {
        return Some((codeword.to_vec(), 0));
    }
    if let Some(e) = erasures {
        if !e.is_empty() && e.len() <= nsym {
            if let Some(r) = correct(codeword, nsym, e) {
                return Some(r);
            }
        }
    }
    correct(codeword, nsym, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrects_up_to_half_the_parity() {
        let msg: Vec<u8> = (0..223).map(|i| (i * 31 % 256) as u8).collect();
        let cw = encode(&msg, 32).unwrap();
        let mut bad = cw.clone();
        for i in 0..16 {
            bad[i * 13] ^= 0x5A;
        }
        assert_eq!(decode(&bad, 32, None), Some((msg.clone(), 16)));
        // 17 errors: beyond the capacity, no correct answer.
        bad[250] ^= 1;
        assert_ne!(decode(&bad, 32, None).map(|r| r.0), Some(msg.clone()));
        // with erasures: 10 errors + 12 erasures (2*10 + 12 = 32)
        let mut bad = cw.clone();
        let er: Vec<usize> = (0..12).map(|i| 100 + i).collect();
        for &p in &er {
            bad[p] = 0xFF;
        }
        for i in 0..10 {
            bad[i * 7] ^= 3;
        }
        assert_eq!(decode(&bad, 32, Some(&er)).unwrap().0, msg);
    }

    #[test]
    fn shortened() {
        let msg = b"a short header, 24 bytes";
        let cw = encode(msg, 16).unwrap();
        assert_eq!(cw.len(), 40);
        let mut bad = cw.clone();
        bad[3] ^= 0x10;
        bad[30] ^= 0x01;
        assert_eq!(decode(&bad, 16, None).unwrap().0, msg.to_vec());
    }
}
