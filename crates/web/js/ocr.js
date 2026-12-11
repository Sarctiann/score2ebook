// Tesseract.js in the browser: recognises the exact raster the detector will
// use and returns its TSV, which the Rust side parses with the same parser as
// the desktop app.
import Tesseract from "/vendor/tesseract/tesseract.esm.min.js";

const { createWorker } = Tesseract;

// importScripts inside Tesseract's own classic worker needs absolute URLs.
const VENDOR = `${self.location.origin}/vendor/tesseract`;
let workerPromise = null;

function worker() {
  if (!workerPromise) {
    workerPromise = createWorker("spa", 1, {
      workerPath: `${VENDOR}/worker.min.js`,
      corePath: `${VENDOR}/`,
      langPath: VENDOR,
      cachePath: "s2e-ocr",
      logger: () => {},
    });
  }
  return workerPromise;
}

function toPng(width, height, gray) {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  const image = context.createImageData(width, height);
  for (let index = 0, pixel = 0; index < gray.length; index += 1, pixel += 4) {
    const value = gray[index];
    image.data[pixel] = value;
    image.data[pixel + 1] = value;
    image.data[pixel + 2] = value;
    image.data[pixel + 3] = 255;
  }
  context.putImageData(image, 0, 0);
  return canvas.convertToBlob({ type: "image/png" });
}

/// `raster` is `[width, height, scale, Uint8Array]`, as the Rust side hands it
/// over.
export async function recognize(raster) {
  const [width, height, , gray] = raster;
  const blob = await toPng(width, height, gray);
  const recognizer = await worker();
  const { data } = await recognizer.recognize(blob, {}, { tsv: true });
  return data.tsv ?? "";
}

export async function shutdown() {
  if (workerPromise) {
    const recognizer = await workerPromise;
    workerPromise = null;
    await recognizer.terminate();
  }
}
