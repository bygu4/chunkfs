#[path = "support/lmc.rs"]
mod lmc;
use chunkfs::bench::generator::{DatasetGenerator, DatasetKind, SeededGenerator, SeededParameters};
use chunkfs::{Chunk, Chunker, MB};
use std::{
    collections::HashSet,
    io::{self, Read},
    time::Instant,
};

fn chunk_files(chunker: &mut dyn Chunker, files: &[&[u8]], outputs: &mut [Vec<Chunk>]) {
    for (&data, buf) in files.iter().zip(outputs) {
        buf.clear();
        *buf = std::hint::black_box(
            chunker.chunk_data(std::hint::black_box(data), std::mem::take(buf)),
        );
    }
}

#[cfg(target_os = "linux")]
fn instructions(mut run: impl FnMut(), bytes: usize) -> io::Result<String> {
    use perf_event::{events::Hardware, Builder};
    let mut counter = Builder::new().kind(Hardware::INSTRUCTIONS).build()?;
    counter.enable()?;
    for _ in 0..10 {
        run();
    }
    counter.disable()?;
    let counts = counter.read_count_and_time()?;
    if counts.time_running == 0 || counts.time_running != counts.time_enabled {
        return Err(io::Error::other(format!(
            "incomplete instruction count: PMU ran for {} of {} ns",
            counts.time_running, counts.time_enabled
        )));
    }
    Ok(format!("{:.5}", counts.count as f64 / (10 * bytes) as f64))
}

#[cfg(not(target_os = "linux"))]
fn instructions(_: impl FnMut(), _: usize) -> io::Result<String> {
    Ok(String::new())
}

fn compare(dataset: &str, files: &[&[u8]]) -> io::Result<()> {
    let bytes: usize = files.iter().map(|file| file.len()).sum();
    for (name, w, mut chunker) in lmc::cases() {
        let mut outputs = vec![vec![]; files.len()];
        chunk_files(&mut *chunker, files, &mut outputs);
        let count: usize = outputs.iter().map(Vec::len).sum();
        let mean = bytes as f64 / count as f64;
        let mut unique = HashSet::new();
        let mut variance = 0.;
        let mut capped = 0;
        for (&data, chunks) in files.iter().zip(&outputs) {
            let mut offset = 0;
            for chunk in chunks {
                assert_eq!(chunk.range().start, offset);
                offset += chunk.length();
                unique.insert(&data[chunk.range()]);
                variance += (chunk.length() as f64 - mean).powi(2);
                if chunk.length() == lmc::SIZES.max && offset < data.len() {
                    capped += 1;
                }
            }
            assert_eq!(offset, data.len());
        }
        let stored: usize = unique.iter().map(|slice| slice.len()).sum();
        let sd = (variance / count as f64).sqrt();
        let ratio = bytes as f64 / stored as f64;
        let mut run = || chunk_files(&mut *chunker, files, &mut outputs);
        let mut times = [0.; 31];
        for t in &mut times {
            let start = Instant::now();
            run();
            *t = start.elapsed().as_secs_f64();
        }
        times.sort_by(f64::total_cmp);
        let speed = bytes as f64 / times[15] / 1e6;
        let ipb = instructions(run, bytes)?;
        println!(
            "{dataset},{name},{w},{bytes},{count},{capped},{speed:.2},{ipb},{mean:.2},{sd:.2},{ratio:.5}",
        );
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let source = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("provide a real file >= 4 MiB"),
    );
    let dir = tempfile::tempdir()?;
    let mut base = vec![0; 4 * MB];
    std::fs::File::open(&source)?.read_exact(&mut base)?;
    println!("dataset,chunker,window_bytes,bytes,chunks,max_cuts,MB_s,instr_byte,avg_bytes,sd_bytes,dedup_ratio");
    for (name, kind) in [
        ("random", DatasetKind::Random),
        ("repetitive", DatasetKind::Repetitive),
        (
            "incremental",
            DatasetKind::Incremental {
                source,
                edit_percentage: 1,
            },
        ),
    ] {
        let mut params = SeededParameters::new(dir.path().join(name), base.len(), kind);
        params.block_size = 64 * chunkfs::KB;
        if name == "repetitive" {
            params.dedup_percentage = 50;
        }
        SeededGenerator::new(42).generate(params.clone())?;
        let data = std::fs::read(&params.path)?;
        if name == "incremental" {
            compare(name, &[&base, &data])?;
        } else {
            compare(name, &[&data])?;
        }
    }
    compare("real", &[&base])
}

#[cfg(test)]
mod tests {
    use super::*;
    use chunkfs::chunkers::LmcChunker;

    #[test]
    fn identical_files_keep_independent_tails() {
        let data = vec![0; lmc::SIZES.max + 1];
        let mut outputs = vec![vec![], vec![]];
        chunk_files(&mut LmcChunker::default(), &[&data, &data], &mut outputs);
        assert_eq!(outputs[0], outputs[1]);
        assert_eq!(
            outputs[0],
            [Chunk::new(0, lmc::SIZES.max), Chunk::new(lmc::SIZES.max, 1)]
        );
    }
}
