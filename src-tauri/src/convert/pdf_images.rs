use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

use hayro::vello_cpu::color::palette::css::{TRANSPARENT, WHITE};
use hayro::vello_cpu::{
    peniko::ImageAlphaType, Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit,
};
use hayro::{
    hayro_interpret::{util::TransformExt, InterpreterSettings},
    hayro_syntax::{
        object::{Array, Dict, Name, Number, Object},
        Pdf,
    },
    kurbo::Affine,
    RenderCache, RenderSettings,
};
use image::{DynamicImage, ImageFormat, RgbaImage};

const MAX_PIXELS: u64 = 100_000_000;
const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_JOB_PIXELS: u64 = 500_000_000;
const MAX_PAGES: usize = 1_000;
const MAX_DOCUMENT_OBJECTS: usize = 250_000;

fn unsupported_group(dict: &Dict<'_>) -> bool {
    dict.get::<Dict<'_>>(b"Group").is_some_and(|group| {
        group.get::<bool>(b"I").unwrap_or(false) || group.get::<bool>(b"K").unwrap_or(false)
    })
}

fn check_supported_pdf(doc: &Pdf) -> Result<(), String> {
    let xref = doc.xref();
    if xref
        .get::<Dict<'_>>(xref.root_id())
        .is_some_and(|catalog| catalog.contains_key(b"AcroForm"))
    {
        return Err(
            "PDF contains an interactive form. Flatten it before converting to images.".to_owned(),
        );
    }
    // Hayro's public raster API does not report unsupported groups. Inspect
    // stream dictionaries only; do not decode images/page content in this pass.
    // PDF Form XObjects are required to be indirect stream objects.
    if doc.objects().into_iter().any(|obj| match obj {
        Object::Stream(stream) => unsupported_group(stream.dict()),
        _ => false,
    }) {
        return Err("PDF contains isolated or knockout transparency groups, which the renderer does not support.".to_owned());
    }
    Ok(())
}

fn dimensions(w: f32, h: f32, scale: f64) -> Result<(u16, u16), &'static str> {
    let dims = [
        (f64::from(w) * scale).round(),
        (f64::from(h) * scale).round(),
    ];
    if dims
        .iter()
        .any(|&v| !v.is_finite() || !(1. ..=32767.).contains(&v))
    {
        return Err("invalid or oversized output dimensions");
    }
    let (a, b) = (dims[0] as u16, dims[1] as u16);
    if u64::from(a) * u64::from(b) > MAX_PIXELS {
        return Err("output pixel limit exceeded");
    }
    Ok((a, b))
}

