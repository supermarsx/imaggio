# PDF rasterizer
PDF-to-image conversion uses the Hayro 0.10 CPU renderer (MIT OR Apache-2.0)
and Vello CPU. It does not need PDFium or a subprocess.

This is a best-effort renderer for page content, not a PDFium-equivalence
claim. Hayro 0.10 documents limitations in its PDF feature coverage,
including isolated/knockout transparency groups. The app supplies no
password prompt; PDFs that require a password cannot be converted.
The rasterizer does not implement interactive forms or annotation UI.
Unsupported features detected in the source are reported rather than
silently switching to a different engine.

PNG and TIFF preserve straight RGBA; JPEG and PPM use an opaque white
page background. DPI controls output pixel dimensions, not an embedded
print-resolution metadata promise. Pages honor crop and rotation.

Input size is limited to 128 MiB. Preflight checks cap page count, raster
dimensions and output pixels before the first canvas allocation; these
do not bound the memory needed for arbitrary compressed PDF content.
Files are encoded in a temporary directory on the same filesystem
before being published without overwriting existing files. Publication
is per file, not a transaction spanning the complete output set.

Third-party notices for bundled data (together with the licenses of the
Rust dependencies):
- [Foxit fallback font data](hayro-font-foxit.txt)
- [Adobe CMap data](hayro-cmap-adobe.txt)
- [CMYK and LAB ICC profile attribution](hayro-icc.txt) (CC0-1.0); [CGATS reference](hayro-icc-cgats.txt)
