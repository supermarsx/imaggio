# Native conversion in Imaggio

The Tauri app runs its converters in-process. It does not launch LibreOffice, PDFium, Ghostscript, Poppler, or the archived Windows utilities. Tauri still uses the platform WebView and native window/file-picker libraries.

| Task | Engine | Notes |
| --- | --- | --- |
| PDF to PNG, JPEG, TIFF, or PPM | Hayro + Rust image codecs | 250, 500, and 1000 DPI; detected annotations, forms, and unsupported transparency groups are rejected rather than silently omitted. |
| DOCX, XLSX, or PPTX to PDF | office2pdf + Typst | Basic document conversion; font and feature warnings can indicate differences from Office. Existing PDFs are not replaced. |
| PDF split/join, image/text extraction, stamps, metadata and compression | In-process Rust libraries | Not a promise of byte parity with legacy converter tools. |
| PDF/A and PDF/X presets | In-process Rust libraries | Export presets are not a certification; independently validate the result before archival or production use. |

Old binary Office formats (`.doc`, `.xls`, `.ppt`), OpenDocument, Visio, Outlook and Project formats are not supported by the native Office path. Convert them to modern Office formats or PDF in a trusted editor first. Password-protected Office packages are not supported.

Office admission limits: 32 MiB input, up to 4096 ZIP entries with a declared total expanded size of up to 128 MiB, and 64 MiB emitted PDF. These limits are not a sandbox or hard CPU/memory guarantees. The output folder must support no-overwrite publication using same-directory hard links. Keep the originals and review layout before relying on an export.

## Build and verify

- Install the [Tauri 2 platform prerequisites](https://v2.tauri.app/start/prerequisites/), Node.js, and Rust. The native CI toolchain is pinned to Rust 1.100.1.
- Run `npm ci --ignore-scripts && node scripts/vendor-copy.mjs` to prepare local web assets.
- Run `cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets`.
- Build the native executable with `cargo build --manifest-path src-tauri/Cargo.toml --locked --bin app`.

The old Electron assets and converter binaries, where still tracked for history, are not part of the Tauri frontend. The archived change log describes older builds, not current runtime requirements. See [PDF raster notices](src-tauri/notices/pdf-raster.md).
