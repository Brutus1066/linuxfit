//! Downloads, kept in a folder so that a second run does not ask again.

use std::fs;
use std::io::Read;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

pub struct Fetch {
    folder: PathBuf,
    agent: ureq::Agent,
}

impl Fetch {
    pub fn new(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(&folder)?;
        let agent = ureq::Agent::config_builder()
            .user_agent("linuxfit-maker (https://github.com/Brutus1066/linuxfit)")
            .build()
            .into();
        Ok(Self { folder, agent })
    }

    /// The whole file. With `sha256`, anything else than that file is refused.
    pub fn get(&self, url: &str, sha256: Option<&str>) -> Result<Vec<u8>> {
        let name: String = url
            .trim_start_matches("https://")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' })
            .collect();
        let path = self.folder.join(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(_) => {
                eprintln!("  {url}");
                let mut bytes = Vec::new();
                self.agent
                    .get(url)
                    .call()
                    .with_context(|| url.to_string())?
                    .into_body()
                    .into_reader()
                    .read_to_end(&mut bytes)
                    .with_context(|| url.to_string())?;
                bytes
            }
        };
        if let Some(want) = sha256 {
            let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            if got != want {
                let _ = fs::remove_file(&path);
                bail!("{url}: the checksum is {got}, not {want}");
            }
        }
        if !path.exists() {
            fs::write(&path, &bytes)?;
        }
        Ok(bytes)
    }

    pub fn text(&self, url: &str) -> Result<String> {
        let bytes = self.get(url, None)?;
        let bytes = crate::pack::unpack(&bytes)?;
        String::from_utf8(bytes).with_context(|| url.to_string())
    }

    /// A part of a file that is too large to fetch whole.
    pub fn range(&self, url: &str, from: u64, length: u64) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let answer = self
            .agent
            .get(url)
            .header("Range", format!("bytes={from}-{}", from + length - 1))
            .call()
            .with_context(|| url.to_string())?;
        if answer.status() != 206 {
            bail!("{url}: the server does not send parts of files");
        }
        answer.into_body().into_reader().read_to_end(&mut bytes)?;
        if bytes.len() as u64 != length {
            bail!("{url}: asked for {length} bytes, got {}", bytes.len());
        }
        Ok(bytes)
    }
}
