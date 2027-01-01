use chunkfs::bench::MeasureResult;
#[cfg(not(unix))]
use same_file::Handle as FileId;
use std::fs::{File, Metadata};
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

    fn from_metadata(metadata: &Metadata) -> Self {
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

    fn check_report(&self, report: &Path, report_id: FileId) -> io::Result<()> {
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

    // On Unix, use stat because opening a FIFO for reading would wait for a writer.
    pub(crate) fn check_existing(&self, report: &Path) -> io::Result<()> {
        match FileId::from_path(report) {
            Ok(id) => self.check_report(report, id),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            // Windows opens paths for reading, but existing reports can be write-only.
            #[cfg(not(unix))]
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                let file = File::options().append(true).open(report)?;
                self.check_report(report, FileId::from_file(file)?)
            }
            Err(error) => Err(error),
        }
    }

    // Paths may change during measurement. Check the actual file before appending or truncating.
    fn check_open_file(&self, report: &Path, file: &File) -> io::Result<Metadata> {
        let metadata = file.metadata()?;
        #[cfg(unix)]
        let id = FileId::from_metadata(&metadata);
        #[cfg(not(unix))]
        let id = FileId::from_file(file.try_clone()?)?;
        self.check_report(report, id)?;
        Ok(metadata)
    }

    pub(crate) fn open_csv(&self, report: &Path) -> io::Result<File> {
        let file = MeasureResult::open_csv(report)?;
        self.check_open_file(report, &file)?;
        Ok(file)
    }

    pub(crate) fn open_distribution(&self, report: &Path) -> io::Result<File> {
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(report)?;
        if self.check_open_file(report, &file)?.is_file() {
            file.set_len(0)?;
        }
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
