export type MediaKind = 'continuous' | 'die_cut' | 'round';

/** A label size a printer supports. Dot values are at the printer's `dpi`. */
export interface Media {
  id: string;
  name: string;
  group: string;
  kind: MediaKind;
  dpi: number;
  width_mm: number;
  length_mm: number;
  printable_width: number;
  printable_length: number;
  border_across: number;
  border_feed: number;
  min_length: number;
  max_length: number;
}

export interface PrinterInfo {
  id: string;
  driver: string;
  name: string;
  detail: string;
  can_detect: boolean;
}

export interface PrinterStatus {
  model: string;
  media_id: string | null;
  media_name: string | null;
  errors: string[];
}

export interface Choice {
  value: string;
  label: string;
}

export type OptionSpec = { key: string; label: string; requires?: string } & (
  | { type: 'bool'; default: boolean }
  | { type: 'int'; min: number; max: number; default: number }
  | { type: 'choice'; choices: Choice[]; default: string }
);

export type OptionValues = Record<string, boolean | number | string>;

export interface PrinterDetails {
  media: Media[];
  options: OptionSpec[];
}

interface Base {
  id: string;
  x: number; // design dots
  y: number;
  rotation: number;
  locked?: boolean;
}

export interface TextItem extends Base {
  type: 'text';
  text: string;
  fontFamily: string;
  fontSizePt: number;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  align: 'left' | 'center' | 'right';
  lineHeight: number;
  /** Box width in design dots; ignored while `autoWidth` is on. */
  width: number;
  /** Size the box to its text (no wrapping). */
  autoWidth?: boolean;
}

export interface QrItem extends Base {
  type: 'qr';
  data: string;
  ecc: 'L' | 'M' | 'Q' | 'H';
  size: number;
}

export type BarcodeFormat = 'CODE128' | 'CODE39' | 'EAN13' | 'EAN8' | 'UPC' | 'ITF14' | 'codabar';

export interface BarcodeItem extends Base {
  type: 'barcode';
  data: string;
  format: BarcodeFormat;
  module: number; // narrow bar width in dots
  barHeight: number; // dots
  showText: boolean;
}

export interface ImageItem extends Base {
  type: 'image';
  src: string; // data URL
  width: number;
  height: number;
  mode: 'dither' | 'threshold' | 'adaptive';
  threshold: number; // 0..255
  invert: boolean;
}

export interface RectItem extends Base {
  type: 'rect';
  width: number;
  height: number;
  strokeWidth: number;
  filled: boolean;
  radius: number;
}

export interface EllipseItem extends Base {
  type: 'ellipse';
  width: number;
  height: number;
  strokeWidth: number;
  filled: boolean;
}

export interface LineItem extends Base {
  type: 'line';
  width: number;
  strokeWidth: number;
}

export type Item = TextItem | QrItem | BarcodeItem | ImageItem | RectItem | EllipseItem | LineItem;
export type ItemType = Item['type'];

export interface LabelDoc {
  version: 1;
  mediaId: string;
  /** Size of the media the label was designed for, to find a match on other printers. */
  mediaHint?: { kind: MediaKind; widthMm: number; lengthMm: number };
  /** Total label length in mm, continuous tape only. */
  lengthMm: number;
  /** true: the design's horizontal axis runs along the tape (feed direction). */
  alongTape: boolean;
  /** Continuous tape: size the label length to its content. */
  autoLength?: boolean;
  items: Item[];
}
