// MuPDF.js bridge for the wasm backend in `crates/core/src/pdf/wasm.rs`.
//
// Every call is synchronous, exactly like the Rust `mupdf` crate the desktop
// app uses. Values cross as JSON except pixel buffers, which stay typed arrays.
// The word segmentation mirrors `mupdf-rs`'s `TextPage::words()`: one word per
// run of non-whitespace characters inside a text line, its rect the union of
// the character quads.

import * as mupdf from "mupdf";

const documents = new Map();
let nextHandle = 1;

function documentOf(handle) {
  const entry = documents.get(handle);
  if (!entry) {
    throw new Error(`unknown document handle ${handle}`);
  }
  return entry;
}

function pageOf(handle, index) {
  const entry = documentOf(handle);
  let page = entry.pages.get(index);
  if (!page) {
    page = entry.doc.loadPage(index);
    entry.pages.set(index, page);
  }
  return page;
}

function rectOfQuad(quad) {
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (let i = 0; i < 8; i += 2) {
    const x = quad[i];
    const y = quad[i + 1];
    if (x < x0) x0 = x;
    if (x > x1) x1 = x;
    if (y < y0) y0 = y;
    if (y > y1) y1 = y;
  }
  return [x0, y0, x1, y1];
}

function unionRect(rect, other) {
  if (!rect) {
    return other.slice();
  }
  return [
    Math.min(rect[0], other[0]),
    Math.min(rect[1], other[1]),
    Math.max(rect[2], other[2]),
    Math.max(rect[3], other[3]),
  ];
}

export function s2e_open(bytes, name) {
  const doc = mupdf.Document.openDocument(bytes, "application/pdf");
  const handle = nextHandle++;
  documents.set(handle, { doc, pages: new Map(), name });
  return handle;
}

export function s2e_close(handle) {
  const entry = documents.get(handle);
  if (!entry) {
    return;
  }
  for (const page of entry.pages.values()) {
    page.destroy();
  }
  entry.pages.clear();
  entry.doc.destroy();
  documents.delete(handle);
}

export function s2e_page_count(handle) {
  return documentOf(handle).doc.countPages();
}

function rotationOf(page) {
  try {
    const object = page.getObject?.();
    const rotate = object?.get("Rotate");
    return Math.round(Number(rotate?.asNumber?.() ?? 0)) || 0;
  } catch {
    return 0;
  }
}

export function s2e_page_info(handle, page) {
  const loaded = pageOf(handle, page);
  const bounds = loaded.getBounds();
  return JSON.stringify({
    origin: [bounds[0], bounds[1]],
    size: [bounds[2] - bounds[0], bounds[3] - bounds[1]],
    rotation: rotationOf(loaded),
  });
}

export function s2e_words(handle, page) {
  const loaded = pageOf(handle, page);
  const text = loaded.toStructuredText("");
  const words = [];
  let inBlock = false;
  let current = null;

  const flush = () => {
    if (current && current.text.length > 0) {
      words.push(current);
    }
    current = null;
  };

  text.walk({
    beginTextBlock() {
      inBlock = true;
    },
    endTextBlock() {
      inBlock = false;
    },
    beginLine() {
      flush();
    },
    endLine() {
      flush();
    },
    onChar(c, origin, font, size, quad) {
      if (!inBlock) {
        return;
      }
      if (/\s/.test(c)) {
        flush();
        return;
      }
      const box = quad ? rectOfQuad(quad) : null;
      if (!current) {
        current = { text: c, rect: box };
        return;
      }
      current.text += c;
      if (box) {
        current.rect = unionRect(current.rect, box);
      }
    },
  });
  flush();
  text.destroy();
  return JSON.stringify(words.map((word) => ({ text: word.text, rect: word.rect })));
}

function pathBounds(path, ctm) {
  // Mirror mupdf-rs's DrawingPathWalker: every point is transformed by the
  // device ctm and the path rect is their union. `Path.getBounds` applies the
  // transform differently, so it is only a fallback.
  const tx = (x, y) => [ctm[0] * x + ctm[2] * y + ctm[4], ctm[1] * x + ctm[3] * y + ctm[5]];
  let rect = null;
  let last = [0, 0];
  const include = (point) => {
    rect = unionRect(rect, [point[0], point[1], point[0], point[1]]);
  };
  path.walk({
    moveTo(x, y) {
      last = tx(x, y);
      include(last);
    },
    lineTo(x, y) {
      last = tx(x, y);
      include(last);
    },
    curveTo(x1, y1, x2, y2, x3, y3) {
      include(tx(x1, y1));
      include(tx(x2, y2));
      last = tx(x3, y3);
      include(last);
    },
    closePath() {},
  });
  return rect ?? [0, 0, 0, 0];
}

