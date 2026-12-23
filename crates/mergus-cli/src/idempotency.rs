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
    /// A writer to `out`, with an empty copy.
    pub(crate) fn new(out: &'a mut dyn Write) -> Self {
        Self {
            out,
            copy: Vec::new(),
            keeps: true,
        }
    }

    /// A writer to `out` that keeps a copy only when `keeps` is true.
    pub(crate) fn keeping(out: &'a mut dyn Write, keeps: bool) -> Self {
        Self {
            keeps,
            ..Self::new(out)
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