pub fn to_images(input: &Path, format: &str, dpi: u32) -> Result<Vec<String>, String> {
    if !matches!(dpi, 250 | 500 | 1000) {
        return Err("Unsupported DPI (choose 250, 500 or 1000)".to_owned());
    }
    let (ext, fmt, white) = match format {
        "jpeg" | "jpg" => ("jpg", ImageFormat::Jpeg, true),
        "png" => ("png", ImageFormat::Png, false),
        "tiff" | "tif" => ("tiff", ImageFormat::Tiff, false),
        "ppm" => ("ppm", ImageFormat::Pnm, true),
        _ => return Err(format!("Unsupported image format: {format}")),
    };
    let input_file = File::open(input).map_err(|e| format!("Failed to open PDF: {e}"))?;
    let metadata = input_file
        .metadata()
        .map_err(|e| format!("Failed to inspect PDF: {e}"))?;
    if !metadata.is_file() || metadata.len() > MAX_INPUT_BYTES {
        return Err("PDF must be a regular file no larger than 128 MiB".to_owned());
    }
    let mut bytes = Vec::new();
    input_file
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read PDF: {e}"))?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err("PDF exceeds input size limit".to_owned());
    }
    let doc = Pdf::new(bytes).map_err(|e| format!("Failed to parse PDF: {e:?}"))?;
    if doc.len() > MAX_DOCUMENT_OBJECTS {
        return Err("PDF exceeds the 250,000-object limit".to_owned());
    }
    let pages = doc.pages();
    if pages.is_empty() || pages.len() > MAX_PAGES {
        return Err(format!("PDF must have between 1 and {MAX_PAGES} pages"));
    }
    check_supported_pdf(&doc)?;
    let dir = input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = input.file_stem().ok_or("Input PDF has no filename")?;
    let mut total_pixels = 0u64;
    let mut plan = Vec::with_capacity(pages.len());
    for (i, p) in pages.iter().enumerate() {
        let n = i + 1;
        let page_dict = p.raw();
        if unsupported_group(page_dict) {
            return Err(format!("Page {n} uses isolated or knockout transparency groups, which the renderer does not support"));
        }
        if page_dict.contains_key(b"Annots") {
            let annotations = page_dict
                .get::<Array<'_>>(b"Annots")
                .ok_or_else(|| format!("Page {n}: malformed annotations"))?;
            if annotations
                .filter_iter::<Object<'_>>()
                .any(|entry| match entry {
                    Object::Dict(a) => {
                        a.get::<Name<'_>>(b"Subtype")
                            .is_none_or(|kind| kind.as_str() != "Link")
                            || a.contains_key(b"AP")
                    }
                    _ => true,
                })
            {
                return Err(format!("Page {n} contains annotations with visual content. Flatten them before converting."));
            }
        }
        let crop = p.intersected_crop_box();
        if !crop.width().is_finite()
            || !crop.height().is_finite()
            || crop.width() <= 0.
            || crop.height() <= 0.
        {
            return Err(format!("Page {n} has an invalid crop box"));
        }
        let unit = if page_dict.contains_key(b"UserUnit") {
            page_dict
                .get::<Number>(b"UserUnit")
                .ok_or_else(|| format!("Page {n}: malformed UserUnit"))?
                .as_f64()
        } else {
            1.
        };
        if !unit.is_finite() || (unit <= 0. || unit > 75_000.) {
            return Err(format!("Page {n}: unsupported UserUnit"));
        }
        let scale = f64::from(dpi) * unit / 72.;
        let (w, h) = p.render_dimensions();
        let (x, y) =
            dimensions(w, h, scale).map_err(|e| format!("Page {n}: {e}; try a lower DPI"))?;
        total_pixels += u64::from(x) * u64::from(y);
        if total_pixels > MAX_JOB_PIXELS {
            return Err("Combined output pixel limit exceeded; try a lower DPI".to_owned());
        }
        let mut filename = stem.to_os_string();
        filename.push(format!("-{n:03}.{ext}"));
        let output = dir.join(filename);
        match output.symlink_metadata() {
            Ok(_) => return Err(format!("Output already exists: {}", output.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Could not inspect output {}: {e}",
                    output.display()
                ));
            }
        }
        plan.push((output, x, y, scale));
    }
    let settings = InterpreterSettings::default();
    let rendering = RenderSettings::default();
    let stage_dir =
        tempfile::tempdir_in(dir).map_err(|e| format!("Could not stage images: {e}"))?;
    let mut staged = Vec::with_capacity(pages.len());
    for (i, (_, x, y, scale)) in plan.iter().enumerate() {
        let page = &pages[i];
        let mut ctx = RenderContext::new(*x, *y);
        let mut px = Pixmap::new(*x, *y);
        // Keep caches per page so this batch does not accumulate bitmaps/glyphs across pages.
        hayro::render_into(
            page,
            &RenderCache::new(),
            &settings,
            &rendering,
            &mut ctx,
            Affine::scale(*scale) * page.initial_transform(true).to_kurbo(),
        );
        ctx.flush();
        ctx.render_with(
            &mut px,
            &mut Resources::default(),
            RasterizerSettings {
                target_init: TargetInit::Clear(if white { WHITE } else { TRANSPARENT }),
                ..Default::default()
            },
        );
        drop(ctx);
        let raw = px.take_rgba8(ImageAlphaType::Alpha);
        let rgba = RgbaImage::from_raw(u32::from(*x), u32::from(*y), raw)
            .ok_or("Invalid rendered surface")?;
        let mut img = DynamicImage::ImageRgba8(rgba);
        if white {
            img = DynamicImage::ImageRgb8(img.into_rgb8());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(stage_dir.path())
            .map_err(|e| format!("Could not stage image: {e}"))?;
        {
            let mut writer = BufWriter::new(tmp.as_file_mut());
            if fmt == ImageFormat::Pnm {
                let rgb = img.as_rgb8().ok_or("Expected RGB surface for PPM")?;
                let (w, h) = rgb.dimensions();
                write!(writer, "P6\n{w} {h}\n255\n")
                    .and_then(|_| writer.write_all(rgb.as_raw()))
                    .map_err(|e| format!("Failed to encode PPM page {}: {e}", i + 1))?;
            } else {
                img.write_to(&mut writer, fmt)
                    .map_err(|e| format!("Failed to encode page {} as {ext}: {e}", i + 1))?;
            }
            writer
                .flush()
                .map_err(|e| format!("Failed to write staged image: {e}"))?;
        }
        staged.push(tmp.into_temp_path());
    }
    let mut outputs = Vec::with_capacity(pages.len());
    for (tmp, (output, _, _, _)) in staged.into_iter().zip(&plan) {
        tmp.persist_noclobber(output).map_err(|e| {
            format!(
                "Could not publish {} without overwriting ({}/{} pages already written): {e}",
                output.display(),
                outputs.len(),
                pages.len()
            )
        })?;
        outputs.push(output.to_string_lossy().into_owned());
    }
    Ok(outputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn size_guards() {
        let scale = 1000. / 72.;
        assert_eq!(dimensions(595.2756, 841.8898, scale), Ok((8268, 11693)));
        assert_eq!(dimensions(612., 792., scale), Ok((8500, 11000)));
        assert!(dimensions(1000., 1000., scale).is_err());
        assert!(dimensions(9999., 9999., scale).is_err());
        assert!(dimensions(f32::NAN, 18., scale).is_err());
    }
}
