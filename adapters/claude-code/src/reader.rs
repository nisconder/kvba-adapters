//! Incremental JSONL input for the Claude Code watcher.
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};

#[derive(Default)]
pub struct Position {
    pub offset: u64,
    pub skipping: bool,
}

impl Position {
    /// Only a newline commits a record. An oversized line is consumed in chunks,
    /// with its trailing fragment still ignored if it arrives in a later poll.
    /// Optional batch limits apply after a whole record, preserving the last line.
    pub fn visit(
        &mut self, mut file: File, end: u64, max_line: u64, batch: Option<(usize, u64)>, mut read: impl FnMut(&[u8]),
    ) -> io::Result<()> {
        let start = file.seek(SeekFrom::Start(self.offset))?;
        let mut reader = BufReader::new(file.take(end.saturating_sub(start)));
        let (records, bytes) = batch.unwrap_or((usize::MAX, u64::MAX));
        let mut line = Vec::new();
        for _ in 0..records {
            line.clear();
            let len = (&mut reader).take(max_line).read_until(b'\n', &mut line)? as u64;
            let complete = line.ends_with(b"\n");
            return_if!(!complete && len < max_line, Ok(()));
            self.offset += len;
            when!(complete && !self.skipping => read(&line));
            self.skipping = !complete;
            return_if!(self.offset - start > bytes, Ok(()));
        }
        Ok(())
    }
}
