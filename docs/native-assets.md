# Native Tauri asset boundary

Tauri embeds `app/frontend/`, not the complete historical `app/` tree.
The legacy executables, AutoIt launchers and other archives remain outside
the application asset directory. They are not an app runtime dependency.

Install the locked frontend packages with `npm ci` before `npm run dev` or
`npm run build`. The postinstall step copies only the frontend vendor
libraries. A missing build-time package is an error, not a silently broken
application. Node is build-time only; it is not an image or PDF backend.

This change only bounds the packaged **frontend**. It does not replace
LibreOffice document conversion or native PDFium rasterization. Those
engines require separate implementation and fidelity testing.
