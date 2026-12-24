//! Opens .deb and .rpm packages and single files inside an ISO image.

use std::io::{Cursor, Read};

use anyhow::{Context, Result, bail};

use crate::fetch::Fetch;

/// Decompressed when it is compressed, otherwise as it was.
pub fn unpack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    reader(bytes)?.read_to_end(&mut out)?;
    Ok(out)
}

fn reader(bytes: &[u8]) -> Result<Box<dyn Read + '_>> {
    Ok(if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Box::new(zstd::stream::read::Decoder::new(bytes)?)
    } else if bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z']) {
        Box::new(liblzma::read::XzDecoder::new(bytes))
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::read::MultiGzDecoder::new(bytes))
    } else {
        Box::new(Cursor::new(bytes))
    })
}

/// Every file of the package whose name `wanted` accepts.
pub fn files(package: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    if package.starts_with(b"!<arch>\n") {
        deb(package, wanted)
    } else if package.starts_with(&[0xed, 0xab, 0xee, 0xdb]) {
        rpm(package, wanted)
    } else {
        bail!("neither a .deb nor an .rpm")
    }
}

fn deb(package: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    let mut at = 8;
    while at + 60 <= package.len() {
        let head = &package[at..at + 60];
        let name = std::str::from_utf8(&head[..16])?.trim();
        let size: usize = std::str::from_utf8(&head[48..58])?.trim().parse()?;
        let body = package.get(at + 60..at + 60 + size).context("the package ends too early")?;
        if name.starts_with("data.tar") {
            let mut out = Vec::new();
            for entry in tar::Archive::new(reader(body)?).entries()? {
                let mut entry = entry?;
                let path = entry.path()?.to_string_lossy().trim_start_matches("./").to_string();
                if entry.header().entry_type().is_file() && wanted(&path) {
                    let mut bytes = Vec::new();
                    entry.read_to_end(&mut bytes)?;
                    out.push((path, bytes));
                }
            }
            return Ok(out);
        }
        at += 60 + size + size % 2;
    }
    bail!("no data in the package")
}

fn be32(bytes: &[u8], at: usize) -> Result<usize> {
    let part = bytes.get(at..at + 4).context("the package ends too early")?;
    Ok(u32::from_be_bytes(part.try_into()?) as usize)
}

fn rpm(package: &[u8], wanted: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    // Lead, signature header (padded to 8), header, then a compressed cpio archive.
    let header_size = |at: usize| -> Result<usize> {
        if package.get(at..at + 3) != Some(&[0x8e, 0xad, 0xe8]) {
            bail!("no rpm header at {at}");
        }
        Ok(16 + be32(package, at + 8)? * 16 + be32(package, at + 12)?)
    };
    let main = 96 + header_size(96)?.next_multiple_of(8);
    let cpio = unpack(&package[main + header_size(main)?..])?;

    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let head = cpio.get(at..at + 110).context("the archive ends too early")?;
        if !head.starts_with(b"0707") {
            bail!("not a cpio archive");
        }
        let field = |i: usize| -> Result<usize> {
            Ok(usize::from_str_radix(std::str::from_utf8(&head[6 + i * 8..14 + i * 8])?, 16)?)
        };
        let (mode, size, name_size) = (field(1)?, field(6)?, field(11)?);
        let name = cpio.get(at + 110..at + 110 + name_size - 1).context("the archive ends too early")?;
        let name = String::from_utf8_lossy(name).trim_start_matches("./").to_string();
        if name == "TRAILER!!!" {
            return Ok(out);
        }
        let body = (at + 110 + name_size).next_multiple_of(4);
        if mode & 0o170000 == 0o100000 && wanted(&name) {
            out.push((name, cpio.get(body..body + size).context("the archive ends too early")?.to_vec()));
        }
        at = (body + size).next_multiple_of(4);
    }
}

/// One file of an ISO image on a server, without fetching the image.
pub fn iso_file(fetch: &Fetch, url: &str, path: &str) -> Result<Vec<u8>> {
    let le32 = |b: &[u8], at: usize| u64::from(u32::from_le_bytes(b[at..at + 4].try_into().unwrap()));
    let volume = fetch.range(url, 16 * 2048, 2048)?;
    if &volume[1..6] != b"CD001" {
        bail!("{url} is not an ISO image");
    }
    let (mut block, mut size) = (le32(&volume, 156 + 2), le32(&volume, 156 + 10));
    for part in path.split('/') {
        let folder = fetch.range(url, block * 2048, size)?;
        let mut at = 0;
        let mut found = None;
        while at < folder.len() {
            let length = folder[at] as usize;
            if length == 0 {
                at = (at / 2048 + 1) * 2048;
                continue;
            }
            let entry = &folder[at..at + length];
            let short = String::from_utf8_lossy(&entry[33..33 + entry[32] as usize]).to_string();
            // Rock Ridge keeps the long name behind the short one.
            let long = entry
                .windows(5)
                .position(|w| &w[..2] == b"NM" && w[3] == 1)
                .map(|i| String::from_utf8_lossy(&entry[i + 5..i + entry[i + 2] as usize]).to_string());
            if long.unwrap_or(short) == part {
                found = Some((le32(entry, 2), le32(entry, 10)));
            }
            at += length;
        }
        (block, size) = found.with_context(|| format!("{url}: no {part} of {path}"))?;
    }
    fetch.range(url, block * 2048, size)
}
