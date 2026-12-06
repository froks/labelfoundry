import type { LabelDoc, Media } from './types';

/** Documents are designed on a fixed 300 dpi grid ("design dots"), whatever the printer. */
export const DESIGN_DPI = 300;
export const DOTS_PER_MM = DESIGN_DPI / 25.4;
export const PT_TO_DOTS = DESIGN_DPI / 72;

export const mmToDots = (mm: number) => Math.round(mm * DOTS_PER_MM);
export const dotsToMm = (d: number) => d / DOTS_PER_MM;

export interface Geometry {
  /** Printable design area in design dots (what the user draws on). */
  designW: number;
  designH: number;
  /** Printer orientation in printer dots: across the tape and along it. */
  acrossDots: number;
  feedDots: number;
  /** Printer dots per design dot. */
  scale: number;
  alongTape: boolean;
  /** Unprintable label border around the design area, in design dots. */
  padX: number;
  padY: number;
  continuous: boolean;
  round: boolean;
}

/** Printable length along the tape in printer dots. `lengthMm` is the total label length. */
export function feedDotsFor(media: Media, lengthMm: number): number {
  if (media.kind !== 'continuous') return media.printable_length;
  const d = Math.round((lengthMm * media.dpi) / 25.4) - 2 * media.border_feed;
  return Math.min(media.max_length, Math.max(media.min_length, d));
}

/** Allowed total label length range in mm for continuous media. */
export function lengthRangeMm(media: Media): [number, number] {
  const mm = (d: number) => ((d + 2 * media.border_feed) * 25.4) / media.dpi;
  return [Math.ceil(mm(media.min_length)), Math.floor(mm(media.max_length))];
}

/**
 * Total continuous label length in mm whose printable part fits `designLen` design dots,
 * clamped to what the medium allows. Rounded up to 0.1 mm so nothing gets cut off.
 */
export function lengthMmForDesign(media: Media, designLen: number): number {
  const dots = Math.round((designLen * media.dpi) / DESIGN_DPI);
  const clamped = Math.min(media.max_length, Math.max(media.min_length, dots));
  return Math.ceil((((clamped + 2 * media.border_feed) * 25.4) / media.dpi) * 10) / 10;
}

/** Sensible orientation for a medium: the long side horizontal. */
export function defaultAlongTape(media: Media, lengthMm: number): boolean {
  if (media.kind === 'continuous') return true;
  return feedDotsFor(media, lengthMm) > media.printable_width;
}

export function geometry(media: Media, doc: LabelDoc): Geometry {
  const scale = media.dpi / DESIGN_DPI;
  const toDesign = (d: number) => Math.round(d / scale);
  const acrossDots = media.printable_width;
  const feedDots = feedDotsFor(media, doc.lengthMm);
  const acrossPad = toDesign(media.border_across);
  const feedPad = toDesign(media.border_feed);
  const along = doc.alongTape;
  return {
    designW: toDesign(along ? feedDots : acrossDots),
    designH: toDesign(along ? acrossDots : feedDots),
    acrossDots,
    feedDots,
    scale,
    alongTape: along,
    padX: along ? feedPad : acrossPad,
    padY: along ? acrossPad : feedPad,
    continuous: media.kind === 'continuous',
    round: media.kind === 'round',
  };
}

/** Best equivalent of `hint` in another printer's media list. */
export function matchMedia(
  media: Media[],
  hint: { kind: string; widthMm: number; lengthMm: number } | undefined,
): Media | undefined {
  if (!hint) return undefined;
  let best: Media | undefined;
  let bestScore = Infinity;
  for (const m of media) {
    if ((m.kind === 'continuous') !== (hint.kind === 'continuous')) continue;
    const score = Math.abs(m.width_mm - hint.widthMm) + (hint.kind === 'continuous' ? 0 : Math.abs(m.length_mm - hint.lengthMm));
    if (score < bestScore) {
      best = m;
      bestScore = score;
    }
  }
  return bestScore <= 3 ? best : undefined;
}
