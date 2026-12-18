pub mod image;
mod office;
pub mod pdf_extract;
pub mod pdf_gs;
pub mod pdf_images;
pub mod pdf_meta;
pub mod pdf_pdfa;
pub mod pdf_split;
pub mod pdf_svg;
pub mod pdf_text;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertRequest {
    pub input_path: String,
    pub conversion_type: String,
    #[serde(default)]
    pub input_file: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertResponse {
    pub output_paths: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn suffix_path(input: &Path, suffix: &str, new_ext: Option<&str>) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let mut file_name = format!("{stem}{suffix}");
    let extension = new_ext
        .or_else(|| input.extension().and_then(|e| e.to_str()))
        .unwrap_or("");
    if !extension.is_empty() {
        file_name.push('.');
        file_name.push_str(extension);
    }
    parent.join(file_name)
}

pub fn dispatch(req: ConvertRequest) -> Result<ConvertResponse, String> {
    let input = PathBuf::from(&req.input_path);
    if !input.exists() {
        return Err("Input path does not exist".to_string());
    }

    let mut warnings = Vec::new();
    let output_paths = match req.conversion_type.as_str() {
        // Image operations
        "grayscalepic" => image::convert_grayscale(&input)?,
        "image2pdf" => image::image_to_pdf(&input)?,

        // PDF text extraction
        "pdf2txt" => pdf_text::extract_text(&input)?,

        // PDF metadata
        "pdfmetaremove" => pdf_meta::remove_metadata(&input)?,
        "pdfmetaclone" => {
            let source = req
                .input_file
                .ok_or_else(|| "inputFile is required for pdfmetaclone".to_string())?;
            pdf_meta::clone_metadata(Path::new(&source), &input)?
        }

        // PDF split/join
        "pdf2split" => pdf_split::split_pages(&input)?,
        "pdf2join" => pdf_split::join_pdfs(&input)?,

        // PDF to raster images (native)
        "pdf2jpeglow" => pdf_images::to_images(&input, "jpeg", 250)?,
        "pdf2jpegmedium" => pdf_images::to_images(&input, "jpeg", 500)?,
        "pdf2jpeghigh" => pdf_images::to_images(&input, "jpeg", 1000)?,
        "pdf2pnglow" => pdf_images::to_images(&input, "png", 250)?,
        "pdf2pngmedium" => pdf_images::to_images(&input, "png", 500)?,
        "pdf2pnghigh" => pdf_images::to_images(&input, "png", 1000)?,
        "pdf2tifflow" => pdf_images::to_images(&input, "tiff", 250)?,
        "pdf2tiffmedium" => pdf_images::to_images(&input, "tiff", 500)?,
        "pdf2tiffhigh" => pdf_images::to_images(&input, "tiff", 1000)?,
        "pdf2ppmlow" => pdf_images::to_images(&input, "ppm", 250)?,
        "pdf2ppmmedium" => pdf_images::to_images(&input, "ppm", 500)?,
        "pdf2ppmhigh" => pdf_images::to_images(&input, "ppm", 1000)?,

        // PDF to SVG (native)
        "pdf2svg" => pdf_svg::to_svg(&input)?,

        // PDF extract embedded images/attachments (native)
        "pdf2extract" => pdf_extract::extract_images(&input)?,
        "pdf2detach" => pdf_extract::detach_files(&input)?,

        // PDF compression (native)
        "pdf2pdflow" => pdf_gs::compress(&input, "screen")?,
        "pdf2pdfmedium" => pdf_gs::compress(&input, "ebook")?,
        "pdf2pdfhigh" => pdf_gs::compress(&input, "printer")?,

        // PDF/A profile drafts (native, not conformance-validated)
        "pdf2pdfa" | "pdf2pdfa2b" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A2b, None)?,
        "pdf2pdfa1b" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A1b, None)?,
        "pdf2pdfa1a" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A1a, None)?,
        "pdf2pdfa2a" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A2a, None)?,
        "pdf2pdfa2u" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A2u, None)?,
        "pdf2pdfa3" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A3, None)?,
        "pdf2pdfa4" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A4, None)?,
        "pdf2pdfa4f" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A4f, None)?,
        "pdf2pdfa4e" => pdf_pdfa::to_pdfa(&input, pdf_pdfa::PdfaLevel::A4e, None)?,

        // PDF/X profile drafts (native, not conformance-validated)
        "pdf2pdfx1a" => pdf_pdfa::to_pdfx(&input, pdf_pdfa::PdfxLevel::X1a)?,
        "pdf2pdfx3" => pdf_pdfa::to_pdfx(&input, pdf_pdfa::PdfxLevel::X3)?,
        "pdf2pdfx4" => pdf_pdfa::to_pdfx(&input, pdf_pdfa::PdfxLevel::X4)?,

        // PDF stamping (native)
        "pdfstamp1" => {
            let stamp = req
                .input_file
                .ok_or_else(|| "inputFile (stamp PDF) is required for pdfstamp1".to_string())?;
            pdf_gs::stamp(&input, Path::new(&stamp))?
        }

        // Office Open XML to PDF, with no external conversion fallback.
        "doc2pdf" => {
            let result = office::convert(&input, &office2pdf::config::ConvertOptions::default())?;
            let warning_count = result.warnings.len();
            warnings = result
                .warnings
                .iter()
                .take(10)
                .map(ToString::to_string)
                .collect();
            if warning_count > warnings.len() {
                warnings.push(format!(
                    "{} more conversion warnings",
                    warning_count - warnings.len()
                ));
            }
            vec![result.output.to_string_lossy().into_owned()]
        }

        other => {
            return Err(format!("Conversion type '{other}' is not supported."));
        }
    };

    if req.conversion_type.starts_with("pdf2pdfa") || req.conversion_type.starts_with("pdf2pdfx") {
        warnings.push(
            "Profile draft only. Imaggio does not validate PDF/A or PDF/X conformance. Validate with a dedicated tool before archival or print use."
                .to_string(),
        );
    }

    Ok(ConvertResponse {
        output_paths,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_drafts_report_validation_limits_and_never_overwrite() {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("source.pdf");
        let fixture = include_bytes!("../../tests/fixtures/pdf-raster/a4.pdf");
        std::fs::write(&input, fixture).unwrap();
        for kind in ["pdf2pdfa2b", "pdf2pdfx4"] {
            let request = || ConvertRequest {
                input_path: input.to_string_lossy().into_owned(),
                conversion_type: kind.to_string(),
                input_file: None,
            };
            let first = dispatch(request()).unwrap();
            assert!(first.warnings.iter().any(|w| w.contains("does not validate")));
            assert_eq!(first.output_paths.len(), 1);
            let output = Path::new(&first.output_paths[0]);
            assert_eq!(lopdf::Document::load(output).unwrap().get_pages().len(), 1);
            let before = std::fs::read(output).unwrap();
            assert!(dispatch(request()).unwrap_err().contains("already exists"));
            assert_eq!(std::fs::read(output).unwrap(), before);
            assert_eq!(std::fs::read(&input).unwrap(), fixture);
        }
    }



    #[test]
    fn native_office_dispatch_writes_pdfs_without_clobbering() {
        let docs: [(&str, &[u8], u32); 3] = [
            (
                "document.docx",
                include_bytes!("../../tests/fixtures/office/document.docx"),
                2,
            ),
            (
                "book.xlsx",
                include_bytes!("../../tests/fixtures/office/book.xlsx"),
                1,
            ),
            (
                "deck.pptx",
                include_bytes!("../../tests/fixtures/office/deck.pptx"),
                2,
            ),
        ];
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes, pages) in docs {
            let input = dir.path().join(name);
            std::fs::write(&input, bytes).unwrap();
            let request = || ConvertRequest {
                input_path: input.to_str().unwrap().to_owned(),
                conversion_type: "doc2pdf".into(),
                input_file: None,
            };
            let output = input.with_extension("pdf");
            let result = dispatch(request()).unwrap();
            assert_eq!(result.output_paths, [output.to_string_lossy().to_string()]);
            assert_eq!(
                lopdf::Document::load(&output).unwrap().get_pages().len(),
                pages as usize
            );
            let pdf = std::fs::read(&output).unwrap();
            assert!(dispatch(request()).unwrap_err().contains("already exists"));
            assert_eq!(std::fs::read(&output).unwrap(), pdf);
            assert_eq!(std::fs::read(&input).unwrap(), bytes);
        }
    }

    #[test]
    fn native_office_dispatch_never_falls_back_for_legacy_formats() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("old.doc");
        std::fs::write(&input, b"synthetic fixture").unwrap();
        let err = dispatch(ConvertRequest {
            input_path: input.to_str().unwrap().to_owned(),
            conversion_type: "doc2pdf".into(),
            input_file: None,
        })
        .unwrap_err();
        assert!(err.contains("no converter fallback"));
        assert!(!input.with_extension("pdf").exists());
    }
}
