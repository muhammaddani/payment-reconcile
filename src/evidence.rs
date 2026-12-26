use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{input::Result, payout::PayoutFormat};

const SCHEMA: u32 = 1;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprint {
    bytes: u64,
    sha256: String,
}

impl Fingerprint {
    pub fn of_bytes(bytes: &[u8]) -> Self {
        Self::new(bytes.len() as u64, Sha256::digest(bytes).as_ref())
    }

    pub fn of_file(path: &Path) -> Result<Self> {
        let mut source = HashingIo::new(File::open(path)?);
        io::copy(&mut source, &mut io::sink())?;
        Ok(source.fingerprint())
    }

    fn new(bytes: u64, digest: &[u8]) -> Self {
        let mut sha256 = String::with_capacity(64);
        for byte in digest {
            write!(&mut sha256, "{byte:02x}").expect("writing to String succeeds");
        }
        Self { bytes, sha256 }
    }
}

pub struct HashingIo<T> {
    inner: T,
    bytes: u64,
    digest: Sha256,
}

impl<T> HashingIo<T> {
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            bytes: 0,
            digest: Sha256::new(),
        }
    }

    pub fn fingerprint(self) -> Fingerprint {
        Fingerprint::new(self.bytes, self.digest.finalize().as_ref())
    }
}

impl<T: Read> Read for HashingIo<T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let size = self.inner.read(buffer)?;
        self.digest.update(&buffer[..size]);
        self.bytes += size as u64;
        Ok(size)
    }
}

impl<T: Write> Write for HashingIo<T> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let size = self.inner.write(buffer)?;
        self.digest.update(&buffer[..size]);
        self.bytes += size as u64;
        Ok(size)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    schema_version: u32,
    payout_format: Option<PayoutFormat>,
    source: Fingerprint,
    counterpart: Fingerprint,
    bank_profile: Option<Fingerprint>,
    report: Fingerprint,
    has_issues: bool,
}

impl Evidence {
    pub fn new(
        payout_format: Option<PayoutFormat>,
        source: Fingerprint,
        counterpart: Fingerprint,
        bank_profile: Option<Fingerprint>,
        report: Fingerprint,
        has_issues: bool,
    ) -> Self {
        Self {
            schema_version: SCHEMA,
            payout_format,
            source,
            counterpart,
            bank_profile,
            report,
            has_issues,
        }
    }

    pub fn read(path: &Path) -> Result<Self> {
        let manifest: Self = serde_json::from_reader(io::BufReader::new(File::open(path)?))?;
        if manifest.schema_version != SCHEMA {
            return Err(format!("unsupported evidence schema {}", manifest.schema_version).into());
        }
        Ok(manifest)
    }

    pub fn verify(&self, actual: &Self, saved_report: Option<&Path>) -> Result<()> {
        let checks = [
            (self.payout_format == actual.payout_format, "payout format"),
            (self.source == actual.source, "first input"),
            (self.counterpart == actual.counterpart, "second input"),
            (self.bank_profile == actual.bank_profile, "bank profile"),
            (self.report == actual.report, "regenerated report"),
            (
                self.has_issues == actual.has_issues,
                "reconciliation outcome",
            ),
        ];
        for (matches, label) in checks {
            if !matches {
                return Err(format!("evidence mismatch: {label}").into());
            }
        }
        if let Some(path) = saved_report {
            let received = Fingerprint::of_file(path)
                .map_err(|error| format!("saved report ({}): {error}", path.display()))?;
            if self.report != received {
                return Err("evidence mismatch: saved report".into());
            }
        }
        Ok(())
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let parent = path.parent().ok_or("evidence requires a file path")?;
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let staging = parent.join(format!(
            ".payment-reconcile-{}-{stamp}-{sequence}.pending",
            std::process::id()
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging)?;
        let staging = Staged(staging);
        let result = (|| -> Result<()> {
            serde_json::to_writer_pretty(&mut file, self)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            Ok(())
        })();
        drop(file);
        result?;
        // Publish a fully written file without replacing a previous run's evidence.
        fs::hard_link(&staging.0, path)?;
        Ok(())
    }
}

struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
