use std::io::{self, Read};

// Anche con una pipe del provider, dove metadata().len() non è significativo.
pub fn read_limited(input: impl Read, max: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

// Alcuni provider rendono visibile il documento solo alla chiusura del flusso.
pub fn write_verified<R: Read>(
    mut output: impl io::Write,
    raw: &[u8],
    reopen: impl FnOnce() -> io::Result<R>,
) -> io::Result<()> {
    output.write_all(raw)?;
    output.flush()?;
    drop(output);
    verify(reopen()?, raw)
}

fn verify(mut input: impl Read, expected: &[u8]) -> io::Result<()> {
    let mut buffer = [0; 8192];
    for chunk in expected.chunks(buffer.len()) {
        let part = &mut buffer[..chunk.len()];
        input.read_exact(part)?;
        if part != chunk {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if input.read(&mut buffer[..1])? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_document_limits_unknown_size_streams() {
        assert_eq!(read_limited(&b"abcd"[..], 4).unwrap(), b"abcd");
        assert!(read_limited(&b"abcde"[..], 4).is_err());
        assert!(read_limited(&b""[..], 4).is_err());
    }

    #[test]
    fn external_document_must_match_after_reopen() {
        assert!(verify(&b"abcd"[..], b"abcd").is_ok());
        for bad in ["abc", "abce", "abcde", ""] {
            assert!(verify(bad.as_bytes(), b"abcd").is_err());
        }
    }

    #[test]
    fn external_document_reopens_only_after_successful_write() {
        let file = std::env::temp_dir().join(format!("duckterm-document-{}", std::process::id()));
        let raw = vec![0xa5; 8193];
        let out = std::fs::File::create_new(&file).unwrap();
        write_verified(out, &raw, || std::fs::File::open(&file)).unwrap();
        let read_only = std::fs::File::open(&file).unwrap();
        assert!(
            write_verified(read_only, &raw, || -> io::Result<&[u8]> {
                panic!("write failed")
            })
            .is_err()
        );
        std::fs::remove_file(file).unwrap();
        assert!(write_verified(io::sink(), &raw, || Ok(&raw[..30])).is_err());
    }
}