function pathItems(path) {
  let items = 0;
  path.walk({
    moveTo() {},
    lineTo() {
      items += 1;
    },
    curveTo() {
      items += 1;
    },
  });
  return items;
}

export function s2e_drawings(handle, page) {
  const loaded = pageOf(handle, page);
  const groups = [];
  const device = new mupdf.Device({
    fillPath(path, evenOdd, ctm) {
      groups.push({
        rect: pathBounds(path, ctm),
        items: pathItems(path),
        filled: true,
        stroked: false,
      });
    },
    strokePath(path, stroke, ctm) {
      const candidate = {
        rect: pathBounds(path, ctm),
        items: pathItems(path),
        filled: false,
        stroked: true,
      };
      const previous = groups[groups.length - 1];
      if (previous && previous.filled && !previous.stroked && previous.items === candidate.items) {
        previous.stroked = true;
        return;
      }
      groups.push(candidate);
    },
  });
  loaded.run(device, mupdf.Matrix.identity);
  device.close();
  device.destroy();
  return JSON.stringify(groups);
}

export function s2e_images(handle, page) {
  const loaded = pageOf(handle, page);
  const images = [];
  const device = new mupdf.Device({
    fillImage(image, ctm) {
      pushImage(images, image, ctm);
    },
    fillImageMask(image, ctm) {
      pushImage(images, image, ctm);
    },
  });
  loaded.run(device, mupdf.Matrix.identity);
  device.close();
  device.destroy();
  return JSON.stringify(images);
}

function pushImage(images, image, ctm) {
  const corners = [
    [0, 0],
    [1, 0],
    [0, 1],
    [1, 1],
  ];
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const [x, y] of corners) {
    const tx = ctm[0] * x + ctm[2] * y + ctm[4];
    const ty = ctm[1] * x + ctm[3] * y + ctm[5];
    x0 = Math.min(x0, tx);
    y0 = Math.min(y0, ty);
    x1 = Math.max(x1, tx);
    y1 = Math.max(y1, ty);
  }
  const duplicate = images.some(
    (seen) =>
      Math.abs(seen.rect[0] - x0) < 0.01 &&
      Math.abs(seen.rect[1] - y0) < 0.01 &&
      Math.abs(seen.rect[2] - x1) < 0.01 &&
      Math.abs(seen.rect[3] - y1) < 0.01,
  );
  if (duplicate) {
    return;
  }
  images.push({
    rect: [x0, y0, x1, y1],
    width_px: image.getWidth(),
    height_px: image.getHeight(),
  });
}

export function s2e_image_extent(handle, page) {
  const loaded = pageOf(handle, page);
  let maxWidth = 0;
  let maxHeight = 0;
  const device = new mupdf.Device({
    fillImage(image) {
      maxWidth = Math.max(maxWidth, image.getWidth());
      maxHeight = Math.max(maxHeight, image.getHeight());
    },
    fillImageMask(image) {
      maxWidth = Math.max(maxWidth, image.getWidth());
      maxHeight = Math.max(maxHeight, image.getHeight());
    },
  });
  loaded.run(device, mupdf.Matrix.identity);
  device.close();
  device.destroy();
  return JSON.stringify({ max_width: maxWidth, max_height: maxHeight });
}

export function s2e_render(handle, page, matrix, gray) {
  const loaded = pageOf(handle, page);
  const colorspace = gray ? mupdf.ColorSpace.DeviceGray : mupdf.ColorSpace.DeviceRGB;
  const pixmap = loaded.toPixmap([...matrix], colorspace, false, false);
  const width = pixmap.getWidth();
  const height = pixmap.getHeight();
  const stride = pixmap.getStride();
  const components = pixmap.getNumberOfComponents();
  const pixels = pixmap.getPixels();
  const rowBytes = width * components;
  let data;
  if (stride === rowBytes) {
    data = pixels.slice();
  } else {
    data = new Uint8Array(rowBytes * height);
    for (let row = 0; row < height; row += 1) {
      data.set(pixels.subarray(row * stride, row * stride + rowBytes), row * rowBytes);
    }
  }
  const result = [width, height, pixmap.getX(), pixmap.getY(), data];
  pixmap.destroy();
  return result;
}

export function s2e_outline(handle) {
  const outline = documentOf(handle).doc.loadOutline() ?? [];
  const flat = [];
  const walk = (items) => {
    for (const item of items) {
      const title = (item.title ?? "").trim();
      if (item.page !== undefined && title.length > 0) {
        flat.push([item.page, title]);
      }
      if (item.down) {
        walk(item.down);
      }
    }
  };
  walk(outline);
  return JSON.stringify(flat);
}
