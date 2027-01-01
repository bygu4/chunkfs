pub mod cli;
mod reports;

use chunkfs::bench::{CDCFixture, Dataset};
use chunkfs::hashers::Sha256Hasher;
use chunkfs::ChunkerRef;
use itertools::iproduct;
use reports::ReportInputs;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const ADJUSTMENTS: [usize; 3] = [100, 500, 1000];

/// Appends to measurements.csv and writes JSON reports in distributions/.
/// Rejects reports that point to any dataset in the batch.
pub fn measure_datasets(datasets: &[Dataset], chunkers: &[ChunkerRef]) -> io::Result<()> {
    measure_datasets_in(Path::new(""), datasets, chunkers)
}

fn measure_datasets_in(
    directory: &Path,
    datasets: &[Dataset],
    chunkers: &[ChunkerRef],
) -> io::Result<()> {
    if datasets.is_empty() || chunkers.is_empty() {
        return Ok(());
    }

    let mut inputs = ReportInputs::new("Run the measurements from a different directory.");
    for dataset in datasets {
        inputs.add(Path::new(&dataset.path))?;
    }
    let csv = directory.join("measurements.csv");
    let distributions = directory.join("distributions");
    inputs.check_existing(&csv)?;
    for (dataset, chunker) in iproduct!(datasets, chunkers) {
        let chunker = format!("{chunker:?}");
        for adjustment in ADJUSTMENTS {
            let path = distribution_path(&distributions, &dataset.name, &chunker, adjustment);
            inputs.check_existing(&path)?;
        }
    }

    let mut fixture = CDCFixture::new(HashMap::default(), Sha256Hasher::default());

    for (dataset, chunker) in iproduct!(datasets, chunkers) {
        fixture.fs.clear_database()?;

        println!("{chunker:?}, {}", dataset.name);

        let measurement = fixture.measure(dataset, chunker.clone())?;
        measurement.append_to_csv(inputs.open_csv(&csv)?)?;

        for adjustment in ADJUSTMENTS {
            let path = distribution_path(
                &distributions,
                &measurement.name,
                &measurement.chunker,
                adjustment,
            );
            let map = fixture.size_distribution(adjustment);
            write_distribution(inputs.open_distribution(&path)?, map)?;
        }

        std::thread::sleep(Duration::from_secs(10));
    }

    Ok(())
}

pub fn save_distribution(
    name: &str,
    chunker: &ChunkerRef,
    adjustment: usize,
    map: HashMap<usize, u32>,
) -> io::Result<()> {
    let path = distribution_path(
        Path::new("distributions"),
        name,
        &format!("{chunker:?}"),
        adjustment,
    );
    write_distribution(File::create(path)?, map)
}

fn distribution_path(directory: &Path, name: &str, chunker: &str, adjustment: usize) -> PathBuf {
    let chunker_name = chunker.split(',').next().unwrap();
    directory.join(format!(
        "distribution-{name}-{chunker_name}-{adjustment}.json"
    ))
}

fn write_distribution(file: File, map: HashMap<usize, u32>) -> io::Result<()> {
    let mut writer = BufWriter::new(file);
    serde_json::to_writer(&mut writer, &map.into_iter().collect::<Vec<_>>())?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chunkfs::chunkers::FSChunker;
    use std::fs;

    fn dataset(dir: &Path, name: &str) -> Dataset {
        let path = dir.join(name);
        fs::write(&path, [7; 4096]).unwrap();
        Dataset::new(path.to_str().unwrap(), name).unwrap()
    }

    #[test]
    fn empty_batch_does_not_access_files() {
        let dir = tempfile::tempdir().unwrap();
        let dataset = dataset(dir.path(), "input");
        fs::remove_file(&dataset.path).unwrap();
        measure_datasets_in(dir.path(), &[dataset], &[]).unwrap();

        // Even a directory at the CSV path should be ignored.
        fs::create_dir(dir.path().join("measurements.csv")).unwrap();
        measure_datasets_in(dir.path(), &[], &[FSChunker::default().into()]).unwrap();
    }

    #[test]
    fn measurements_csv_cannot_be_a_dataset() {
        let dir = tempfile::tempdir().unwrap();
        let dataset = dataset(dir.path(), "measurements.csv");
        let chunker = FSChunker::default().into();
        let error = measure_datasets_in(dir.path(), &[dataset], &[chunker]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("measurements.csv"));
        assert!(!error.to_string().contains("--report-path"));
        assert_eq!(
            fs::read(dir.path().join("measurements.csv")).unwrap(),
            [7; 4096]
        );
    }

    #[test]
    fn first_distribution_cannot_overwrite_a_later_dataset() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let datasets = [dataset(dir, "first"), dataset(dir, "second")];
        let chunker = FSChunker::default().into();
        let distributions = dir.join("distributions");
        fs::create_dir(&distributions).unwrap();
        let report = distributions.join("distribution-first-Fixed size chunking-100.json");
        let check_conflict = || {
            let error =
                measure_datasets_in(dir, &datasets, std::slice::from_ref(&chunker)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            let message = error.to_string();
            assert!(message.contains(report.to_str().unwrap()), "{message}");
            assert!(message.contains(&datasets[1].path), "{message}");
            assert!(!dir.join("measurements.csv").exists());
            for dataset in &datasets {
                assert_eq!(fs::read(&dataset.path).unwrap(), [7; 4096]);
            }
        };

        fs::hard_link(&datasets[1].path, &report).unwrap();
        check_conflict();
        #[cfg(unix)]
        {
            fs::remove_file(&report).unwrap();
            std::os::unix::fs::symlink(&datasets[1].path, &report).unwrap();
            check_conflict();
        }
    }
}
