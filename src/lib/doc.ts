import { defaultAlongTape } from './geometry';
import type { Item, ItemType, LabelDoc, Media } from './types';

export function newId(): string {
  return Math.random().toString(36).slice(2, 10);
}

export function newDoc(media: Media | undefined): LabelDoc {
  const lengthMm = 50;
  return {
    version: 1,
    mediaId: media?.id ?? '62X1',
    lengthMm,
    alongTape: media ? defaultAlongTape(media, lengthMm) : true,
    autoLength: true,
    items: [],
  };
}

export function parseDoc(json: string): LabelDoc {
  const d = JSON.parse(json);
  if (d?.version !== 1 || !Array.isArray(d.items) || typeof d.mediaId !== 'string') {
    throw new Error('not a Labelfoundry label file');
  }
  return d as LabelDoc;
}

/** A new item of the given type, roughly sized for a design area of `w` × `h` dots. */
export function newItem(type: ItemType, w: number, h: number, fontFamily: string): Item {
  const base = { id: newId(), x: 0, y: 0, rotation: 0 };
  const short = Math.min(w, h);
  switch (type) {
    case 'text': {
      // ~40% of the short side as cap height, in points
      const pt = Math.max(6, Math.round((short * 0.4 * 72) / 300));
      return {
        ...base,
        type,
        text: 'Text',
        fontFamily,
        fontSizePt: Math.min(pt, 48),
        bold: false,
        italic: false,
        underline: false,
        align: 'left',
        lineHeight: 1.1,
        width: Math.round(w * 0.6),
        autoWidth: true,
      };
    }
    case 'qr':
      return { ...base, type, data: 'https://example.com', ecc: 'M', size: Math.round(short * 0.8) };
    case 'barcode':
      return {
        ...base,
        type,
        data: '123456789012',
        format: 'CODE128',
        module: 2,
        barHeight: Math.round(short * 0.45),
        showText: true,
      };
    case 'image':
      return { ...base, type, src: '', width: 200, height: 200, mode: 'dither', threshold: 128, invert: false };
    case 'rect':
      return { ...base, type, width: Math.round(w * 0.5), height: Math.round(h * 0.5), strokeWidth: 6, filled: false, radius: 0 };
    case 'ellipse':
      return { ...base, type, width: Math.round(short * 0.6), height: Math.round(short * 0.6), strokeWidth: 6, filled: false };
    case 'line':
      return { ...base, type, width: Math.round(w * 0.6), strokeWidth: 6 };
  }
}

export const ITEM_LABELS: Record<ItemType, string> = {
  text: 'Text',
  qr: 'QR code',
  barcode: 'Barcode',
  image: 'Image',
  rect: 'Rectangle',
  ellipse: 'Ellipse',
  line: 'Line',
};
