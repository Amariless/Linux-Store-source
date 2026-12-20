//! Lector mínimo de SquashFS 4.0, solo lectura: lo justo para sacar el
//! `.desktop` y el icono de un AppImage sin ejecutarlo ni montarlo. Admite
//! gzip, xz y zstd (lo que usan casi todos los AppImages: appimagetool,
//! electron-builder); el resto se rechaza con un mensaje claro.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const MAX_FILE: u64 = 8 << 20;
const NO_FRAG: u32 = 0xFFFF_FFFF;

pub struct Sqfs {
    f: File,
    /// Dónde empieza la imagen dentro del archivo (tras el runtime ELF).
    base: u64,
    block_size: u32,
    comp: u16,
    inode_table: u64,
    dir_table: u64,
    frag_table: u64,
    root: u64,
}

#[derive(Debug, Clone)]
pub enum Inode {
    Dir { block: u32, offset: u16, size: u32 },
    File { start: u64, size: u64, frag: u32, frag_off: u32, blocks: Vec<u32> },
    Symlink(String),
    Other,
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

pub fn compression_name(id: u16) -> &'static str {
    match id {
        1 => "gzip",
        2 => "lzma",
        3 => "lzo",
        4 => "xz",
        5 => "lz4",
        6 => "zstd",
        _ => "desconocida",
    }
}

impl Sqfs {
    pub fn open(mut f: File, base: u64) -> Result<Sqfs, String> {
        let mut sb = [0u8; 96];
        f.seek(SeekFrom::Start(base)).map_err(|e| e.to_string())?;
        f.read_exact(&mut sb).map_err(|_| tr!("El AppImage está incompleto o dañado."))?;
        if &sb[0..4] != b"hsqs" {
            return Err(tr!("No es un AppImage con SquashFS (puede ser de un formato más nuevo, como DwarFS)."));
        }
        if u16le(&sb, 28) != 4 {
            return Err(tr!("Versión de SquashFS no compatible."));
        }
        let comp = u16le(&sb, 20);
        if ![1, 4, 6].contains(&comp) {
            return Err(tr!("Este AppImage usa compresión {a}, que todavía no se puede leer (solo gzip, xz y zstd).", a = compression_name(comp)));
        }
        let block_size = u32le(&sb, 12);
        if !(4096..=1 << 20).contains(&block_size) {
            return Err(tr!("El AppImage está dañado (tamaño de bloque)."));
        }
        Ok(Sqfs {
            f,
            base,
            block_size,
            comp,
            root: u64le(&sb, 32),
            inode_table: u64le(&sb, 64),
            dir_table: u64le(&sb, 72),
            frag_table: u64le(&sb, 80),
        })
    }

    fn read_at(&mut self, off: u64, len: usize) -> Result<Vec<u8>, String> {
        let mut v = vec![0u8; len];
        self.f.seek(SeekFrom::Start(self.base + off)).map_err(|e| e.to_string())?;
        self.f.read_exact(&mut v).map_err(|_| tr!("El AppImage está incompleto o dañado."))?;
        Ok(v)
    }

    fn decompress(comp: u16, data: &[u8], max: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let r = match comp {
            1 => flate2::read::ZlibDecoder::new(data).take(max as u64 + 1).read_to_end(&mut out),
            4 => lzma_rust2::XzReader::new(data, false).take(max as u64 + 1).read_to_end(&mut out),
            _ => {
                let dec = ruzstd::decoding::StreamingDecoder::new(data).map_err(|e| format!("zstd: {e}"))?;
                dec.take(max as u64 + 1).read_to_end(&mut out)
            }
        };
        r.map_err(|e| tr!("No se pudo descomprimir: {e}", e = e))?;
        if out.len() > max {
            return Err(tr!("El AppImage está dañado (bloque demasiado grande)."));
        }
        Ok(out)
    }

    /// Un bloque de metadatos: (contenido, dónde empieza el siguiente).
    fn meta_block(&mut self, at: u64) -> Result<(Vec<u8>, u64), String> {
        let h = self.read_at(at, 2)?;
        let h = u16le(&h, 0);
        let len = (h & 0x7FFF) as usize;
        let raw = self.read_at(at + 2, len)?;
        let data = if h & 0x8000 != 0 { raw } else { Self::decompress(self.comp, &raw, 8192)? };
        Ok((data, at + 2 + len as u64))
    }

