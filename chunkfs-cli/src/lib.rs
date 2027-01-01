pub mod cli;
mod reports;

use chunkfs::bench::{CDCFixture, Dataset};
use chunkfs::hashers::Sha256Hasher;
use chunkfs::{ChunkerRef, Hasher};
use itertools::{iproduct, Itertools};
use reports::ReportInputs;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const DISTRIBUTIONS: &str = "distributions";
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
    let distributions = directory.join(DISTRIBUTIONS);
    inputs.check_existing(&csv)?;
    for (dataset, chunker) in iproduct!(datasets, chunkers) {
        let chunker = format!("{chunker:?}");
        for adjustment in ADJUSTMENTS {
            let path = distribution_path(&distributions, &dataset.name, &chunker, adjustment)?;
            inputs.check_existing(&path)?;
        }
    }

    std::fs::create_dir_all(&distributions)?;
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
            )?;
            let map = fixture.size_distribution(adjustment);
            write_distribution(inputs.open_distribution(&path)?, map)?;
        }

        std::thread::sleep(Duration::from_secs(10));
    }

    Ok(())
}

/// Saves JSON pairs in `distributions/distribution-{dataset}-{chunker}-{id}-{adjustment}.json`.
/// The readable labels are shortened. The ID includes the full dataset name and
/// chunker Debug label, which must distinguish configurations just as in the CSV.
pub fn save_distribution(
    name: &str,
    chunker: &ChunkerRef,
    adjustment: usize,
    map: HashMap<usize, u32>,
) -> io::Result<()> {
    save_distribution_in(
        Path::new(DISTRIBUTIONS),
        name,
        &format!("{chunker:?}"),
        adjustment,
        map,
    )
}

fn filename_label(label: &str) -> String {
    label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .join("-")
        .chars()
        .take(80)
        .collect()
}

fn save_distribution_in(
    directory: &Path,
    name: &str,
    chunker: &str,
    adjustment: usize,
    map: HashMap<usize, u32>,
) -> io::Result<()> {
    let path = distribution_path(directory, name, chunker, adjustment)?;
    std::fs::create_dir_all(directory)?;
    write_distribution(File::create(path)?, map)
}

fn distribution_path(
    directory: &Path,
    name: &str,
    chunker: &str,
    adjustment: usize,
) -> io::Result<PathBuf> {
    // Hash the unmodified pair so even identical filename labels remain distinct.
    let key = serde_json::to_vec(&(name, chunker))?;
    let digest = Sha256Hasher::default().hash(&key);
    let id = digest[..16].iter().format("");
    let filename = format!(
        "distribution-{}-{}-{id:02x}-{adjustment}.json",
        filename_label(name),
        filename_label(chunker),
    );

    Ok(directory.join(filename))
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
        let report =
            distribution_path(&distributions, "first", &format!("{chunker:?}"), 100).unwrap();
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

#[cfg(test)]
mod distribution_tests {
    use super::*;
    use chunkfs::chunkers::FSChunker;

    #[test]
    fn distributions_preserve_both_fixed_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let mut expected = Vec::new();
        for size in [1024, 2048] {
            let chunker: ChunkerRef = FSChunker::new(size).into();
            let map = HashMap::from([(size, 7), (100, 1)]);
            save_distribution_in(
                dir.path(),
                "demo",
                &format!("{chunker:?}"),
                100,
                map.clone(),
            )
            .unwrap();
            expected.push(map);
        }

        let mut saved = Vec::new();
        for entry in dir.path().read_dir().unwrap() {
            let file = File::open(entry.unwrap().path()).unwrap();
            let pairs: Vec<(usize, u32)> = serde_json::from_reader(file).unwrap();
            saved.push(pairs.into_iter().collect::<HashMap<_, _>>());
        }
        assert_eq!(saved.len(), 2);
        for map in expected {
            assert!(saved.contains(&map));
        }
    }

    #[test]
    fn long_or_unsafe_labels_do_not_collide() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = "size, ".repeat(100);
        for name in ["demo/path", "demo:path"] {
            for suffix in ["A", "B"] {
                let label = format!("{prefix}{suffix}");
                save_distribution_in(dir.path(), name, &label, 100, HashMap::new()).unwrap();
            }
        }
        assert_eq!(dir.path().read_dir().unwrap().count(), 4);
    }
}
