use chunkfs::bench::MeasureResult;
#[cfg(not(unix))]
use same_file::Handle as FileId;
use std::fs::File;
use std::io;
use std::path::Path;

// Keep only the device and inode on Unix so large fill lists do not exhaust
// file descriptors. Windows requires live handles for stable file identities.
#[cfg(unix)]
#[derive(PartialEq)]
struct FileId(u64, u64);

#[cfg(unix)]
impl FileId {
    fn from_path(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::from_metadata(&std::fs::metadata(path)?))
    }

    fn from_metadata(metadata: &std::fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self(metadata.dev(), metadata.ino())
    }
}

pub(crate) struct ReportInputs<'a> {
    files: Vec<(&'a Path, FileId)>,
    hint: &'static str,
}

impl<'a> ReportInputs<'a> {
    pub(crate) fn new(hint: &'static str) -> Self {
        Self {
            files: Vec::new(),
            hint,
        }
    }

    pub(crate) fn add(&mut self, path: &'a Path) -> io::Result<()> {
        self.files.push((path, FileId::from_path(path)?));
        Ok(())
    }

    fn check_report(&self, report: &Path, file: &File) -> io::Result<()> {
        #[cfg(unix)]
        let report_id = FileId::from_metadata(&file.metadata()?);
        #[cfg(not(unix))]
        let report_id = FileId::from_file(file.try_clone()?)?;
        for (input, input_id) in &self.files {
            if report_id == *input_id {
                let message = format!(
                    "cannot write report '{}' because it points to the input dataset '{}'. {}",
                    report.display(),
                    input.display(),
                    self.hint
                );
                return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
            }
        }
        Ok(())
    }

    // Check existing reports before measuring, without creating any missing files.
    pub(crate) fn check_existing(&self, report: &Path) -> io::Result<()> {
        let file = match File::open(report) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            // Existing reports may be write-only.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                File::options().append(true).open(report)?
            }
            Err(error) => return Err(error),
        };
        self.check_report(report, &file)
    }

    // Paths may change during measurement. Check the actual file before appending or truncating.
    pub(crate) fn open_csv(&self, report: &Path) -> io::Result<File> {
        let file = MeasureResult::open_csv(report)?;
        self.check_report(report, &file)?;
        Ok(file)
    }

    pub(crate) fn open_distribution(&self, report: &Path) -> io::Result<File> {
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(report)?;
        self.check_report(report, &file)?;
        file.set_len(0)?;
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_linked_to_the_dataset_after_the_first_check_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let (report, dataset) = (dir.path().join("report.csv"), dir.path().join("input"));
        std::fs::write(&dataset, "data").unwrap();
        let mut inputs = ReportInputs::new("");
        inputs.add(&dataset).unwrap();

        inputs.open_csv(&report).unwrap();
        std::fs::remove_file(&report).unwrap();
        std::fs::hard_link(&dataset, &report).unwrap();

        let error = inputs.open_csv(&report).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        let error = inputs.open_distribution(&report).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(std::fs::read(&dataset).unwrap(), b"data");
    }
}