    fn data_block(&mut self, at: u64, raw_size: u32) -> Result<(Vec<u8>, u64), String> {
        let on_disk = (raw_size & 0x00FF_FFFF) as u64;
        if on_disk == 0 {
            return Ok((vec![0; self.block_size as usize], at));
        }
        if on_disk > self.block_size as u64 * 2 {
            return Err(tr!("El AppImage está dañado (bloque de datos)."));
        }
        let raw = self.read_at(at, on_disk as usize)?;
        let data = if raw_size & 0x0100_0000 != 0 { raw } else { Self::decompress(self.comp, &raw, self.block_size as usize)? };
        Ok((data, at + on_disk))
    }

    pub fn inode(&mut self, r: u64) -> Result<Inode, String> {
        let mut m = Meta::new(self, self.inode_table + (r >> 16), (r & 0xFFFF) as usize)?;
        let h = m.bytes(16)?;
        Ok(match u16le(&h, 0) {
            1 => {
                let b = m.bytes(16)?;
                Inode::Dir { block: u32le(&b, 0), size: u16le(&b, 8) as u32, offset: u16le(&b, 10) }
            }
            8 => {
                let b = m.bytes(24)?;
                Inode::Dir { block: u32le(&b, 8), size: u32le(&b, 4), offset: u16le(&b, 18) }
            }
            t @ (2 | 9) => {
                let (start, size, frag, frag_off) = if t == 2 {
                    let b = m.bytes(16)?;
                    (u32le(&b, 0) as u64, u32le(&b, 12) as u64, u32le(&b, 4), u32le(&b, 8))
                } else {
                    let b = m.bytes(40)?;
                    (u64le(&b, 0), u64le(&b, 8), u32le(&b, 28), u32le(&b, 32))
                };
                let bs = m.fs.block_size as u64;
                let n = if frag == NO_FRAG { size.div_ceil(bs) } else { size / bs };
                // Los bloques solo se leen si el archivo es pequeño (iconos, .desktop).
                let blocks = if size <= MAX_FILE {
                    let b = m.bytes(n as usize * 4)?;
                    (0..n as usize).map(|i| u32le(&b, i * 4)).collect()
                } else {
                    vec![]
                };
                Inode::File { start, size, frag, frag_off, blocks }
            }
            3 | 10 => {
                let b = m.bytes(8)?;
                let len = u32le(&b, 4) as usize;
                if len > 4096 {
                    return Err(tr!("Enlace no válido dentro del AppImage."));
                }
                Inode::Symlink(String::from_utf8_lossy(&m.bytes(len)?).into_owned())
            }
            _ => Inode::Other,
        })
    }

    pub fn root(&mut self) -> Result<Inode, String> {
        self.inode(self.root)
    }

    /// Entradas de un directorio: (nombre, referencia del inodo).
    pub fn list(&mut self, dir: &Inode) -> Result<Vec<(String, u64)>, String> {
        let Inode::Dir { block, offset, size } = *dir else { return Err(tr!("No es una carpeta.")) };
        let total = (size as usize).saturating_sub(3);
        let mut m = Meta::new(self, self.dir_table + block as u64, offset as usize)?;
        let mut out = Vec::new();
        let mut used = 0;
        while used + 12 <= total {
            let h = m.bytes(12)?;
            used += 12;
            let (count, start) = (u32le(&h, 0) as usize + 1, u32le(&h, 4) as u64);
            if count > 256 {
                return Err(tr!("El AppImage está dañado (carpeta)."));
            }
            for _ in 0..count {
                let e = m.bytes(8)?;
                let name_len = u16le(&e, 6) as usize + 1;
                let name = String::from_utf8_lossy(&m.bytes(name_len)?).into_owned();
                used += 8 + name_len;
                out.push((name, (start << 16) | u16le(&e, 0) as u64));
                if out.len() > 100_000 {
                    return Err(tr!("El AppImage está dañado (carpeta)."));
                }
            }
        }
        Ok(out)
    }

