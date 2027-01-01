mod common;

use common::workdir;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn measure_command(dir: &Path, dataset: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_chunkfscli"));
    command
        .args(["--database", "hashmap", "--hasher", "sha256"])
        .args([
            "--chunker",
            "fixed-size",
            "--min",
            "1",
            "--avg",
            "1",
            "--max",
            "1",
        ])
        .arg("--report-path")
        .arg(dir.join("report"))
        .args(["measure", "--dataset-path"])
        .arg(dataset)
        .args(["--dataset-name", "example", "--count", "3"]);
    command
}

fn measure(dir: &Path, dataset: &Path, fills: &[&Path]) -> Output {
    let mut command = measure_command(dir, dataset);
    for fill in fills {
        command.arg("--fill-paths").arg(fill);
    }
    command.output().unwrap()
}

fn assert_conflict(output: Output, report: &Path, input: &Path) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    for path in [report, input] {
        assert!(stderr.contains(path.to_str().unwrap()), "{stderr}");
    }
}

#[test]
fn neither_report_can_overwrite_the_dataset() {
    for name in ["report.csv", "distribution.0.json"] {
        let dir = workdir();
        let report = dir.path().join("report");
        let dataset = report.join(name);
        fs::rename(dir.path().join("input"), &dataset).unwrap();
        let before = fs::read(&dataset).unwrap();
        assert_conflict(measure(dir.path(), &dataset, &[]), &dataset, &dataset);
        assert!(fs::read(&dataset).unwrap() == before);
        assert_eq!(fs::read_dir(report).unwrap().count(), 1);
    }
}

#[test]
fn a_late_distribution_linked_to_a_fill_file_leaves_all_reports_untouched() {
    let dir = workdir();
    let dir = dir.path();
    let report = dir.join("report");
    let dataset = dir.join("input");
    let fill = dir.join("fill");
    let last = report.join("distribution.2.json");
    fs::write(&fill, "fill data").unwrap();
    fs::hard_link(&fill, &last).unwrap();
    fs::write(report.join("report.csv"), "previous").unwrap();
    fs::write(report.join("distribution.0.json"), "old").unwrap();
    assert_conflict(measure(dir, &dataset, &[&dataset, &fill]), &last, &fill);
    assert_eq!(fs::read(fill).unwrap(), b"fill data");
    assert_eq!(fs::read(report.join("report.csv")).unwrap(), b"previous");
    assert_eq!(
        fs::read(report.join("distribution.0.json")).unwrap(),
        b"old"
    );
    assert!(!report.join("distribution.1.json").exists());
}

#[cfg(unix)]
#[test]
fn a_csv_symlink_to_the_dataset_is_rejected() {
    let dir = workdir();
    let dataset = dir.path().join("input");
    let report = dir.path().join("report/report.csv");
    std::os::unix::fs::symlink(&dataset, &report).unwrap();
    let before = fs::read(&dataset).unwrap();
    assert_conflict(measure(dir.path(), &dataset, &[]), &report, &dataset);
    assert!(fs::read(dataset).unwrap() == before);
}

#[test]
fn measure_appends_rows_and_replaces_only_the_requested_distributions() {
    let dir = workdir();
    let dataset = dir.path().join("input");
    let report = dir.path().join("report");
    fs::hard_link(&dataset, report.join("distribution.3.json")).unwrap();
    for _ in 0..2 {
        fs::write(report.join("distribution.0.json"), [0; 4096]).unwrap();
        let output = measure(dir.path(), &dataset, &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for index in 0..3 {
            let data = fs::read(report.join(format!("distribution.{index}.json"))).unwrap();
            let pairs: Vec<(usize, u32)> = serde_json::from_slice(&data).unwrap();
            assert!(!pairs.is_empty());
        }
    }
    let csv = fs::read_to_string(report.join("report.csv")).unwrap();
    assert_eq!(csv.lines().count(), 7);
}

#[cfg(target_os = "linux")]
#[test]
fn measure_accepts_more_fill_paths_than_open_files() {
    let dir = workdir();
    let dir = dir.path();
    let mut measure = measure_command(dir, &dir.join("input"));
    for i in 0..80 {
        let fill = dir.join(format!("fill-{i}"));
        fs::write(&fill, format!("chunk {i}")).unwrap();
        measure.arg("--fill-paths").arg(fill);
    }

    // Limit only the child process so other tests can run in parallel.
    let output = Command::new("sh")
        .args(["-c", r#"ulimit -n 64 && exec "$@""#, "sh"])
        .arg(measure.get_program())
        .args(measure.get_args())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(dir.join("report/distribution.2.json").is_file());
}

#[cfg(unix)]
#[test]
fn distributions_can_be_redirected_to_dev_null() {
    let dir = workdir();
    let report = dir.path().join("report");
    std::os::unix::fs::symlink("/dev/null", report.join("distribution.0.json")).unwrap();
    let output = measure(dir.path(), &dir.path().join("input"), &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(report.join("distribution.2.json").is_file());
}

#[cfg(target_os = "linux")]
#[test]
fn checking_a_fifo_does_not_wait_for_a_writer() {
    let dir = workdir();
    let dataset = dir.path().join("input");
    let report = dir.path().join("report");
    let fifo = report.join("distribution.0.json");
    assert!(Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap()
        .success());

    // A later conflict must be detected before opening the FIFO for I/O.
    let conflict = report.join("distribution.1.json");
    fs::hard_link(&dataset, &conflict).unwrap();
    let measure = measure_command(dir.path(), &dataset);
    let output = Command::new("timeout")
        .arg("5")
        .arg(measure.get_program())
        .args(measure.get_args())
        .output()
        .unwrap();
    assert_conflict(output, &conflict, &dataset);
    assert!(!report.join("report.csv").exists());
}
