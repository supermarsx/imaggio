"""Use only owned synthetic fixtures, a local Tauri WebDriver and a disposable copy."""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import sys
import tempfile
import time
from urllib.request import Request, build_opener, ProxyHandler

ROOT = Path(__file__).resolve().parents[1]
DRIVER = "http://127.0.0.1:4444"
CLIENT = build_opener(ProxyHandler({}))


def request(path, method="GET", payload=None, *, timeout=30):
    data = None if payload is None else json.dumps(payload).encode()
    req = Request(
        DRIVER + path, data=data, method=method,
        headers={"Content-Type": "application/json"},
    )
    with CLIENT.open(req, timeout=timeout) as reply:
        body = json.load(reply)
    return body.get("value", body)


def wait_until_ready():
    until = time.monotonic() + 30
    while time.monotonic() < until:
        try:
            if request("/status").get("ready"):
                return
        except OSError:
            pass
        time.sleep(0.25)
    raise RuntimeError("The loopback WebDriver did not become ready.")


CONVERT = """
const [path, type, done] = arguments;
const core = window.__TAURI__ && window.__TAURI__.core;
if (!core || !document.querySelector('#SOSelect')) {
    done({ ready: false });
} else {
    core.invoke('convert', {req: {inputPath: path, conversionType: type}})
        .then(value => done({ready: true, ok: true, value}))
        .catch(error => done({ready: true, ok: false, error: String(error)}));
}
"""


def convert(session, path, operation):
    until = time.monotonic() + 20
    while time.monotonic() < until:
        result = request(
            session + "/execute/async", "POST",
            {"script": CONVERT, "args": [str(path), operation]},
        )
        if result.get("ready"):
            return result
        time.sleep(0.25)
    raise RuntimeError("The packaged WebView did not load the conversion UI and Tauri bridge.")


def main():
    app = Path(sys.argv[1]).resolve(strict=True)
    wait_until_ready()
    data = request("/session", "POST", {
        "capabilities": {"alwaysMatch": {"tauri:options": {"application": str(app)}}},
    }, timeout=90 if sys.platform == "win32" else 30)
    session = "/session/" + data["sessionId"]
    try:
        with tempfile.TemporaryDirectory(prefix="imaggio-webview-") as temp:
            work = Path(temp)
            doc = work / "fixture.docx"
            shutil.copyfile(ROOT / "src-tauri/tests/fixtures/office/document.docx", doc)
            before = doc.read_bytes()
            result = convert(session, doc, "doc2pdf")
            assert result.get("ok"), result
            pdf = doc.with_suffix(".pdf")
            assert result["value"]["outputPaths"] == [str(pdf)]
            complete = pdf.read_bytes()
            assert complete.startswith(b"%PDF-")
            assert doc.read_bytes() == before
            again = convert(session, doc, "doc2pdf")
            assert not again.get("ok") and "already exists" in again.get("error", ""), again
            assert pdf.read_bytes() == complete

            raster_pdf = work / "raster.pdf"
            shutil.copyfile(ROOT / "src-tauri/tests/fixtures/pdf-raster/two.pdf", raster_pdf)
            raster = convert(session, raster_pdf, "pdf2pnglow")
            assert raster.get("ok"), raster
            outputs = [Path(name) for name in raster["value"]["outputPaths"]]
            assert len(outputs) == 2, outputs
            for image in outputs:
                assert image.parent == work and image.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
        print("Live packaged WebView: DOCX to PDF, refusal to overwrite, and two PDF-to-PNG pages passed.")
    finally:
        request(session, "DELETE")


if __name__ == "__main__":
    main()
