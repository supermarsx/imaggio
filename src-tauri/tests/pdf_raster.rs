#[path = "../src/convert/pdf_images.rs"]
mod pdf_images;
use pdf_images::to_images;
use std::io::Read;

#[test]
fn dimensions_colors_white_alpha_rotation_and_formats() {
    for dpi in [250, 500, 1000] {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("two.pdf");
        std::fs::write(&input, include_bytes!("fixtures/pdf-raster/two.pdf")).unwrap();
        for (f, ext, opaque) in [
            ("png", "png", false),
            ("tif", "tiff", false),
            ("jpeg", "jpg", true),
            ("ppm", "ppm", true),
        ] {
            let outputs = to_images(&input, f, dpi).unwrap();
            assert_eq!(outputs.len(), 2);
            for (p, name) in outputs.iter().enumerate() {
                assert!(name.ends_with(&format!("two-{:03}.{ext}", p + 1)));
                let rendered = image::open(name).unwrap().to_rgba8();
                let (x, y) = if p == 0 {
                    (dpi / 2, (dpi + 2) / 4)
                } else {
                    ((dpi + 2) / 4, dpi / 2)
                };
                assert_eq!(rendered.dimensions(), (x, y));
                let (ink_x, ink_y) = if p == 0 {
                    (x / 8, y * 3 / 4)
                } else {
                    (x / 4, y / 8)
                };
                let ink = rendered.get_pixel(ink_x, ink_y).0;
                let empty = rendered.get_pixel(x * 7 / 8, y * 7 / 8).0;
                let delta = if f == "jpeg" { 5 } else { 0 };
                assert!(
                    ink[0] >= 255 - delta && ink[1] <= delta && ink[2] <= delta && ink[3] == 255,
                    "{f} page {p} @ {dpi}: ink {ink:?}"
                );
                if p == 0 && f != "jpeg" {
                    let blue = rendered.get_pixel(x / 2, y * 3 / 5).0;
                    if opaque {
                        assert!(
                            (125..=130).contains(&blue[0])
                                && (125..=130).contains(&blue[1])
                                && blue[2] > 250
                                && blue[3] == 255,
                            "{f} blue {blue:?}"
                        );
                    } else {
                        assert!(
                            blue[0] == 0
                                && blue[1] == 0
                                && blue[2] > 250
                                && (125..=130).contains(&blue[3]),
                            "{f} blue {blue:?}"
                        );
                    }
                }
                if opaque {
                    assert!(
                        empty.iter().all(|&chan| chan >= 255 - delta),
                        "{f} page {p} @ {dpi}: background {empty:?}"
                    );
                } else {
                    assert_eq!(empty[3], 0);
                }
            }
        }
        let existing_path = dir.path().join("two-002.tiff");
        std::fs::remove_file(dir.path().join("two-001.tiff")).unwrap();
        let mut before = Vec::new();
        std::fs::File::open(&existing_path)
            .unwrap()
            .read_to_end(&mut before)
            .unwrap();
        assert!(to_images(&input, "tiff", dpi)
            .unwrap_err()
            .contains("already exists"));
        assert_eq!(std::fs::read(&existing_path).unwrap(), before);
        assert!(!dir.path().join("two-001.tiff").exists());
    }
}

#[test]
fn bad_document_and_bad_dpi_do_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("large.pdf");
    std::fs::write(&input, b"this is not PDF").unwrap();
    assert!(to_images(&input, "png", 1000).is_err());
    assert!(to_images(&input, "png", 110).is_err());
    assert!(!dir.path().join("large-001.png").exists());
}

#[test]
fn explicit_user_unit_and_oversized_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let unit = dir.path().join("unit.pdf");
    std::fs::write(&unit, include_bytes!("fixtures/pdf-raster/user-unit.pdf")).unwrap();
    let outputs = to_images(&unit, "png", 250).unwrap();
    assert_eq!(image::image_dimensions(&outputs[0]).unwrap(), (250, 125));
    assert_eq!(image::image_dimensions(&outputs[1]).unwrap(), (125, 250));
    let large = dir.path().join("large.pdf");
    std::fs::write(&large, include_bytes!("fixtures/pdf-raster/large.pdf")).unwrap();
    assert!(to_images(&large, "png", 250)
        .unwrap_err()
        .contains("oversized"));
    assert!(!dir.path().join("large-001.png").exists());
}

#[test]
#[ignore = "1000 dpi A4 uses hundreds of MiB; run explicitly"]
fn full_a4_at_1000_dpi() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("a4.pdf");
    std::fs::write(&input, include_bytes!("fixtures/pdf-raster/a4.pdf")).unwrap();
    let outputs = to_images(&input, "png", 1000).unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(image::image_dimensions(&outputs[0]).unwrap(), (8268, 11693));
}

#[test]
fn no_files_written_for_detectably_unsupported_pdf_features() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("unsupported.pdf");
    for (bytes, hint) in [
        (
            include_bytes!("fixtures/pdf-raster/transparency.pdf").as_slice(),
            "transparency",
        ),
        (
            include_bytes!("fixtures/pdf-raster/form.pdf").as_slice(),
            "interactive form",
        ),
        (
            include_bytes!("fixtures/pdf-raster/annotation.pdf").as_slice(),
            "annotations",
        ),
    ] {
        std::fs::write(&input, bytes).unwrap();
        assert!(to_images(&input, "png", 250).unwrap_err().contains(hint));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
