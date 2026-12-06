import Konva from 'konva';
import QRCode from 'qrcode';
import JsBarcode from 'jsbarcode';
import { PT_TO_DOTS } from './geometry';
import type { BarcodeItem, ImageItem, Item, QrItem } from './types';

const BLACK = '#000';

// ---------------------------------------------------------------- images

const imageCache = new Map<string, Promise<HTMLImageElement>>();

export function loadImage(src: string): Promise<HTMLImageElement> {
  let p = imageCache.get(src);
  if (!p) {
    p = new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error('could not load image'));
      img.src = src;
    });
    imageCache.set(src, p);
  }
  return p;
}

/**
 * Konva filter turning an image into 1-bit black/transparent pixels, the way it will print.
 * Reads `monoMode`, `monoThreshold` and `monoInvert` from the node.
 */
export function MonoFilter(this: Konva.Node, imageData: ImageData) {
  const mode = this.getAttr('monoMode') ?? 'dither';
  const threshold = this.getAttr('monoThreshold') ?? 128;
  const invert = !!this.getAttr('monoInvert');
  const { data, width, height } = imageData;
  const lum = new Float32Array(width * height);
  for (let i = 0; i < width * height; i++) {
    const a = data[i * 4 + 3] / 255;
    let l = (0.299 * data[i * 4] + 0.587 * data[i * 4 + 1] + 0.114 * data[i * 4 + 2]) * a + 255 * (1 - a);
    if (invert) l = 255 - l;
    lum[i] = l;
  }
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      const old = lum[i];
      const black = old < threshold;
      if (mode === 'dither') {
        const err = old - (black ? 0 : 255);
        if (x + 1 < width) lum[i + 1] += (err * 7) / 16;
        if (y + 1 < height) {
          if (x > 0) lum[i + width - 1] += (err * 3) / 16;
          lum[i + width] += (err * 5) / 16;
          if (x + 1 < width) lum[i + width + 1] += err / 16;
        }
      }
      data[i * 4] = data[i * 4 + 1] = data[i * 4 + 2] = 0;
      data[i * 4 + 3] = black ? 255 : 0;
    }
  }
}

// ---------------------------------------------------------------- codes

/** QR code drawn with whole-dot modules so it prints crisply. */
export function qrCanvas(item: QrItem): { canvas: HTMLCanvasElement; size: number } {
  const qr = QRCode.create(item.data || ' ', { errorCorrectionLevel: item.ecc });
  const count = qr.modules.size;
  const mod = Math.max(1, Math.round(item.size / count));
  const size = mod * count;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext('2d')!;
  ctx.fillStyle = BLACK;
  for (let r = 0; r < count; r++) {
    for (let c = 0; c < count; c++) {
      if (qr.modules.get(r, c)) ctx.fillRect(c * mod, r * mod, mod, mod);
    }
  }
  return { canvas, size };
}

/** Snap a QR size to a whole number of dots per module. */
export function snapQrSize(item: QrItem): number {
  try {
    return qrCanvas(item).size;
  } catch {
    return item.size;
  }
}

export function barcodeCanvas(item: BarcodeItem): { canvas: HTMLCanvasElement; ok: boolean } {
  const canvas = document.createElement('canvas');
  try {
    JsBarcode(canvas, item.data, {
      format: item.format,
      width: Math.max(1, Math.round(item.module)),
      height: Math.max(10, Math.round(item.barHeight)),
      displayValue: item.showText,
      fontSize: Math.max(16, Math.round(item.module * 12)),
      font: 'sans-serif',
      textMargin: Math.round(item.module * 2),
      margin: 0,
      background: 'rgba(0,0,0,0)',
      lineColor: BLACK,
    });
    return { canvas, ok: true };
  } catch {
    canvas.width = 400;
    canvas.height = Math.max(60, item.barHeight);
    const ctx = canvas.getContext('2d')!;
    ctx.strokeStyle = '#c00';
    ctx.lineWidth = 4;
    ctx.strokeRect(2, 2, canvas.width - 4, canvas.height - 4);
    ctx.fillStyle = '#c00';
    ctx.font = '28px sans-serif';
    ctx.fillText(`Invalid ${item.format} data`, 16, canvas.height / 2 + 10);
    return { canvas, ok: false };
  }
}

// ---------------------------------------------------------------- nodes

function fontStyle(bold: boolean, italic: boolean) {
  return `${italic ? 'italic ' : ''}${bold ? 'bold' : 'normal'}`.trim();
}

