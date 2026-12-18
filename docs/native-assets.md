# Native Tauri conversion

Tauri embeds `app/frontend/`, not the complete historical `app/` tree.
The legacy executables, AutoIt launchers and other archives remain outside
the application asset directory. Node and npm prepare the frontend at build
time; they are not conversion backends. Run `npm ci` before local
development or building the bundle.

## Supported and intentionally limited

| Operation | Native implementation | Limits |
| --- | --- | --- |
| PDF pages to images | In-process Rust renderer (Hayro) | Not a claim of pixel parity with PDFium for every file. Unsupported cases return errors. |
| DOCX, XLSX, PPTX to PDF | In-process Rust renderer (office2pdf) | Warnings are surfaced. Complex Office layouts may differ; legacy DOC/XLS/PPT and ODF are not converted. No external fallback. |
| PDF/A and PDF/X | In-process profile drafts | Outputs are not validated for standards conformance. Validate separately before archival or print use. |
| PDF compression and stamping | In-process PDF processing | Existing outputs are not replaced. This is not a guarantee of stamping fidelity for all resource layouts. |

The operating system still supplies Tauri's WebView. Some Rust dependencies
use platform code; “in-process” means conversions don't launch a separate
document converter, not that every dependency is written exclusively in Rust.

## Verification

- [Packaged Linux run](https://github.com/supermarsx/imaggio/actions/runs/50188487104/job/154779359416):
  synthetic DOCX to PDF and two PDF pages to PNG through actual WebKit/Tauri IPC.
- [Windows WebView2 run](https://github.com/supermarsx/imaggio/actions/runs/50210133797/job/154852315279):
  same operations through the rebuilt native EXE on Windows Server 2022.
  This was not an installer or a green result on the Windows Server 2025 runner.
- [macOS bundle run](https://github.com/supermarsx/imaggio/actions/runs/50225285296/job/154902227092):
  `.app` launched and passed native PDF output safeguards. No UI conversion test or notarization.

These are staged verification results, not release claims or a full fidelity audit.
