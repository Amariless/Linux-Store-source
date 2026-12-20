//! Lectura mínima de OpenPGP (RFC 4880 / 9580), solo para MOSTRAR qué clave
//! firma algo. La verificación criptográfica la hacen pacman, apt, dnf y
//! flatpak; esto nunca la sustituye.

use base64::Engine;

/// Un paquete OpenPGP: (tag, cuerpo).
fn packets(data: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let hdr = data[i];
        if hdr & 0x80 == 0 {
            break;
        }
        i += 1;
        let (tag, len) = if hdr & 0x40 != 0 {
            // Formato nuevo.
            let tag = hdr & 0x3f;
            let Some(&b0) = data.get(i) else { break };
            let len = if b0 < 192 {
                i += 1;
                b0 as usize
            } else if b0 < 224 {
                let Some(&b1) = data.get(i + 1) else { break };
                i += 2;
                ((b0 as usize - 192) << 8) + b1 as usize + 192
            } else if b0 == 255 {
                let Some(b) = data.get(i + 1..i + 5) else { break };
                i += 5;
                u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
            } else {
                // Longitudes parciales: no aparecen en firmas ni claves.
                break;
            };
            (tag, len)
        } else {
            // Formato antiguo.
            let tag = (hdr >> 2) & 0x0f;
            let len = match hdr & 0x03 {
                0 => {
                    let Some(&b) = data.get(i) else { break };
                    i += 1;
                    b as usize
                }
                1 => {
                    let Some(b) = data.get(i..i + 2) else { break };
                    i += 2;
                    u16::from_be_bytes([b[0], b[1]]) as usize
                }
                2 => {
                    let Some(b) = data.get(i..i + 4) else { break };
                    i += 4;
                    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
                }
                _ => data.len() - i,
            };
            (tag, len)
        };
        let Some(body) = data.get(i..i + len) else { break };
        out.push((tag, body));
        i += len;
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Recorre subpaquetes de firma y devuelve el emisor: huella (tipo 33) si
/// existe, si no el key id (tipo 16).
fn issuer_from_subpackets(mut sp: &[u8], fpr: &mut Option<String>, keyid: &mut Option<String>) {
    while !sp.is_empty() {
        let b0 = sp[0] as usize;
        let (len, skip) = if b0 < 192 {
            (b0, 1)
        } else if b0 < 255 {
            if sp.len() < 2 {
                return;
            }
            (((b0 - 192) << 8) + sp[1] as usize + 192, 2)
        } else {
            if sp.len() < 5 {
                return;
            }
            (u32::from_be_bytes([sp[1], sp[2], sp[3], sp[4]]) as usize, 5)
        };
        let Some(body) = sp.get(skip..skip + len) else { return };
        if let Some((&t, data)) = body.split_first() {
            match t & 0x7f {
                33 if data.len() > 1 => *fpr = Some(hex(&data[1..])),
                16 if data.len() == 8 => *keyid = Some(hex(data)),
                _ => {}
            }
        }
        sp = &sp[skip + len..];
    }
}

/// Emisor de una firma binaria (paquete tag 2). Huella o key id en hex.
pub fn signature_issuer(sig: &[u8]) -> Option<String> {
    let (tag, body) = *packets(sig).first()?;
    if tag != 2 || body.is_empty() {
        return None;
    }
    let mut fpr = None;
    let mut keyid = None;
    match body[0] {
        4..=6 => {
            // versión, tipo, algoritmo clave, algoritmo hash, longitudes...
            let wide = body[0] == 6; // v6 usa longitudes de 4 bytes
            let mut i = 4;
            let read_len = |i: &mut usize| -> Option<usize> {
                if wide {
                    let b = body.get(*i..*i + 4)?;
                    *i += 4;
                    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
                } else {
                    let b = body.get(*i..*i + 2)?;
                    *i += 2;
                    Some(u16::from_be_bytes([b[0], b[1]]) as usize)
                }
            };
            let hl = read_len(&mut i)?;
            issuer_from_subpackets(body.get(i..i + hl)?, &mut fpr, &mut keyid);
            i += hl;
            let ul = read_len(&mut i)?;
            issuer_from_subpackets(body.get(i..i + ul)?, &mut fpr, &mut keyid);
        }
        3 => {
            // v3: key id en bytes 7..15.
            keyid = body.get(7..15).map(hex);
        }
        _ => return None,
    }
    fpr.or(keyid)
}

/// Emisor de una firma en base64 (campo %PGPSIG% de las bases de pacman).
pub fn signature_issuer_b64(b64: &str) -> Option<String> {
    let clean: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    let raw = base64::engine::general_purpose::STANDARD.decode(clean).ok()?;
    signature_issuer(&raw)
}

/// Quita la armadura ASCII ("-----BEGIN PGP PUBLIC KEY BLOCK-----").
pub fn dearmor(text: &str) -> Option<Vec<u8>> {
    let mut in_body = false;
    let mut b64 = String::new();
    let mut past_headers = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with("-----BEGIN PGP") {
            in_body = true;
            past_headers = false;
            continue;
        }
        if l.starts_with("-----END PGP") {
            break;
        }
        if !in_body {
            continue;
        }
        if !past_headers {
            if l.is_empty() {
                past_headers = true;
                continue;
            }
            if l.contains(": ") {
                continue;
            }
            past_headers = true;
        }
        if l.starts_with('=') {
            continue; // CRC24
        }
        b64.push_str(l);
    }
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}

