# Local maximum chunking

[CSV results](lmc.csv) · [Bjørner, Blass and Gurevich (2010)](https://doi.org/10.1016/j.jcss.2009.06.004) · [AE and RAM definitions, §§4.2–4.3](https://arxiv.org/abs/2409.06066)

This experiment uses the [LMC implementation](../README.md#local-maximum-chunking-lmc)
and benchmark-local versions of AE and RAM. Their results describe these
references only. Repeat the comparison with the repository implementations
once [AE](https://github.com/rust-codelib/chunkfs/issues/16) and
[RAM](https://github.com/rust-codelib/chunkfs/issues/17) are available.

## Window width and expected spacing

The window width w = 2h+1 counts bytes, including the center.
For independent continuous values each position has probability 1/w of
being the maximum, so unbounded mean spacing μ = w. For independent uniform
bytes the strict peak probability is instead
`p = sum((k/256)^(2h), k=0..255) / 256`. Ties matter even on random input.
As a starting estimate, approximate the terms near 255 by exponentials,
sum the geometric series and set 1/p to the target minus the minimum.
This gives h ≈ 128 ln(1 + (avg − min)/256), rounded to the nearest byte,
with a floor of one. Omitting the window selects this heuristic. Actual
spacing depends on byte frequencies, correlations and size bounds.

## Reproduce

Run from the repository root with the locked dependencies. The example
uses Linux user-mode hardware instruction counters via perf-event. Linux
requires access to those counters. Other platforms leave instr_byte empty.

```sh
cargo build --locked --release --example lmc-compare
taskset -c 2 target/release/examples/lmc-compare /usr/share/dict/linux.words > benchmarks/lmc.csv
taskset -c 2 cargo bench --locked --bench lmc -- --noplot --sample-size 20 --warm-up-time 0.3 --measurement-time 1 --nresamples 10000
```

Measured on Intel(R) Core(TM) i5-1035G1 CPU @ 1.00GHz, rustc 1.91.1 (ed61e7d7e 2025-11-07), Linux x86-64.
The real input is the first 4 MiB of linux.words (SHA-256 of those 4 MiB
`cd22a78eb15c2f4548ee621f8db4dabffb492f5eac7b048d31dd5475e1b876e3`).
SeededGenerator uses seed 42, 4 MiB, 64 KiB blocks, uniform random bytes
or repeating 64-byte motifs with 50% intentional block copies. Incremental
pairs the real prefix with a version from the incremental generator. With
this seed, the single edit deletes 41,943 bytes (1% of the original prefix).
Each version starts at offset zero and has its own final tail. Throughput,
instruction counts and size statistics cover both versions. Deduplication
uses a single set of distinct chunks across the pair. Criterion compares LMC, FastCDC
and RabinCDC on a separate 4 MiB random buffer filled directly by StdRng
with seed 42. The CSV comparison also includes AE and RAM.

RabinCDC and FastCDC use the repository implementations with the same
2/8/32 KiB bounds and target settings as LMC. Rabin's dependency fixes its
cut mask at 14 bits. AE and RAM are benchmark-local byte implementations
with horizon 7936 (8192 minus the approximate wait for a 255) and a 32 KiB
cap. window_bytes records the LMC width, AE/RAM horizon or zero for hash CDC.

CSV MB/s is decimal throughput from the median of 31 warm chunk-only
passes. instr_byte counts retired user instructions across ten additional
passes divided by total bytes scanned. Both reuse the output vector.
Criterion sizes each fresh output vector from a trial pass on the same input.
On Linux the instruction pass reuses the warmed buffer and rejects a run
if the counter ran for zero time or less than the full enabled interval. Dataset generation,
content comparisons, hashing for deduplication and storage are outside the
measured region. Average and population SD include each file tail. max_cuts counts
internal boundaries at the cap within each file. Dedup ratio is total bytes divided by summed
lengths of distinct byte slices, with exact equality checked per dataset.

## Findings

On the dictionary, RAM and AE achieved SDs of 1117 and 1133 bytes at means
near 9 KB. FastCDC averaged 9963 bytes with SD 4818. RAM and AE processed
960 and 862 MB/s versus FastCDC's 1838 MB/s. LMC at w=1025 averaged 8176
bytes with SD 6053 at 729 MB/s. Rabin averaged 16513 bytes, so its higher
absolute SD has a different scale.

On random data, Criterion measured 686 MB/s for LMC at w=825, 434 for
Rabin and 1700 for FastCDC. At w=129 LMC reached 4378 MB/s, but the CSV
mean fell to 2162 bytes, close to the 2048-byte minimum. The shorter scan
per input byte trades for more chunks downstream. At w=8193 every internal
random cut hit the cap. Repeating motifs produced the same cap effect at
every tested width. Zero SD there reflects fixed-size fallback.

On the incremental pair LMC at w=825 achieved 1.972× deduplication versus
1.979× for FastCDC. A single deletion leaves most of the input identical,
so the ratio approaches 2× for many algorithms. LMC at w=257 reached 1.989×
with 2675 chunks compared to 837 for FastCDC. These warm-buffer runs cover
one real source, one seed and unequal achieved means. AE and RAM reduced
size variance on the dictionary at a throughput cost relative to FastCDC.
