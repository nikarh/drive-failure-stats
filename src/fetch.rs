//! Downloading the archives into the cache, once.
//!
//! An archive is downloaded only when it isn't in the cache yet. After a download it is verified: against the
//! SHA-1 Backblaze's storage reports, when it reports one, else by reading every file in it (each has a CRC-32).
//! What was verified is written next to it (`<name>.zip.verified`); a cached archive with a matching record is
//! used without asking the server anything. Downloads are one at a time and resume where they stopped.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tracing::{info, warn};

use crate::archives::Archive;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: {1}")]
    Io(String, io::Error),
    #[error("{0}: {1}")]
    Http(String, String),
    #[error("{0}: SHA-1 {got}, expected {expected}", got = .1, expected = .2)]
    Checksum(String, String, String),
    #[error("{0}: {1}")]
    Zip(String, String),
}

fn io_err(what: impl std::fmt::Display) -> impl FnOnce(io::Error) -> Error {
    move |e| Error::Io(what.to_string(), e)
}

/// What is known of a verified archive.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Verified {
    pub size: u64,
    /// Modification time of the cached file (seconds), to notice it being replaced.
    pub modified: u64,
    /// SHA-1 of the cached file.
    pub sha1: String,
    /// `sha1`: Backblaze reported this SHA-1; `crc32`: it reported none and every file's CRC-32 matched.
    pub checked: String,
    /// Backblaze's id of the file: it changes when the archive is uploaded again.
    pub file_id: Option<String>,
}

pub struct Cache {
    pub dir: PathBuf,
}

impl Cache {
    #[must_use]
    pub fn path(&self, a: Archive) -> PathBuf {
        self.dir.join(a.file_name())
    }

    fn record_path(&self, a: Archive) -> PathBuf {
        self.dir.join(format!("{}.verified", a.file_name()))
    }

    fn part_path(&self, a: Archive) -> PathBuf {
        self.dir.join(format!("{}.part", a.file_name()))
    }

    /// The record of a cached archive, when the file still matches it (size and modification time).
    #[must_use]
    pub fn verified(&self, a: Archive) -> Option<Verified> {
        let record: Verified = serde_json::from_slice(&fs::read(self.record_path(a)).ok()?).ok()?;
        let meta = fs::metadata(self.path(a)).ok()?;
        (meta.len() == record.size && modified(&meta) == record.modified).then_some(record)
    }

    fn write_record(&self, a: Archive, record: &Verified) -> Result<(), Error> {
        let path = self.record_path(a);
        let json = serde_json::to_vec_pretty(record)
            .map_err(|e| Error::Io(path.display().to_string(), e.into()))?;
        fs::write(&path, json).map_err(io_err(path.display()))
    }

    /// Hashes cached archives again and compares with their records.
    pub fn verify(&self, archives: &[Archive]) -> Result<usize, Error> {
        let mut bad = 0;
        for &a in archives {
            let Some(record) = self.verified(a) else {
                continue;
            };
            let sha1 = sha1_of(&self.path(a))?;
            if sha1 == record.sha1 {
                info!(archive = %a, "SHA-1 matches");
            } else {
                warn!(archive = %a, sha1, expected = record.sha1, "SHA-1 differs: removing the record, fetch downloads it again");
                fs::remove_file(self.record_path(a)).map_err(io_err(a))?;
                bad += 1;
            }
        }
        Ok(bad)
    }
}

