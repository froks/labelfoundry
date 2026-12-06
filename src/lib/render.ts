import Konva from 'konva';
import { applyItem, createNode } from './nodes';
import { geometry } from './geometry';
import type { LabelDoc, Media } from './types';

export interface RenderedLabel {
  /** Printer orientation: `width` dots across the tape, `height` raster lines. */
  width: number;
  height: number;
  /** Packed 1-bit rows, MSB first, 1 = black. */
  packed: Uint8Array;
  /** 1-bit image in design orientation, as a PNG data URL (for the preview). */
  previewUrl: string;
  /** Preview size in printer dots. */
  designW: number;
  designH: number;
  dpi: number;
  blackDots: number;
}

/**
 * Render a label at printer resolution (1 px = 1 printer dot) and convert it to 1-bit
 * printer data. Design dots are scaled by `geometry.scale` for printers that aren't 300 dpi.
 */
export async function renderLabel(doc: LabelDoc, media: Media): Promise<RenderedLabel> {
  const g = geometry(media, doc);
  // Output size in printer dots, in design orientation.
  const outW = g.alongTape ? g.feedDots : g.acrossDots;
  const outH = g.alongTape ? g.acrossDots : g.feedDots;
  const container = document.createElement('div');
  const stage = new Konva.Stage({ container, width: outW, height: outH });
  try {
    const layer = new Konva.Layer({ imageSmoothingEnabled: false, scaleX: g.scale, scaleY: g.scale });
    stage.add(layer);
    layer.add(new Konva.Rect({ width: g.designW + 2, height: g.designH + 2, fill: '#fff' }));
    for (const item of doc.items) {
      const node = createNode(item);
      layer.add(node);
      await applyItem(node, item, { cacheFilters: true, pixelRatio: g.scale });
    }
    layer.draw();
    const canvas = layer.toCanvas({ pixelRatio: 1, x: 0, y: 0, width: outW, height: outH });
    const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
    const px = ctx.getImageData(0, 0, outW, outH).data;

    // 1-bit in design orientation
    const mono = new Uint8Array(outW * outH);
    let blackDots = 0;
    for (let i = 0; i < mono.length; i++) {
      const lum = 0.299 * px[i * 4] + 0.587 * px[i * 4 + 1] + 0.114 * px[i * 4 + 2];
      if (lum < 128) {
        mono[i] = 1;
        blackDots++;
      }
    }

    // Preview image
    const prev = document.createElement('canvas');
    prev.width = outW;
    prev.height = outH;
    const pctx = prev.getContext('2d')!;
    const pimg = pctx.createImageData(outW, outH);
    for (let i = 0; i < mono.length; i++) {
      const v = mono[i] ? 0 : 255;
      pimg.data[i * 4] = pimg.data[i * 4 + 1] = pimg.data[i * 4 + 2] = v;
      pimg.data[i * 4 + 3] = 255;
    }
    pctx.putImageData(pimg, 0, 0);

    // Printer orientation. When the design runs along the tape, rotate it 90° clockwise:
    // printer column x (across) / line y (feed) <- design (y, outH - 1 - x).
    const width = g.acrossDots;
    const height = g.feedDots;
    const stride = Math.ceil(width / 8);
    const packed = new Uint8Array(stride * height);
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const on = g.alongTape ? mono[(outH - 1 - x) * outW + y] : mono[y * outW + x];
        if (on) packed[y * stride + (x >> 3)] |= 0x80 >> (x & 7);
      }
    }

    return {
      width,
      height,
      packed,
      previewUrl: prev.toDataURL('image/png'),
      designW: outW,
      designH: outH,
      dpi: media.dpi,
      blackDots,
    };
  } finally {
    stage.destroy();
  }
}

export function toBase64(bytes: Uint8Array): string {
  let s = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    s += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(s);
}