    /// Busca una ruta desde la raíz, siguiendo enlaces (sin salir de la imagen).
    pub fn lookup(&mut self, path: &str) -> Result<Option<Inode>, String> {
        let mut parts: Vec<String> = path.split('/').filter(|p| !p.is_empty() && *p != ".").map(String::from).collect();
        parts.reverse();
        let mut stack: Vec<Inode> = vec![self.root()?];
        let mut hops = 0;
        while let Some(name) = parts.pop() {
            if name == ".." {
                if stack.len() > 1 {
                    stack.pop();
                }
                continue;
            }
            let dir = stack.last().unwrap().clone();
            let Some((_, r)) = self.list(&dir)?.into_iter().find(|(n, _)| *n == name) else { return Ok(None) };
            match self.inode(r)? {
                Inode::Symlink(t) => {
                    hops += 1;
                    if hops > 8 {
                        return Ok(None);
                    }
                    if t.starts_with('/') {
                        stack.truncate(1);
                    }
                    for p in t.split('/').filter(|p| !p.is_empty() && *p != ".").rev() {
                        parts.push(p.to_string());
                    }
                }
                ino => {
                    if parts.is_empty() {
                        return Ok(Some(ino));
                    }
                    stack.push(ino);
                }
            }
        }
        Ok(stack.pop())
    }

    /// Contenido de un archivo pequeño.
    pub fn read_file(&mut self, ino: &Inode) -> Result<Vec<u8>, String> {
        let Inode::File { start, size, frag, frag_off, blocks } = ino else { return Err(tr!("No es un archivo.")) };
        if *size > MAX_FILE {
            return Err(tr!("Archivo demasiado grande."));
        }
        let mut out = Vec::with_capacity(*size as usize);
        let mut at = *start;
        for &b in blocks {
            let (data, next) = self.data_block(at, b)?;
            out.extend_from_slice(&data);
            at = next;
        }
        if *frag != NO_FRAG {
            let ptr = self.read_at(self.frag_table + (*frag as u64 / 512) * 8, 8)?;
            let mut m = Meta::new(self, u64le(&ptr, 0), (*frag as usize % 512) * 16)?;
            let e = m.bytes(16)?;
            let (fstart, fsize) = (u64le(&e, 0), u32le(&e, 8));
            let (data, _) = self.data_block(fstart, fsize)?;
            let tail = (*size % self.block_size as u64) as usize;
            let from = *frag_off as usize;
            out.extend_from_slice(data.get(from..from + tail).ok_or_else(|| tr!("El AppImage está dañado (fragmento)."))?);
        }
        out.truncate(*size as usize);
        Ok(out)
    }
}

/// Lectura seguida de metadatos que pueden ocupar varios bloques.
struct Meta<'a> {
    fs: &'a mut Sqfs,
    buf: Vec<u8>,
    pos: usize,
    next: u64,
}

impl<'a> Meta<'a> {
    fn new(fs: &'a mut Sqfs, at: u64, offset: usize) -> Result<Meta<'a>, String> {
        let (buf, next) = fs.meta_block(at)?;
        if offset > buf.len() {
            return Err(tr!("El AppImage está dañado (metadatos)."));
        }
        Ok(Meta { fs, buf, pos: offset, next })
    }

    fn bytes(&mut self, n: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(n);
        let mut guard = 0;
        while out.len() < n {
            if self.pos == self.buf.len() {
                guard += 1;
                if guard > 2048 {
                    return Err(tr!("El AppImage está dañado (metadatos)."));
                }
                let (buf, next) = self.fs.meta_block(self.next)?;
                if buf.is_empty() {
                    return Err(tr!("El AppImage está dañado (metadatos)."));
                }
                (self.buf, self.pos, self.next) = (buf, 0, next);
            }
            let take = (n - out.len()).min(self.buf.len() - self.pos);
            out.extend_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con el filtro x86, como lo deja `mksquashfs -comp xz -Xbcj x86`.
    #[test]
    fn xz_con_filtro_x86() {
        use base64::Engine;
        let xz = base64::engine::general_purpose::STANDARD.decode("/Td6WFoAAAFpIt42BMEbIQQAIQECAAAAAAAAAKKCqLTgACAAE10ANBvJzUTBUTiAxhlbOHrIF8BvZQAA+4ZGJgABMyFFwISYkEKZDQEAAAAAAVla").unwrap();
        assert_eq!(Sqfs::decompress(4, &xz, 8192).unwrap(), b"hola hola hola hola hola squashfs");
        assert!(Sqfs::decompress(4, &xz, 10).is_err(), "más grande que el bloque");
        assert!(Sqfs::decompress(4, &xz[..30], 8192).is_err(), "cortado");
    }
}
