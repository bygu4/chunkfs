use std::fmt::{Debug, Formatter};

pub use cdc_chunkers::seq::{Config, OperationMode};
use cdc_chunkers::{seq, SizeParams};

use crate::{Chunk, Chunker};

pub struct SeqChunker {
    mode: OperationMode,
    sizes: SizeParams,
    config: Config,
}

impl SeqChunker {
    pub fn new(mode: OperationMode, sizes: SizeParams, config: Config) -> Self {
        Self {
            mode,
            sizes,
            config,
        }
    }
}

impl Default for SeqChunker {
    fn default() -> Self {
        Self::new(
            OperationMode::Increasing,
            SizeParams::seq_default(),
            Config::default(),
        )
    }
}

impl Debug for SeqChunker {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "SeqCDC, sizes: {:?}, mode: {:?}", self.sizes, self.mode)?;
        if self.config != Config::default() {
            write!(f, ", config: {:?}", self.config)?;
        }
        Ok(())
    }
}

impl Chunker for SeqChunker {
    fn chunk_data(&mut self, data: &[u8], empty: Vec<Chunk>) -> Vec<Chunk> {
        let mut chunks = empty;

        let chunker = seq::Chunker::new(data, self.sizes, self.mode, self.config);
        for chunk in chunker {
            chunks.push(Chunk::new(chunk.pos, chunk.len));
        }

        chunks
    }

    fn estimate_chunk_count(&self, data: &[u8]) -> usize {
        data.len() / self.sizes.avg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_labels_distinguish_seq_configs() {
        let custom = SeqChunker::new(
            OperationMode::Increasing,
            SizeParams::seq_default(),
            Config::new(8, 2, 128),
        );
        assert_ne!(
            format!("{custom:?}"),
            format!("{:?}", SeqChunker::default())
        );
    }
}
