# Native Office conversion notices

The Office converter uses office2pdf 0.12.0, published under Apache License 2.0. The copied upstream license is in `office2pdf-apache.txt`.

The pinned dependency contains fallback faces from Noto Sans and Noto Serif, and Microsoft Selawik. Their upstream licenses are included here as `office2pdf-noto-ofl.txt` and `office2pdf-selawik-ofl.txt`. Selawik retains its Reserved Font Name. The native build does not enable the separate WASM-only CJK feature.

Provenance and source checksums: [upstream pinned font notes](https://github.com/developer0hye/office2pdf/blob/706da5838be8a657fa0d0c50ae3ce850f4c6189e/crates/office2pdf/fonts/README.md).

This records the converter and its bundled fonts only. The full resolved release dependency and asset inventory still needs separate verification before distribution.
