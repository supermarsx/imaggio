//! Native PDF compression and stamping.

use lopdf::{Document, Object, ObjectId};
use std::path::Path;

use super::suffix_path;

pub(super) fn save_pdf_without_overwrite(doc: &mut Document, output: &Path) -> Result<(), String> {
    let parent = output
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Could not create temporary PDF output: {e}"))?;
    doc.save_to(temporary.as_file_mut())
        .map_err(|e| format!("Could not write PDF output: {e}"))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|e| format!("Could not flush PDF output: {e}"))?;
    temporary
        .persist_noclobber(output)
        .map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                "PDF output already exists; choose a different output filename.".to_string()
            } else {
                format!("Could not publish PDF output: {}", e.error)
            }
        })?;
    Ok(())
}

pub fn compress(input: &Path, quality: &str) -> Result<Vec<String>, String> {
    let mut doc = Document::load(input).map_err(|e| format!("Failed to load PDF: {e}"))?;

    let suffix = match quality {
        "screen" => "_compressed_low",
        "ebook" => "_compressed_med",
        "printer" => "_compressed_high",
        _ => "_compressed",
    };
    let output = suffix_path(input, suffix, None);

    // Structural optimization
    doc.prune_objects();
    doc.delete_zero_length_streams();
    doc.compress();

    // For lower quality tiers, attempt to downscale embedded images
    if quality == "screen" || quality == "ebook" {
        let scale = if quality == "screen" { 0.25 } else { 0.5 };
        let _ = downscale_images(&mut doc, scale);
    }

    save_pdf_without_overwrite(&mut doc, &output)?;
    Ok(vec![output.to_string_lossy().to_string()])
}

pub fn compress_images_in_doc(doc: &mut Document, scale: f64) -> Result<(), String> {
    downscale_images(doc, scale)
}

fn downscale_images(doc: &mut Document, scale: f64) -> Result<(), String> {
    // Collect image object IDs to process
    let image_ids: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter_map(|(id, obj)| {
            if let Object::Stream(stream) = obj {
                let is_image = stream
                    .dict
                    .get(b"Subtype")
                    .ok()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| n == b"Image")
                    .unwrap_or(false);

                let filter = stream
                    .dict
                    .get(b"Filter")
                    .ok()
                    .and_then(|o| o.as_name().ok())
                    .map(|n| n.to_vec());

                // Only process JPEG images (DCTDecode) for recompression
                if is_image && filter.as_deref() == Some(b"DCTDecode") {
                    return Some(*id);
                }
            }
            None
        })
        .collect();

    for id in image_ids {
        let obj = match doc.get_object(id) {
            Ok(o) => o.clone(),
            Err(_) => continue,
        };

        if let Object::Stream(stream) = obj {
            let width = stream
                .dict
                .get(b"Width")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0) as u32;
            let height = stream
                .dict
                .get(b"Height")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0) as u32;

            if width == 0 || height == 0 {
                continue;
            }

            // Decode the JPEG
            let img = match image::load_from_memory(&stream.content) {
                Ok(img) => img,
                Err(_) => continue,
            };

            let new_w = ((width as f64) * scale).max(1.0) as u32;
            let new_h = ((height as f64) * scale).max(1.0) as u32;
            let resized = img.resize(new_w, new_h, image::imageops::FilterType::Lanczos3);

            // Re-encode as JPEG
            let mut buf = std::io::Cursor::new(Vec::new());
            let quality = if scale <= 0.25 { 60 } else { 75 };
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
            if resized.to_rgb8().write_with_encoder(encoder).is_err() {
                continue;
            }

            let new_data = buf.into_inner();

            // Build replacement stream
            let mut new_dict = stream.dict.clone();
            new_dict.set(b"Width".to_vec(), Object::Integer(new_w as i64));
            new_dict.set(b"Height".to_vec(), Object::Integer(new_h as i64));
            new_dict.set(b"Length".to_vec(), Object::Integer(new_data.len() as i64));

            let new_stream = lopdf::Stream::new(new_dict, new_data);
            doc.objects.insert(id, Object::Stream(new_stream));
        }
    }

    Ok(())
}

pub fn stamp(input: &Path, stamp_pdf: &Path) -> Result<Vec<String>, String> {
    let mut doc = Document::load(input).map_err(|e| format!("Failed to load PDF: {e}"))?;
    let stamp_doc =
        Document::load(stamp_pdf).map_err(|e| format!("Failed to load stamp PDF: {e}"))?;

    let output = suffix_path(input, "_stamped", None);

    // Get the first page of the stamp document
    let stamp_pages = stamp_doc.get_pages();
    let stamp_page_id = stamp_pages
        .values()
        .next()
        .ok_or_else(|| "Stamp PDF has no pages".to_string())?;

    let stamp_page = stamp_doc
        .get_object(*stamp_page_id)
        .map_err(|e| format!("Failed to get stamp page: {e}"))?;

    let stamp_dict = stamp_page
        .as_dict()
        .map_err(|_| "Stamp page is not a dictionary".to_string())?;

    // Get stamp content stream data
    let stamp_content = get_content_data(stamp_dict, &stamp_doc)?;

    // Import stamp resources into target document
    let stamp_resources = stamp_dict
        .get(b"Resources")
        .ok()
        .and_then(|r| match r {
            Object::Reference(id) => stamp_doc.get_object(*id).ok(),
            other => Some(other),
        })
        .and_then(|o| o.as_dict().ok())
        .cloned();

    // For each page of the input document, prepend the stamp content
    let pages = doc.get_pages();
    let page_ids: Vec<ObjectId> = pages.values().copied().collect();

    for page_id in page_ids {
        // Get existing content stream
        let page = doc
            .get_object(page_id)
            .map_err(|e| format!("Failed to get page: {e}"))?
            .clone();
        let page_dict = page
            .as_dict()
            .map_err(|_| "Page is not a dictionary".to_string())?;

        let existing_content = get_content_data(page_dict, &doc).unwrap_or_default();

        // Combine: save state, draw stamp, restore state, then draw original content
        let mut combined = Vec::new();
        combined.extend_from_slice(b"q\n");
        combined.extend_from_slice(&stamp_content);
        combined.extend_from_slice(b"\nQ\n");
        combined.extend_from_slice(&existing_content);

        // Create new content stream
        let new_stream = lopdf::Stream::new(lopdf::Dictionary::new(), combined);
        let stream_id = doc.add_object(Object::Stream(new_stream));

        // Merge stamp resources if available, then update page
        let stamp_res_clone = stamp_resources.clone();
        if let Ok(page_obj) = doc.get_object_mut(page_id) {
            if let Object::Dictionary(ref mut dict) = page_obj {
                dict.set(b"Contents".to_vec(), Object::Reference(stream_id));

                if let Some(ref stamp_res) = stamp_res_clone {
                    merge_resources_inplace(dict, stamp_res);
                }
            }
        }
    }

    save_pdf_without_overwrite(&mut doc, &output)?;
    Ok(vec![output.to_string_lossy().to_string()])
}

