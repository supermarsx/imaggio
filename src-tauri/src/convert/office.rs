use office2pdf::{
    config::{ConvertOptions, Format},
    error::ConvertWarning,
};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Cursor, Read as _, Write as _},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipArchive};

const MAX_INPUT: u64 = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_CENTRAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 32 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub struct OfficeConversion {
    pub output: PathBuf,
    pub warnings: Vec<ConvertWarning>,
}

/// Convert DOCX/XLSX/PPTX in-process. Limits are admission checks, not a sandbox.
pub fn convert(input: &Path, options: &ConvertOptions) -> Result<OfficeConversion, String> {
    let ext = input.extension().ok_or("Expected .docx, .xlsx, or .pptx")?;
    let (format, required) = if ext.eq_ignore_ascii_case("docx") {
        (Format::Docx, "word/document.xml")
    } else if ext.eq_ignore_ascii_case("xlsx") {
        (Format::Xlsx, "xl/workbook.xml")
    } else if ext.eq_ignore_ascii_case("pptx") {
        (Format::Pptx, "ppt/presentation.xml")
    } else {
        return Err("Only .docx, .xlsx, and .pptx are supported; no converter fallback".into());
    };

    let output = input.with_extension("pdf");
    match fs::symlink_metadata(&output) {
        Ok(_) => return Err(format!("Output already exists: {}", output.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Cannot inspect output: {e}")),
    }
    let initial = fs::symlink_metadata(input).map_err(|e| format!("Cannot inspect input: {e}"))?;
    if !initial.is_file() || initial.len() > MAX_INPUT {
        return Err("Input must be a regular, non-symlink file no larger than 32 MiB".into());
    }
    let file = File::open(input).map_err(|e| format!("Cannot open input: {e}"))?;
    let opened = file
        .metadata()
        .map_err(|e| format!("Cannot inspect open input: {e}"))?;
    if !opened.is_file() || opened.len() > MAX_INPUT {
        return Err("Open input must be a regular file no larger than 32 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Cannot read input: {e}"))?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("Input exceeded 32 MiB while reading".into());
    }
    preflight(&bytes, required)?;
    let result = office2pdf::convert_bytes(&bytes, format, options)
        .map_err(|e| format!("Office conversion failed: {e}"))?;
    if !result.pdf.starts_with(b"%PDF-") || result.pdf.len() > MAX_OUTPUT {
        return Err("Converter returned invalid PDF data or output exceeded 64 MiB".into());
    }

    let dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let (temp, mut file) =
        TemporaryOutput::create(dir).map_err(|e| format!("Cannot create temporary output: {e}"))?;
    file.write_all(&result.pdf)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Cannot write complete PDF: {e}"))?;
    drop(file);
    // Creating a hard link publishes the complete inode at the final name
    // atomically, never replacing a file created since the precheck.
    fs::hard_link(&temp.0, &output).map_err(|e| {
        format!("Cannot publish PDF without overwriting (requires hard-link support): {e}")
    })?;
    Ok(OfficeConversion {
        output,
        warnings: result.warnings,
    })
}

struct TemporaryOutput(PathBuf);

impl TemporaryOutput {
    fn create(dir: &Path) -> std::io::Result<(Self, File)> {
        for _ in 0..8 {
            let mut random = [0; 16];
            getrandom::fill(&mut random).map_err(|e| {
                std::io::Error::other(format!("Cannot generate a temporary filename: {e}"))
            })?;
            let path = dir.join(format!(
                ".imaggio-office-{:032x}",
                u128::from_ne_bytes(random)
            ));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(file) => return Ok((Self(path), file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "No unique temporary filename",
        ))
    }
}

impl Drop for TemporaryOutput {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Admit only ordinary, single-disk non-ZIP64 packages with bounded central metadata.
fn central_entry_count(bytes: &[u8]) -> Result<usize, String> {
    if bytes.len() < 22 || !bytes.starts_with(b"PK\x03\x04") {
        return Err("Expected an ordinary Office ZIP package".into());
    }
    let u16at = |at| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
    let u32at = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let start = bytes.len().saturating_sub(22 + u16::MAX as usize);
    let at = (start..=bytes.len() - 22)
        .rev()
        .find(|&at| &bytes[at..at + 4] == b"PK\x05\x06" && at + 22 + u16at(at + 20) == bytes.len())
        .ok_or("Office ZIP end record not found")?;
    let count = u16at(at + 10);
    let len = u32at(at + 12);
    let offset = u32at(at + 16);
    if u16at(at + 4) != 0
        || u16at(at + 6) != 0
        || u16at(at + 8) != count
        || count == 0
        || count > MAX_ENTRIES
        || len > MAX_CENTRAL_BYTES
        || len < count * 46
        || offset.checked_add(len) != Some(at)
        || (at >= 20 && &bytes[at - 20..at - 16] == b"PK\x06\x07")
    {
        return Err("Office ZIP central directory is unsupported or exceeds limits".into());
    }
    Ok(count)
}

fn preflight(bytes: &[u8], required: &str) -> Result<(), String> {
    let count = central_entry_count(bytes)?;
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Invalid Office ZIP: {e}"))?;
    if archive.len() != count {
        return Err("Office ZIP has inconsistent entry count or duplicate member names".into());
    }
    let mut names = HashSet::with_capacity(count);
    let mut total = 0u64;
    let mut has_content_types = false;
    let mut has_main = false;
    for i in 0..count {
        let member = archive
            .by_index_raw(i)
            .map_err(|e| format!("Invalid Office ZIP entry: {e}"))?;
        let name = member
            .name()
            .map_err(|e| format!("Invalid ZIP member name: {e}"))?;
        if name.len() > 1024
            || name.contains(['\\', '\0'])
            || name.split('/').any(|p| p == "." || p == "..")
            || member.enclosed_name().is_none()
            || !names.insert(name.to_ascii_lowercase())
            || member.is_symlink()
            || member.flags().is_encrypted()
            || !matches!(
                member.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || member.size() > MAX_ENTRY_BYTES
        {
            return Err(
                "Office ZIP has an unsupported entry, duplicate name, or oversized member".into(),
            );
        }
        total = total
            .checked_add(member.size())
            .ok_or("Office ZIP expansion overflow")?;
        if total > MAX_EXPANDED_BYTES {
            return Err("Office ZIP declares more than 128 MiB of expanded data".into());
        }
        has_content_types |= name == "[Content_Types].xml" && member.is_file();
        has_main |= name == required && member.is_file();
    }
    if !has_content_types || !has_main {
        return Err("Office package is missing parts required by its extension".into());
    }
    Ok(())
}
