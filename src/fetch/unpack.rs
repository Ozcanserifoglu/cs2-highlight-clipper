//! Unpacking demos. Valve serves `.dem.bz2`, FACEIT `.dem.gz` or `.dem.zst`.
//! We go by the first bytes, not the file name.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};

/// Every CS2 demo starts with these bytes.
pub const DEMO_MAGIC: &[u8; 8] = b"PBDEMS2\0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    Plain,
    Gzip,
    Bzip2,
    Zstd,
}

pub fn detect(head: &[u8]) -> Packing {
    if head.starts_with(&[0x1f, 0x8b]) {
        Packing::Gzip
    } else if head.starts_with(b"BZh") {
        Packing::Bzip2
    } else if head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Packing::Zstd
    } else {
        Packing::Plain
    }
}

/// Unpack `input` into `out`. Returns the packing found and the bytes written.
/// Fails when the result is not a CS2 demo (an error page, say).
pub fn unpack(input: impl Read, out: &mut impl Write) -> Result<(Packing, u64)> {
    let mut input = BufReader::with_capacity(256 * 1024, input);
    let packing = detect(input.fill_buf()?);
    let mut checked = CheckDemo::new(out);
    match packing {
        Packing::Plain => {
            std::io::copy(&mut input, &mut checked)?;
        }
        Packing::Gzip => {
            let mut d = flate2::bufread::MultiGzDecoder::new(input);
            std::io::copy(&mut d, &mut checked).context("gzip data is broken")?;
        }
        Packing::Bzip2 => {
            let mut d = bzip2::bufread::MultiBzDecoder::new(input);
            std::io::copy(&mut d, &mut checked).context("bzip2 data is broken")?;
        }
        Packing::Zstd => {
            // A .zst file can hold several frames back to back.
            loop {
                if input.fill_buf()?.is_empty() {
                    break;
                }
                let mut d = ruzstd::decoding::StreamingDecoder::new(&mut input)
                    .map_err(|e| anyhow::anyhow!("zstd data is broken: {e}"))?;
                std::io::copy(&mut d, &mut checked).context("zstd data is broken")?;
            }
        }
    }
    let n = checked.finish()?;
    Ok((packing, n))
}

/// Unpack the file at `src` into `dest`, through a temp file so a failed
/// unpack never leaves a broken demo behind.
pub fn unpack_file(src: &Path, dest: &Path) -> Result<(Packing, u64)> {
    let f = std::fs::File::open(src).with_context(|| format!("opening {}", src.display()))?;
    unpack_reader_to_file(f, dest).with_context(|| format!("unpacking {}", src.display()))
}

/// Unpack a stream (a download, say) straight into `dest`.
pub fn unpack_reader_to_file(input: impl Read, dest: &Path) -> Result<(Packing, u64)> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let tmp = dest.with_extension("part");
    let result = (|| {
        let mut f = std::io::BufWriter::new(
            std::fs::File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?,
        );
        let r = unpack(input, &mut f)?;
        f.flush()?;
        Ok(r)
    })();
    match result {
        Ok(r) => {
            std::fs::rename(&tmp, dest).with_context(|| format!("writing {}", dest.display()))?;
            Ok(r)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Writer that checks the first bytes are a CS2 demo header.
struct CheckDemo<'a, W: Write> {
    inner: &'a mut W,
    head: Vec<u8>,
    written: u64,
}

impl<'a, W: Write> CheckDemo<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        CheckDemo {
            inner,
            head: Vec::with_capacity(8),
            written: 0,
        }
    }

    fn finish(self) -> Result<u64> {
        if self.head.as_slice() != DEMO_MAGIC {
            bail!("this is not a CS2 demo (it does not start with PBDEMS2)");
        }
        Ok(self.written)
    }
}

impl<W: Write> Write for CheckDemo<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.head.len() < 8 {
            let take = (8 - self.head.len()).min(buf.len());
            self.head.extend_from_slice(&buf[..take]);
            if !DEMO_MAGIC.starts_with(&self.head) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "this is not a CS2 demo (it does not start with PBDEMS2)",
                ));
            }
        }
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use super::*;

    pub fn fake_demo() -> Vec<u8> {
        let mut d = DEMO_MAGIC.to_vec();
        d.extend((0..50_000u32).map(|i| (i * 7 % 251) as u8));
        d
    }

    pub fn gz(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    pub fn bz2(data: &[u8]) -> Vec<u8> {
        let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    pub fn zst(data: &[u8]) -> Vec<u8> {
        ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
    }

    fn roundtrip(packed: &[u8], want: Packing) {
        let mut out = Vec::new();
        let (p, n) = unpack(packed, &mut out).unwrap();
        assert_eq!(p, want);
        assert_eq!(out, fake_demo());
        assert_eq!(n as usize, out.len());
    }

    #[test]
    fn unpacks_every_format() {
        let d = fake_demo();
        roundtrip(&d, Packing::Plain);
        roundtrip(&gz(&d), Packing::Gzip);
        roundtrip(&bz2(&d), Packing::Bzip2);
        roundtrip(&zst(&d), Packing::Zstd);
    }

    #[test]
    fn unpacks_multi_frame_zstd() {
        let d = fake_demo();
        let (a, b) = d.split_at(20_000);
        let mut packed = zst(a);
        packed.extend(zst(b));
        roundtrip(&packed, Packing::Zstd);
    }

    #[test]
    fn rejects_files_that_are_not_demos() {
        let html = b"<html><body>404 Not Found</body></html>";
        assert!(unpack(&html[..], &mut Vec::new()).is_err());
        assert!(unpack(&gz(html)[..], &mut Vec::new()).is_err());
        assert!(unpack(&b""[..], &mut Vec::new()).is_err());
        // Cut off in the middle.
        let packed = bz2(&fake_demo());
        assert!(unpack(&packed[..packed.len() / 2], &mut Vec::new()).is_err());
    }

    #[test]
    fn file_unpack_leaves_nothing_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("x.dem.gz");
        std::fs::write(&src, gz(b"not a demo at all")).unwrap();
        let dest = dir.path().join("out/x.dem");
        assert!(unpack_file(&src, &dest).is_err());
        assert!(!dest.exists());
        assert!(!dest.with_extension("part").exists());

        std::fs::write(&src, gz(&fake_demo())).unwrap();
        unpack_file(&src, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), fake_demo());
    }
}
