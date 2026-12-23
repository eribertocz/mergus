//! What the record of an idempotency key keeps of the output of its command (MG-REQ-1313).

use std::io::Write;

/// A writer that writes to `out` at once and keeps a copy of everything it wrote, so that a
/// keyed command still streams its output (MG-REQ-0710.2) and its record holds all of it.
pub(crate) struct Tee<'a> {
    out: &'a mut dyn Write,
    /// Everything written so far, when it keeps a copy.
    pub(crate) copy: Vec<u8>,
    keeps: bool,
}

impl<'a> Tee<'a> {
    /// A writer to `out` that keeps a copy only when `keeps` is true.
    pub(crate) fn new(out: &'a mut dyn Write, keeps: bool) -> Self {
        Self {
            out,
            copy: Vec::new(),
            keeps,
        }
    }
}

impl Write for Tee<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.out.write(bytes)?;
        if self.keeps {
            self.copy
                .extend_from_slice(bytes.get(..written).unwrap_or_default());
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufWriter, Write as _};

    use super::Tee;

    #[test]
    fn mg_req_0710_2_what_is_kept_is_also_shown_at_once() {
        for keeps in [true, false] {
            let mut shown = BufWriter::new(Vec::new());
            let mut tee = Tee::new(&mut shown, keeps);
            tee.write_all(b"line\n").unwrap();
            tee.flush().unwrap();
            assert_eq!(tee.copy, if keeps { &b"line\n"[..] } else { b"" });
            assert_eq!(shown.get_ref(), b"line\n");
        }
    }
}