/// Huellas v4 de las claves públicas primarias (tag 6) de un keyring.
pub fn key_fingerprints(data: &[u8]) -> Vec<String> {
    let owned;
    let data = if data.starts_with(b"-----") {
        match dearmor(&String::from_utf8_lossy(data)) {
            Some(d) => {
                owned = d;
                &owned[..]
            }
            None => return vec![],
        }
    } else {
        data
    };
    let mut out = Vec::new();
    for (tag, body) in packets(data) {
        if tag == 6 && body.first() == Some(&4) && body.len() < 0x10000 {
            let mut h = sha1_smol::Sha1::new();
            h.update(&[0x99, (body.len() >> 8) as u8, body.len() as u8]);
            h.update(body);
            let fp = hex(&h.digest().bytes());
            if !out.contains(&fp) {
                out.push(fp);
            }
        }
    }
    out
}

/// Base64 de un campo de configuración a bytes.
pub fn decode(b64: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()
}

/// Formatea una huella en bloques de 4 para leerla mejor.
pub fn pretty(fp: &str) -> String {
    fp.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Construye una firma v4 mínima con subpaquetes 33 (huella) y 16 (key id).
    fn fake_sig(fpr: &[u8; 20], keyid: &[u8; 8]) -> Vec<u8> {
        let mut hashed = vec![22u8, 33, 4];
        hashed.extend_from_slice(fpr);
        let mut unhashed = vec![9u8, 16];
        unhashed.extend_from_slice(keyid);
        let mut body = vec![4u8, 0x00, 22, 10];
        body.extend_from_slice(&(hashed.len() as u16).to_be_bytes());
        body.extend_from_slice(&hashed);
        body.extend_from_slice(&(unhashed.len() as u16).to_be_bytes());
        body.extend_from_slice(&unhashed);
        body.extend_from_slice(&[0xAB, 0xCD]); // 16 bits del hash
        let mut pkt = vec![0xC2, body.len() as u8];
        pkt.extend(body);
        pkt
    }

    #[test]
    fn issuer_prefiere_huella() {
        let fpr = [0x11u8; 20];
        let sig = fake_sig(&fpr, &[0x22; 8]);
        assert_eq!(signature_issuer(&sig).unwrap(), "11".repeat(20));
        let b64 = base64::engine::general_purpose::STANDARD.encode(&sig);
        assert_eq!(signature_issuer_b64(&b64).unwrap(), "11".repeat(20));
    }

    #[test]
    fn issuer_keyid_si_no_hay_huella() {
        let mut body = vec![4u8, 0x00, 1, 8, 0, 0];
        let unhashed = [9u8, 16, 1, 2, 3, 4, 5, 6, 7, 8];
        body.extend_from_slice(&(unhashed.len() as u16).to_be_bytes());
        body.extend_from_slice(&unhashed);
        // Formato antiguo, tag 2, longitud de 1 byte.
        let mut pkt = vec![0x88, body.len() as u8];
        pkt.extend(body);
        assert_eq!(signature_issuer(&pkt).unwrap(), "0102030405060708");
    }

    #[test]
    fn basura_no_rompe() {
        assert_eq!(signature_issuer(&[]), None);
        assert_eq!(signature_issuer(&[0xff, 0xff, 0xff]), None);
        assert_eq!(signature_issuer_b64("no es base64 !!"), None);
        assert!(key_fingerprints(&[0x99, 0x00]).is_empty());
    }

    #[test]
    fn huella_v4_conocida() {
        // Paquete de clave pública v4 de prueba (Ed25519) y su huella SHA-1,
        // calculada aparte sobre 0x99 || len || cuerpo.
        let body: Vec<u8> = {
            let mut b = vec![4u8, 0x5f, 0x00, 0x00, 0x00, 22, 9];
            b.extend_from_slice(&[0x2b, 0x06, 0x01, 0x04, 0x01, 0xda, 0x47, 0x0f, 0x01]);
            b.extend_from_slice(&[0x01, 0x07]);
            b.extend_from_slice(&[0x40; 33]);
            b
        };
        let mut pkt = vec![0x98, body.len() as u8];
        pkt.extend(&body);
        let mut h = sha1_smol::Sha1::new();
        h.update(&[0x99, 0, body.len() as u8]);
        h.update(&body);
        let expected = h.digest().to_string().to_uppercase();
        assert_eq!(key_fingerprints(&pkt), vec![expected.clone()]);
        // Con armadura ASCII también.
        let armored = format!(
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\nComment: prueba\n\n{}\n=abcd\n-----END PGP PUBLIC KEY BLOCK-----\n",
            base64::engine::general_purpose::STANDARD.encode(&pkt)
        );
        assert_eq!(key_fingerprints(armored.as_bytes()), vec![expected]);
    }

    #[test]
    fn pretty_bloques() {
        assert_eq!(pretty("ABCDEF0123456789"), "ABCD EF01 2345 6789");
    }
}
