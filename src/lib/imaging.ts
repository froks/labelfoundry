/**
 * Image processing for 1-bit label printing: resampling, choosing a conversion mode and
 * converting to black and white.
 */

export type MonoMode = 'dither' | 'threshold' | 'adaptive';

type Source = HTMLImageElement | HTMLCanvasElement;

const sizeOf = (s: Source) =>
  s instanceof HTMLImageElement ? [s.naturalWidth, s.naturalHeight] : [s.width, s.height];

function canvas(w: number, h: number) {
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(w));
  c.height = Math.max(1, Math.round(h));
  return c;
}

/**
 * Scale an image to `w` × `h` pixels with good quality. Plain canvas scaling samples only a
 * few source pixels per target pixel, so thin lines and small text break up when shrinking.
 * Halving in steps averages every source pixel, like area resampling.
 */
export function resample(src: Source, w: number, h: number): HTMLCanvasElement {
  let cur: Source = src;
  let [cw, ch] = sizeOf(src);
  const tw = Math.max(1, Math.round(w));
  const th = Math.max(1, Math.round(h));
  while (cw >= tw * 2 && ch >= th * 2) {
    const next = canvas(cw / 2, ch / 2);
    const x = next.getContext('2d')!;
    x.imageSmoothingQuality = 'high';
    x.drawImage(cur, 0, 0, next.width, next.height);
    cur = next;
    [cw, ch] = [next.width, next.height];
  }
  const out = canvas(tw, th);
  const x = out.getContext('2d')!;
  // Exact multiples (e.g. a screenshot shown 1:1 or 2:1) stay pixel-sharp.
  x.imageSmoothingEnabled = !(tw % cw === 0 && th % ch === 0);
  x.imageSmoothingQuality = 'high';
  x.drawImage(cur, 0, 0, tw, th);
  return out;
}

/** Perceived brightness 0..255 per pixel, transparent areas counting as white paper. */
export function luminance(data: Uint8ClampedArray, invert = false): Float32Array {
  const n = data.length / 4;
  const lum = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const a = data[i * 4 + 3] / 255;
    const l = (0.299 * data[i * 4] + 0.587 * data[i * 4 + 1] + 0.114 * data[i * 4 + 2]) * a + 255 * (1 - a);
    lum[i] = invert ? 255 - l : l;
  }
  return lum;
}

/** Otsu's method: the threshold that best separates dark from light pixels. */
export function otsuThreshold(lum: Float32Array): number {
  const hist = new Array<number>(256).fill(0);
  for (const v of lum) hist[Math.max(0, Math.min(255, Math.round(v)))]++;
  let sum = 0;
  for (let t = 0; t < 256; t++) sum += t * hist[t];
  let sumB = 0;
  let wB = 0;
  let best = -1;
  let threshold = 128;
  for (let t = 0; t < 256; t++) {
    wB += hist[t];
    if (!wB) continue;
    const wF = lum.length - wB;
    if (!wF) break;
    sumB += t * hist[t];
    const between = wB * wF * (sumB / wB - (sum - sumB) / wF) ** 2;
    if (between > best) {
      best = between;
      threshold = t;
    }
  }
  // Otsu's split sits at the top of the dark class; the cut goes just above it.
  return Math.max(10, Math.min(245, threshold + 1));
}

/**
 * Convert to black (true) / white (false) per pixel.
 *
 * - `threshold`: darker than `threshold` is black. Good for logos and line art.
 * - `dither`: Floyd–Steinberg error diffusion. Good for photos.
 * - `adaptive`: darker than its surroundings is black, so anti-aliased and grey text, thin
 *   borders and light UI elements survive. Good for screenshots. Areas darker than
 *   `threshold / 2` stay black, so dark buttons and icons keep their fill.
 */
export function toMono(lum: Float32Array, width: number, height: number, mode: MonoMode, threshold: number): Uint8Array {
  const out = new Uint8Array(width * height);
  if (mode === 'adaptive') {
    // local mean over a (2r+1)² window via an integral image; r ≈ 0.7 mm at 300 dpi
    const r = 8;
    const k = 12;
    const W = width + 1;
    const sat = new Float64Array(W * (height + 1));
    for (let y = 0; y < height; y++) {
      let row = 0;
      for (let x = 0; x < width; x++) {
        row += lum[y * width + x];
        sat[(y + 1) * W + x + 1] = sat[y * W + x + 1] + row;
      }
    }
    const dark = threshold / 2;
    for (let y = 0; y < height; y++) {
      const y0 = Math.max(0, y - r);
      const y1 = Math.min(height, y + r + 1);
      for (let x = 0; x < width; x++) {
        const x0 = Math.max(0, x - r);
        const x1 = Math.min(width, x + r + 1);
        const mean = (sat[y1 * W + x1] - sat[y0 * W + x1] - sat[y1 * W + x0] + sat[y0 * W + x0]) / ((x1 - x0) * (y1 - y0));
        const l = lum[y * width + x];
        out[y * width + x] = l < mean - k || l < dark ? 1 : 0;
      }
    }
    return out;
  }
  const l = mode === 'dither' ? Float32Array.from(lum) : lum;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      const black = l[i] < threshold;
      out[i] = black ? 1 : 0;
      if (mode === 'dither') {
        const err = l[i] - (black ? 0 : 255);
        if (x + 1 < width) l[i + 1] += (err * 7) / 16;
        if (y + 1 < height) {
          if (x > 0) l[i + width - 1] += (err * 3) / 16;
          l[i + width] += (err * 5) / 16;
          if (x + 1 < width) l[i + width + 1] += err / 16;
        }
      }
    }
  }
  return out;
}

/**
 * Pick a conversion for a new image. Photos (many different colours) are dithered.
 * Graphics with flat colours are screenshots (`adaptive`) when pasted, logos (`threshold`)
 * when loaded from a file. The threshold is chosen automatically.
 */
export function analyseImage(src: Source, fromClipboard: boolean): { mode: MonoMode; threshold: number } {
  // A small copy is plenty for statistics.
  const [w, h] = sizeOf(src);
  const k = Math.min(1, 400 / Math.max(w, h));
  const small = resample(src, w * k, h * k);
  const { data } = small.getContext('2d')!.getImageData(0, 0, small.width, small.height);
  const lum = luminance(data);
  const threshold = otsuThreshold(lum);
  // share of pixels in the most common colour (quantised to 4 bits per channel)
  const counts = new Map<number, number>();
  let top = 0;
  for (let i = 0; i < data.length; i += 4) {
    const key = data[i + 3] < 128 ? -1 : ((data[i] >> 4) << 8) | ((data[i + 1] >> 4) << 4) | (data[i + 2] >> 4);
    const c = (counts.get(key) ?? 0) + 1;
    counts.set(key, c);
    if (c > top) top = c;
  }
  const photo = top / lum.length < 0.25;
  if (photo) return { mode: 'dither', threshold: 128 };
  return { mode: fromClipboard ? 'adaptive' : 'threshold', threshold };
}