fn modified(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

pub fn sha1_of(path: &Path) -> Result<String, Error> {
    let mut file =
        BufReader::with_capacity(1 << 20, File::open(path).map_err(io_err(path.display()))?);
    let mut hasher = Sha1::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(io_err(path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(buf.get(..n).unwrap_or_default());
    }
    Ok(hex(&hasher.finalize()))
}

/// Reads every file in a zip, in parallel: the zip reader checks each one's CRC-32 at its end.
pub fn check_zip(path: &Path) -> Result<usize, Error> {
    let what = path.display().to_string();
    let zip_err = |e: zip::result::ZipError| Error::Zip(what.clone(), e.to_string());
    let open = || -> Result<zip::ZipArchive<BufReader<File>>, Error> {
        let file = File::open(path).map_err(io_err(path.display()))?;
        zip::ZipArchive::new(BufReader::new(file)).map_err(zip_err)
    };
    let count = open()?.len();
    (0..count)
        .into_par_iter()
        .try_for_each_init(open, |archive, i| {
            let archive = archive
                .as_mut()
                .map_err(|e| Error::Zip(what.clone(), e.to_string()))?;
            let mut entry = archive.by_index(i).map_err(zip_err)?;
            io::copy(&mut entry, &mut io::sink())
                .map_err(|e| Error::Zip(what.clone(), e.to_string()))?;
            Ok(())
        })?;
    Ok(count)
}

/// What the server says about an archive.
struct Remote {
    size: u64,
    sha1: Option<String>,
    file_id: Option<String>,
}

pub struct Fetcher {
    agent: ureq::Agent,
    pub cache: Cache,
}

pub enum Outcome {
    /// In the cache and verified.
    Ready,
    /// Not on the server.
    Missing,
}

impl Fetcher {
    #[must_use]
    pub fn new(cache: Cache) -> Self {
        // aws-lc-rs: ring, ureq's default, has no post-quantum key exchange.
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .user_agent(concat!("drive-failure-stats/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent, cache }
    }

    fn head(&self, a: Archive) -> Result<Option<Remote>, Error> {
        let url = a.url();
        let resp = self
            .agent
            .head(&url)
            .call()
            .map_err(|e| Error::Http(url.clone(), e.to_string()))?;
        match resp.status().as_u16() {
            200 => {}
            404 => return Ok(None),
            s => return Err(Error::Http(url, format!("HTTP {s}"))),
        }
        let header = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
                .filter(|v| !v.is_empty() && v != "none")
        };
        let size = header("content-length")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| Error::Http(url.clone(), "no Content-Length".into()))?;
        let sha1 = header("x-bz-content-sha1")
            .or_else(|| header("x-bz-info-large_file_sha1"))
            .map(|s| s.trim_start_matches("unverified:").to_ascii_lowercase());
        Ok(Some(Remote {
            size,
            sha1,
            file_id: header("x-bz-file-id"),
        }))
    }

    /// Makes sure an archive is in the cache. `recheck`: ask the server even when it is, and download it again if
    /// it changed there.
    pub fn fetch(&self, a: Archive, recheck: bool) -> Result<Outcome, Error> {
        let cached = self.cache.verified(a);
        if cached.is_some() && !recheck {
            return Ok(Outcome::Ready);
        }
        let Some(remote) = self.head(a)? else {
            return Ok(Outcome::Missing);
        };
        if let Some(record) = &cached {
            let same_id = remote.file_id.is_none() || remote.file_id == record.file_id;
            if record.size == remote.size && same_id {
                info!(archive = %a, "unchanged on the server");
                return Ok(Outcome::Ready);
            }
            warn!(archive = %a, "changed on the server: downloading it again");
        }
        let part = self.cache.part_path(a);
        self.download(a, &part, remote.size)?;
        let sha1 = sha1_of(&part)?;
        let checked = if let Some(expected) = &remote.sha1 {
            if &sha1 != expected {
                fs::remove_file(&part).map_err(io_err(part.display()))?;
                return Err(Error::Checksum(a.to_string(), sha1, expected.clone()));
            }
            "sha1"
        } else {
            info!(archive = %a, "no SHA-1 from the server: checking every file's CRC-32");
            if let Err(e) = check_zip(&part) {
                fs::remove_file(&part).map_err(io_err(part.display()))?;
                return Err(e);
            }
            "crc32"
        };
        let path = self.cache.path(a);
        fs::rename(&part, &path).map_err(io_err(path.display()))?;
        let meta = fs::metadata(&path).map_err(io_err(path.display()))?;
        self.cache.write_record(
            a,
            &Verified {
                size: meta.len(),
                modified: modified(&meta),
                sha1,
                checked: checked.into(),
                file_id: remote.file_id,
            },
        )?;
        info!(archive = %a, checked, "verified");
        Ok(Outcome::Ready)
    }

    /// Downloads into `part`, resuming what is there, retrying a few times.
    fn download(&self, a: Archive, part: &Path, size: u64) -> Result<(), Error> {
        let url = a.url();
        let mut attempt = 0;
        loop {
            attempt += 1;
            let have = fs::metadata(part).map_or(0, |m| m.len());
            if have == size {
                return Ok(());
            }
            if have > size {
                fs::remove_file(part).map_err(io_err(part.display()))?;
                continue;
            }
            match self.download_once(&url, part, have, size) {
                Ok(()) => {}
                Err(e) if attempt < 5 => {
                    warn!(archive = %a, attempt, error = %e, "download interrupted: retrying");
                    std::thread::sleep(Duration::from_secs(5 * attempt));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn download_once(&self, url: &str, part: &Path, have: u64, size: u64) -> Result<(), Error> {
        let mut request = self.agent.get(url);
        if have > 0 {
            request = request.header("Range", format!("bytes={have}-"));
        }
        let resp = request
            .call()
            .map_err(|e| Error::Http(url.to_owned(), e.to_string()))?;
        let append = match resp.status().as_u16() {
            206 if have > 0 => true,
            200 => false,
            s => return Err(Error::Http(url.to_owned(), format!("HTTP {s}"))),
        };
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(part)
            .map_err(io_err(part.display()))?;
        let mut body = resp.into_body().into_reader();
        let mut done = if append { have } else { 0 };
        info!(url, from = done, size, "downloading");
        let started = Instant::now();
        let start = done;
        let mut next_log = done + size / 10;
        let mut buf = vec![0; 1 << 20];
        loop {
            let n = body
                .read(&mut buf)
                .map_err(|e| Error::Http(url.to_owned(), e.to_string()))?;
            if n == 0 {
                break;
            }
            file.write_all(buf.get(..n).unwrap_or_default())
                .map_err(io_err(part.display()))?;
            done += n as u64;
            if done >= next_log {
                let secs = started.elapsed().as_secs_f64().max(0.001);
                #[expect(clippy::cast_precision_loss, reason = "a rate for the log")]
                let mbps = (done - start) as f64 / secs / 1e6;
                info!(
                    url,
                    done,
                    size,
                    "{:.0}% at {mbps:.1} MB/s",
                    percent(done, size)
                );
                next_log = done + size / 10;
            }
        }
        file.flush().map_err(io_err(part.display()))?;
        if done == size {
            Ok(())
        } else {
            Err(Error::Http(
                url.to_owned(),
                format!("ended at {done} of {size} bytes"),
            ))
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "a percentage for the log")]
fn percent(done: u64, size: u64) -> f64 {
    done as f64 * 100.0 / size.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_records() {
        let dir = std::env::temp_dir().join(format!("dfs-fetch-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cache = Cache { dir: dir.clone() };
        let a = Archive {
            year: 2013,
            quarter: 0,
        };
        assert_eq!(cache.verified(a), None);

        // A small zip with one CSV.
        let path = cache.path(a);
        {
            let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
            zip.start_file(
                "2013/2013-04-10.csv",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"date,serial_number,model,capacity_bytes,failure\n")
                .unwrap();
            zip.finish().unwrap();
        }
        assert_eq!(check_zip(&path).unwrap(), 1);
        let sha1 = sha1_of(&path).unwrap();
        assert_eq!(sha1.len(), 40);
        let meta = fs::metadata(&path).unwrap();
        let record = Verified {
            size: meta.len(),
            modified: modified(&meta),
            sha1,
            checked: "crc32".into(),
            file_id: None,
        };
        cache.write_record(a, &record).unwrap();
        assert_eq!(cache.verified(a), Some(record));
        assert_eq!(cache.verify(&[a]).unwrap(), 0);

        // A damaged archive fails its CRC check.
        let mut bytes = fs::read(&path).unwrap();
        let at = bytes.windows(6).position(|w| w == b"serial").unwrap();
        bytes[at] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(check_zip(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(hex(&[0, 0xab]), "00ab");
    }
}
