import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { OptionValues, PrinterDetails, PrinterInfo, PrinterStatus } from './types';

export const listPrinters = () => invoke<PrinterInfo[]>('list_printers');
export const printerDetails = (printerId: string) => invoke<PrinterDetails>('printer_details', { printerId });
export const detect = (printerId: string) => invoke<PrinterStatus>('detect', { printerId });
export const listFonts = () => invoke<string[]>('list_fonts');
export const readTextFile = (path: string) => invoke<string>('read_text_file', { path });
export const writeTextFile = (path: string, contents: string) => invoke<void>('write_text_file', { path, contents });

export function printLabel(req: {
  printerId: string;
  mediaId: string;
  width: number;
  height: number;
  data: string;
  copies: number;
  options: OptionValues;
}) {
  return invoke<void>('print_label', { req });
}

export function onPrintProgress(cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> {
  return listen<{ done: number; total: number }>('print-progress', (e) => cb(e.payload));
}