// A stream without a Filter already contains page instructions.
fn plain_page_stream(stream: &lopdf::Stream) -> Result<Vec<u8>, String> {
    if stream.dict.get(b"Filter").is_ok() {
        stream.decompressed_content().map_err(|e| e.to_string())
    } else {
        Ok(stream.content.clone())
    }
}

fn get_content_data(page_dict: &lopdf::Dictionary, doc: &Document) -> Result<Vec<u8>, String> {
    let contents = page_dict
        .get(b"Contents")
        .map_err(|_| "No content stream".to_string())?;

    match contents {
        Object::Reference(id) => {
            let obj = doc.get_object(*id).map_err(|e| e.to_string())?;
            if let Object::Stream(stream) = obj {
                plain_page_stream(stream)
            } else {
                Err("Content is not a stream".to_string())
            }
        }
        Object::Array(arr) => {
            let mut combined = Vec::new();
            for item in arr {
                let obj = match item {
                    Object::Reference(id) => doc.get_object(*id).map_err(|e| e.to_string())?,
                    other => other,
                };
                if let Object::Stream(stream) = obj {
                    let data = plain_page_stream(stream)?;
                    combined.extend_from_slice(&data);
                    combined.push(b' ');
                }
            }
            Ok(combined)
        }
        Object::Stream(stream) => plain_page_stream(stream),
        _ => Err("Unexpected content type".to_string()),
    }
}

fn merge_resources_inplace(page_dict: &mut lopdf::Dictionary, stamp_resources: &lopdf::Dictionary) {
    // For simplicity, merge top-level resource dictionaries
    // (Font, XObject, ExtGState, etc.)
    let resource_keys: &[&[u8]] = &[b"Font", b"XObject", b"ExtGState", b"ColorSpace", b"Pattern"];

    let existing_resources = page_dict
        .get(b"Resources")
        .ok()
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();

    let mut merged = existing_resources;

    for key in resource_keys {
        if let Ok(stamp_sub) = stamp_resources.get(*key) {
            if let Ok(stamp_dict) = stamp_sub.as_dict() {
                let existing_sub = merged
                    .get(*key)
                    .ok()
                    .and_then(|o| o.as_dict().ok())
                    .cloned()
                    .unwrap_or_default();

                let mut combined = existing_sub;
                for (k, v) in stamp_dict.iter() {
                    if combined.get(k).is_err() {
                        combined.set(k.clone(), v.clone());
                    }
                }
                merged.set(key.to_vec(), Object::Dictionary(combined));
            }
        }
    }

    page_dict.set(b"Resources".to_vec(), Object::Dictionary(merged));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_pdf_compress_and_stamp_do_not_replace_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.pdf");
        let fixture = include_bytes!("../../tests/fixtures/pdf-raster/a4.pdf");
        std::fs::write(&input, fixture).unwrap();
        for (suffix, convert) in [
            ("_compressed", compress_default as fn(&Path) -> Result<Vec<String>, String>),
            ("_stamped", stamp_self as fn(&Path) -> Result<Vec<String>, String>),
        ] {
            let output = suffix_path(&input, suffix, None);
            std::fs::write(&output, b"existing output").unwrap();
            let err = convert(&input).unwrap_err();
            assert!(err.contains("already exists"), "{suffix}: {err}");
            assert_eq!(std::fs::read(&output).unwrap(), b"existing output");
            std::fs::remove_file(&output).unwrap();
            assert_eq!(convert(&input).unwrap(), vec![output.to_string_lossy().into_owned()]);
            let converted = Document::load(&output).unwrap();
            let pages = converted.get_pages();
            assert_eq!(pages.len(), 1);
            let page = converted.get_dictionary(*pages.values().next().unwrap()).unwrap();
            let content = get_content_data(page, &converted).unwrap();
            let marker = b"1 0 0 rg";
            let copies = content.windows(marker.len()).filter(|w| *w == marker).count();
            assert_eq!(copies, if suffix == "_stamped" { 2 } else { 1 });
            assert_eq!(std::fs::read(&input).unwrap(), fixture);
        }
    }

    fn compress_default(input: &Path) -> Result<Vec<String>, String> {
        compress(input, "default")
    }

    fn stamp_self(input: &Path) -> Result<Vec<String>, String> {
        stamp(input, input)
    }
}
