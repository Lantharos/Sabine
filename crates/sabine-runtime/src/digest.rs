use aws_lc_rs::digest::{Algorithm, Context, SHA256};
use std::{
    fs::{File, Metadata},
    io::{self, Read},
    path::Path,
    time::UNIX_EPOCH,
};

/// A short identifier for cache directories that every Sabine build computes
/// identically, independent of the Rust toolchain that compiled it.
pub struct Fingerprint(Context);

impl Default for Fingerprint {
    fn default() -> Self {
        Self(Context::new(&SHA256))
    }
}

impl Fingerprint {
    pub fn path(mut self, path: &Path) -> Self {
        self.0.update(path.as_os_str().as_encoded_bytes());
        self.0.update(&[0]);
        self
    }

    pub fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.update(bytes);
        self
    }

    pub fn file(mut self, metadata: &Metadata) -> io::Result<Self> {
        let modified = metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        self.0.update(&metadata.len().to_le_bytes());
        self.0.update(&modified.as_secs().to_le_bytes());
        self.0.update(&modified.subsec_nanos().to_le_bytes());
        Ok(self)
    }

    pub fn finish(self) -> String {
        hex(&self.0.finish().as_ref()[..8])
    }
}

/// `bytes` random bytes from the operating system, as lowercase hexadecimal.
pub fn random_hex(bytes: usize) -> io::Result<String> {
    let mut random = vec![0_u8; bytes];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    Ok(hex(&random))
}

/// Lowercase hexadecimal, as release manifests and CEF's build index write digests.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The hexadecimal digest of everything `reader` yields.
pub(crate) fn digest_reader(
    algorithm: &'static Algorithm,
    mut reader: impl Read,
    mut on_read: impl FnMut(usize),
) -> io::Result<String> {
    let mut digest = Context::new(algorithm);
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(hex(digest.finish().as_ref()));
        }
        digest.update(&buffer[..read]);
        on_read(read);
    }
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    digest_reader(&SHA256, File::open(path)?, |_| {})
}
