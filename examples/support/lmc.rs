use chunkfs::chunkers::{
    ChunkerConfig, FastChunker, LmcChunker, LmcConfig, RabinChunker, SizeParams,
};
use chunkfs::{Chunk, Chunker, KB};

pub const SIZES: SizeParams = SizeParams {
    min: 2 * KB,
    avg: 8 * KB,
    max: 32 * KB,
};
pub const WINDOWS: [usize; 7] = [129, 257, 513, 825, 1025, 2049, 8193];

pub fn cases() -> Vec<(&'static str, usize, Box<dyn Chunker>)> {
    let mut cases: Vec<(&str, usize, Box<dyn Chunker>)> = vec![
        ("rabin", 0, Box::new(RabinChunker::new(SIZES))),
        ("fast", 0, Box::new(FastChunker::new(SIZES))),
        ("ae", 7936, Box::new(Extremum::Ae(7936))),
        ("ram", 7936, Box::new(Extremum::Ram(7936))),
    ];
    let sizes = ChunkerConfig::try_from(SIZES).unwrap();
    for w in WINDOWS {
        cases.push((
            "lmc",
            w,
            Box::new(
                LmcChunker::new(LmcConfig {
                    sizes,
                    window: Some(w),
                })
                .unwrap(),
            ),
        ));
    }
    cases
}

// Byte AE and RAM from https://arxiv.org/abs/2409.06066 sections 4.2–4.3.
#[derive(Debug)]
enum Extremum {
    Ae(usize),
    Ram(usize),
}

impl Extremum {
    fn cut(&self, data: &[u8]) -> usize {
        match *self {
            Self::Ae(h) => {
                let mut peak = 0;
                for i in 1..data.len() {
                    if data[i] > data[peak] {
                        peak = i;
                    } else if i - peak == h {
                        return i + 1;
                    }
                }
            }
            Self::Ram(h) if data.len() > h => {
                let peak = *data[..h].iter().max().unwrap();
                if let Some(i) = data[h..].iter().position(|&b| b >= peak) {
                    return h + i + 1;
                }
            }
            _ => {}
        }
        data.len()
    }
}

impl Chunker for Extremum {
    fn chunk_data(&mut self, data: &[u8], mut chunks: Vec<Chunk>) -> Vec<Chunk> {
        let mut start = 0;
        while start < data.len() {
            let len = self.cut(&data[start..(start + SIZES.max).min(data.len())]);
            chunks.push(Chunk::new(start, len));
            start += len;
        }
        chunks
    }
    fn estimate_chunk_count(&self, data: &[u8]) -> usize {
        data.len().div_ceil(SIZES.avg)
    }
}