export function createNode(item: Item): Konva.Shape {
  let node: Konva.Shape;
  switch (item.type) {
    case 'text':
      node = new Konva.Text({ fill: BLACK });
      break;
    case 'rect':
      node = new Konva.Rect({ stroke: BLACK });
      break;
    case 'ellipse':
      node = new Konva.Ellipse({ stroke: BLACK, radiusX: 1, radiusY: 1 });
      break;
    case 'line':
      node = new Konva.Line({ stroke: BLACK, hitStrokeWidth: 24, lineCap: 'butt' });
      break;
    case 'qr':
    case 'barcode':
    case 'image':
      node = new Konva.Image({ image: undefined });
      break;
  }
  node.id(item.id);
  node.setAttr('itemType', item.type);
  return node;
}

/** Apply an item's properties to its node. Resets any scale left over from a transform. */
export async function applyItem(
  node: Konva.Shape,
  item: Item,
  opts: { cacheFilters: boolean; pixelRatio?: number },
) {
  node.setAttrs({ x: item.x, y: item.y, rotation: item.rotation, scaleX: 1, scaleY: 1 });
  node.draggable(!item.locked);
  switch (item.type) {
    case 'text':
      (node as Konva.Text).setAttrs({
        text: item.text,
        fontFamily: item.fontFamily,
        fontSize: item.fontSizePt * PT_TO_DOTS,
        fontStyle: fontStyle(item.bold, item.italic),
        textDecoration: item.underline ? 'underline' : '',
        align: item.align,
        lineHeight: item.lineHeight,
        // 'auto' makes Konva size the box to the text
        width: (item.autoWidth ? 'auto' : item.width) as number,
        wrap: item.autoWidth ? 'none' : 'word',
      });
      break;
    case 'rect':
      // Keep the stroke inside the item's box, like most label editors.
      (node as Konva.Rect).setAttrs({
        width: Math.max(1, item.width - item.strokeWidth),
        height: Math.max(1, item.height - item.strokeWidth),
        offsetX: -item.strokeWidth / 2,
        offsetY: -item.strokeWidth / 2,
        strokeWidth: item.strokeWidth,
        fill: item.filled ? BLACK : undefined,
        cornerRadius: item.radius,
      });
      break;
    case 'ellipse': {
      const rx = Math.max(1, (item.width - item.strokeWidth) / 2);
      const ry = Math.max(1, (item.height - item.strokeWidth) / 2);
      (node as Konva.Ellipse).setAttrs({
        radiusX: rx,
        radiusY: ry,
        offsetX: -item.width / 2,
        offsetY: -item.height / 2,
        strokeWidth: item.strokeWidth,
        fill: item.filled ? BLACK : undefined,
      });
      break;
    }
    case 'line':
      (node as Konva.Line).setAttrs({
        points: [0, item.strokeWidth / 2, item.width, item.strokeWidth / 2],
        strokeWidth: item.strokeWidth,
      });
      break;
    case 'qr': {
      let canvas: HTMLCanvasElement;
      try {
        canvas = qrCanvas(item).canvas;
      } catch {
        canvas = barcodeCanvas({ ...item, type: 'barcode', format: 'CODE128', data: '', module: 2, barHeight: item.size, showText: false } as BarcodeItem).canvas;
      }
      (node as Konva.Image).setAttrs({ image: canvas, width: canvas.width, height: canvas.height });
      break;
    }
    case 'barcode': {
      const { canvas } = barcodeCanvas(item);
      (node as Konva.Image).setAttrs({ image: canvas, width: canvas.width, height: canvas.height });
      break;
    }
    case 'image':
      await applyImage(node as Konva.Image, item, opts.cacheFilters, opts.pixelRatio ?? 1);
      break;
  }
}

async function applyImage(node: Konva.Image, item: ImageItem, cacheFilters: boolean, pixelRatio: number) {
  let img: HTMLImageElement | undefined;
  try {
    img = await loadImage(item.src);
  } catch {
    img = undefined;
  }
  node.setAttrs({
    image: img,
    width: item.width,
    height: item.height,
    monoMode: item.mode,
    monoThreshold: item.threshold,
    monoInvert: item.invert,
  });
  node.clearCache();
  if (img && cacheFilters) {
    // One cache pixel per printer dot, so the preview shows the real dither pattern.
    node.cache({ pixelRatio, imageSmoothingEnabled: true });
    node.filters([MonoFilter]);
  } else {
    node.filters([]);
  }
}
