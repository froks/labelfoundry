<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { open as openDialog, save as saveDialog, ask } from '@tauri-apps/plugin-dialog';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import * as api from '#lib/api.ts';
  import { Editor } from '#lib/editor.ts';
  import {
    geometry,
    defaultAlongTape,
    dotsToMm,
    mmToDots,
    DOTS_PER_MM,
    lengthRangeMm,
    lengthMmForDesign,
    matchMedia,
  } from '#lib/geometry.ts';
  import { newDoc, newItem, newId, parseDoc, ITEM_LABELS } from '#lib/doc.ts';
  import { snapQrSize } from '#lib/nodes.ts';
  import { analyseImage, resample } from '#lib/imaging.ts';
  import { renderLabel, toBase64, type RenderedLabel } from '#lib/render.ts';
  import Properties from '#lib/components/Properties.svelte';
  import NumField from '#lib/components/NumField.svelte';
  import ContextMenu, { type MenuEntry } from '#lib/components/ContextMenu.svelte';
  import type {
    Item,
    ItemType,
    LabelDoc,
    Media,
    OptionSpec,
    OptionValues,
    PrinterInfo,
    PrinterStatus,
    QrItem,
  } from '#lib/types.ts';

  // ------------------------------------------------------------ state

  function stored<T>(key: string, fallback: T): T {
    try {
      const v = localStorage.getItem(key);
      return v ? (JSON.parse(v) as T) : fallback;
    } catch {
      return fallback;
    }
  }

  let printers = $state<PrinterInfo[]>([]);
  let printerId = $state<string | null>(stored('lf.printer', null));
  let media = $state<Media[]>([]);
  let options = $state<OptionSpec[]>([]);
  let optionValues = $state<OptionValues>({});
  let copies = $state(1);
  let loadingPrinter = $state(false);

  let fonts = $state<string[]>([]);
  let doc = $state<LabelDoc>(newDoc(undefined));
  let selectedId = $state<string | null>(null);
  let filePath = $state<string | null>(null);
  let dirty = $state(false);

  let status = $state<PrinterStatus | null>(null);
  let detectError = $state<string | null>(null);
  let detecting = $state(false);

  let printing = $state(false);
  let progress = $state<{ done: number; total: number } | null>(null);
  let message = $state<{ kind: 'ok' | 'error' | 'info'; text: string } | null>(null);
  let preview = $state<RenderedLabel | null>(null);
  let zoom = $state(1);

  let canvasEl: HTMLDivElement;
  let fileInput: HTMLInputElement;
  let textArea = $state<HTMLTextAreaElement | null>(null);
  let editor = $state.raw<Editor | null>(null);
  let imageTarget: string | null = null; // item id when replacing an image
  let clipboard: Item | null = null;

  const printer = $derived(printers.find((p) => p.id === printerId) ?? null);
  const currentMedia = $derived(media.find((m) => m.id === doc.mediaId));
  const geom = $derived(currentMedia ? geometry(currentMedia, doc) : null);
  const selected = $derived(doc.items.find((i) => i.id === selectedId) ?? null);
  const loadedMedia = $derived(status?.media_id ? (media.find((m) => m.id === status!.media_id) ?? null) : null);
  const mismatch = $derived(!!loadedMedia && loadedMedia.id !== doc.mediaId);
  const groups = $derived.by(() => {
    const out: { label: string; items: Media[] }[] = [];
    for (const m of media) {
      let g = out.find((x) => x.label === m.group);
      if (!g) out.push((g = { label: m.group, items: [] }));
      g.items.push(m);
    }
    return out;
  });
  const lengthRange = $derived(currentMedia?.kind === 'continuous' ? lengthRangeMm(currentMedia) : null);
  const autoLength = $derived(currentMedia?.kind === 'continuous' && !!doc.autoLength);
  const defaultFont = $derived(
    ['Noto Sans', 'DejaVu Sans', 'Ubuntu', 'Liberation Sans', 'Cantarell'].find((f) => fonts.includes(f)) ?? 'sans-serif',
  );
  const fileName = $derived(filePath ? filePath.split('/').pop() : 'Untitled');

  $effect(() => localStorage.setItem('lf.printer', JSON.stringify(printerId)));
  $effect(() => {
    if (printerId) localStorage.setItem(`lf.opts.${printerId}`, JSON.stringify({ copies, values: optionValues }));
  });
  $effect(() => {
    getCurrentWindow()
      .setTitle(`${dirty ? '• ' : ''}${fileName} — Labelfoundry`)
      .catch(() => {});
  });

  // Autosave the working document so a restart picks up where you left off.
  let autosaveTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const snap = JSON.stringify({ doc: $state.snapshot(doc), filePath, dirty });
    clearTimeout(autosaveTimer);
    autosaveTimer = setTimeout(() => {
      try {
        localStorage.setItem('lf.autosave', snap);
      } catch {
        /* quota exceeded (large images): skip */
      }
    }, 400);
  });

  // Keep the canvas in sync with the document.
  $effect(() => {
    if (editor && geom) editor.setGeometry(geom);
  });
  $effect(() => {
    const items = $state.snapshot(doc.items) as Item[];
    editor?.sync(items).then(updateAutoLength);
  });
  $effect(() => {
    // re-evaluate when auto length, orientation or media change
    void [autoLength, doc.alongTape, currentMedia];
    untrack(updateAutoLength);
  });

  // ------------------------------------------------------------ auto length

  const AUTO_GAP = mmToDots(2); // default leading gap and gap between appended objects
  let autoLengthSeq = 0;

  /** Continuous tape with auto length: fit the label length to the content. */
  async function updateAutoLength() {
    if (!editor || !autoLength || !currentMedia) return;
    const seq = ++autoLengthSeq;
    const b = await editor.contentBounds();
    if (seq !== autoLengthSeq || !autoLength || !currentMedia) return;
    let len = 0;
    if (b) {
      const lo = doc.alongTape ? b.minX : b.minY;
      const hi = doc.alongTape ? b.maxX : b.maxY;
      // trailing gap mirrors the leading one, so the content looks centred
      len = hi + Math.max(0, lo);
    }
    const mm = lengthMmForDesign(currentMedia, len);
    if (Math.abs(mm - doc.lengthMm) >= 0.05) doc.lengthMm = mm;
  }
  $effect(() => {
    editor?.select(selectedId);
  });

  // ------------------------------------------------------------ undo

  let undoStack: string[] = [];
  let redoStack: string[] = [];
  let undoCount = $state(0);
  let redoCount = $state(0);
  let lastKey = '';
  let lastTime = 0;

  function checkpoint(key = '') {
    const now = Date.now();
    if (key && key === lastKey && now - lastTime < 1200) {
      lastTime = now;
      return;
    }
    undoStack.push(JSON.stringify($state.snapshot(doc)));
    if (undoStack.length > 200) undoStack.shift();
    redoStack = [];
    lastKey = key;
    lastTime = now;
    dirty = true;
    undoCount = undoStack.length;
    redoCount = 0;
  }

  function restore(from: string[], to: string[]) {
    const s = from.pop();
    if (!s) return;
    to.push(JSON.stringify($state.snapshot(doc)));
    doc = JSON.parse(s);
    if (selectedId && !doc.items.some((i) => i.id === selectedId)) selectedId = null;
    lastKey = '';
    dirty = true;
    undoCount = undoStack.length;
    redoCount = redoStack.length;
  }
  const undo = () => restore(undoStack, redoStack);
  const redo = () => restore(redoStack, undoStack);

  function resetHistory() {
    undoStack = [];
    redoStack = [];
    undoCount = redoCount = 0;
    lastKey = '';
  }

  // ------------------------------------------------------------ items

  const LOCKED_HINT = 'This object is locked. Right-click it and choose Unlock, or untick “Locked”, to change it.';

  /** True (and tells the user) if `item` is locked and must not be changed. */
  function refuseLocked(item: Item | null | undefined): boolean {
    if (!item?.locked) return false;
    message = { kind: 'info', text: LOCKED_HINT };
    return true;
  }

  function updateItem(id: string, patch: Partial<Item>, key = '') {
    const item = doc.items.find((i) => i.id === id);
    if (!item) return;
    // a locked object only accepts being unlocked
    if (item.locked && Object.keys(patch).some((k) => k !== 'locked')) return void refuseLocked(item);
    checkpoint(key ? `${key}:${id}` : '');
    if (item.type === 'text' && item.autoWidth && 'autoWidth' in patch && !patch.autoWidth && !('width' in patch)) {
      // freeze the box at the width the text currently has
      const w = editor?.nodeWidth(id);
      if (w) (patch as Partial<Item> & { width: number }).width = Math.ceil(w);
    }
    if (item.type === 'qr' && 'size' in patch) {
      (patch as Partial<QrItem>).size = snapQrSize({ ...item, ...(patch as Partial<QrItem>) });
    }
    Object.assign(item, patch);
  }

  /** Add an object. `at` puts its top-left corner there (design dots), e.g. from the context
   *  menu; otherwise it's centred, or appended after the content with auto length. */
  async function addItem(type: ItemType, extra: Partial<Item> = {}, at?: { x: number; y: number }) {
    if (!geom || !editor) return;
    const auto = autoLength;
    const g = geom;
    // With auto length the current length says nothing; size new objects by the tape width.
    const across = g.alongTape ? g.designH : g.designW;
    const w = auto && g.alongTape ? across * 2 : g.designW;
    const h = auto && !g.alongTape ? across * 2 : g.designH;
    const existing = auto ? await editor.contentBounds() : null;
    const item = { ...newItem(type, w, h, defaultFont), ...extra } as Item;
    if (item.type === 'qr') item.size = snapQrSize(item);
    checkpoint();
    doc.items.push(item);
    selectedId = item.id;
    // Position it once we know its rendered size.
    await tick();
    await editor.sync($state.snapshot(doc.items) as Item[]);
    const size = editor.measure(item.id);
    const live = doc.items.find((i) => i.id === item.id);
    if (live && at) {
      // at the pointer, but kept on the label (auto length grows it along the tape anyway)
      const fit = (v: number, room: number, grows: boolean) =>
        grows || !size ? v : Math.max(0, Math.min(v, room));
      live.x = Math.round(fit(at.x, g.designW - (size?.width ?? 0), auto && g.alongTape));
      live.y = Math.round(fit(at.y, g.designH - (size?.height ?? 0), auto && !g.alongTape));
    } else if (size && live) {
      if (auto) {
        // append after the existing content along the tape, centred across it
        const start = existing ? (g.alongTape ? existing.maxX : existing.maxY) + AUTO_GAP : AUTO_GAP;
        if (g.alongTape) {
          live.x = Math.round(start);
          live.y = Math.round((g.designH - size.height) / 2);
        } else {
          live.x = Math.round((g.designW - size.width) / 2);
          live.y = Math.round(start);
        }
      } else {
        live.x = Math.round((g.designW - size.width) / 2);
        live.y = Math.round((g.designH - size.height) / 2);
      }
    }
    if (type === 'text' && !('text' in extra)) {
      await tick();
      await editor.sync($state.snapshot(doc.items) as Item[]);
      await editText(item.id, true);
    }
  }

  let imageAt: { x: number; y: number } | undefined;

  function pickImage(replaceId: string | null = null, at?: { x: number; y: number }) {
    imageTarget = replaceId;
    imageAt = at;
    fileInput.value = '';
    fileInput.click();
  }

  async function onImageFile(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    const src = await new Promise<string>((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(r.result as string);
      r.onerror = () => reject(r.error);
      r.readAsDataURL(file);
    });
    await placeImage(src, 'file', imageTarget, imageAt);
  }

  /** Larger images are scaled down before they're stored: more pixels than this never reach
   *  the printer, and they bloat label files and the autosave. */
  const MAX_IMAGE_PX = 2400;

  /** Add an image from a data URL, or put it into the image item `replaceId`. */
  async function placeImage(
    src: string,
    origin: 'file' | 'clipboard',
    replaceId: string | null = null,
    at?: { x: number; y: number },
  ) {
    if (!geom) return;
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const i = new Image();
      i.onload = () => resolve(i);
      i.onerror = () => reject(new Error('unsupported image'));
      i.src = src;
    }).catch((err) => {
      message = { kind: 'error', text: String(err) };
      return null;
    });
    if (!img) return;
    const nw = img.naturalWidth;
    const nh = img.naturalHeight;
    const big = Math.max(nw, nh);
    if (big > MAX_IMAGE_PX && !src.startsWith('data:image/svg')) {
      const k = MAX_IMAGE_PX / big;
      src = resample(img, nw * k, nh * k).toDataURL('image/png');
    }
    if (replaceId) {
      const old = doc.items.find((i) => i.id === replaceId);
      if (old && old.type === 'image') {
        // keep the box height, follow the new aspect ratio
        const w = Math.round((old.height * nw) / nh);
        updateItem(old.id, { src, width: w } as Partial<Item>);
      }
      return;
    }
    // One image pixel per printer dot when it fits (sharpest, e.g. for screenshots), otherwise
    // scaled to the printable area; with auto length only the tape width limits the size.
    const g = geom;
    const fitW = autoLength && g.alongTape ? Infinity : g.designW;
    const fitH = autoLength && !g.alongTape ? Infinity : g.designH;
    const s = Math.min(1, fitW / nw, fitH / nh);
    const width = Math.max(4, Math.round(nw * s));
    const height = Math.max(4, Math.round(nh * s));
    const { mode, threshold } = analyseImage(img, origin === 'clipboard');
    await addItem('image', { src, width, height, mode, threshold } as Partial<Item>, at);
  }

  // ------------------------------------------------------------ clipboard

  /** Objects copied here go to the system clipboard as JSON with this marker, so they can be
   *  pasted into another label or window. */
  const CLIP_MARK = 'labelfoundry/item';

  async function copySelected() {
    if (!selected) return;
    const item = $state.snapshot(selected) as Item;
    clipboard = item;
    // If this fails, paste falls back to the in-app copy.
    await api.clipboardWriteText(JSON.stringify({ [CLIP_MARK]: 1, item })).catch(() => {});
  }

  function copiedItem(text: string): Item | null {
    if (!text.includes(CLIP_MARK)) return null;
    try {
      const v = JSON.parse(text);
      return v?.[CLIP_MARK] === 1 && v.item?.type in ITEM_LABELS ? (v.item as Item) : null;
    } catch {
      return null;
    }
  }

  /** Paste from the system clipboard: an image becomes an image object, text a text object,
   *  and objects copied in Labelfoundry are pasted as they were. */
  async function paste(at?: { x: number; y: number }) {
    let c: api.ClipboardContent | null = null;
    try {
      c = await api.clipboardRead();
    } catch (err) {
      if (!clipboard) message = { kind: 'error', text: `Could not read the clipboard: ${err}` };
    }
    if (c?.kind === 'image') return placeImage(c.dataUrl, 'clipboard', null, at);
    if (c?.kind === 'text') {
      const item = copiedItem(c.text);
      if (item) return duplicate(item, at);
      return addItem('text', { text: c.text.replace(/\r\n?/g, '\n').trim() } as Partial<Item>, at);
    }
    if (clipboard) duplicate(clipboard, at);
  }

  async function cutSelected() {
    if (refuseLocked(selected)) return;
    await copySelected();
    deleteSelected();
  }

  // ------------------------------------------------------------ context menu

  let menu = $state<{ x: number; y: number; entries: MenuEntry[] } | null>(null);

  /** Edit a text object in place on the canvas. */
  async function editText(id: string, selectAll = false) {
    selectedId = id;
    if (refuseLocked(doc.items.find((i) => i.id === id))) return;
    await tick();
    editor?.editText(
      id,
      {
        onInput: (text) => updateItem(id, { text } as Partial<Item>, 'text'),
        // empty text is invisible: remove it, like other editors do
        onDone: () => {
          const it = doc.items.find((i) => i.id === id);
          if (it?.type === 'text' && !it.text.trim()) {
            doc.items = doc.items.filter((i) => i.id !== id);
            if (selectedId === id) selectedId = null;
          }
        },
      },
      selectAll,
    );
  }

  function openMenu(id: string | null, at: { x: number; y: number }, client: { x: number; y: number }) {
    const item = id ? doc.items.find((i) => i.id === id) : undefined;
    const entries: MenuEntry[] = item
      ? [
          { label: 'Cut', shortcut: 'Ctrl+X', disabled: item.locked, action: cutSelected },
          { label: 'Copy', shortcut: 'Ctrl+C', action: copySelected },
          { label: 'Paste', shortcut: 'Ctrl+V', action: () => paste() },
          { label: 'Duplicate', shortcut: 'Ctrl+D', action: () => duplicate() },
          'separator',
          ...(item.type === 'text' ? [{ label: 'Edit text', disabled: item.locked, action: () => editText(item.id) }] : []),
          ...(item.type === 'image' ? [{ label: 'Replace image…', disabled: item.locked, action: () => pickImage(item.id) }] : []),
          { label: 'Bring to front', disabled: item.locked, action: () => reorder(true) },
          { label: 'Send to back', disabled: item.locked, action: () => reorder(false) },
          { label: item.locked ? 'Unlock' : 'Lock', action: () => updateItem(item.id, { locked: !item.locked }) },
          'separator',
          { label: 'Delete', shortcut: 'Del', danger: true, disabled: item.locked, action: deleteSelected },
        ]
      : [
          { label: 'Paste here', shortcut: 'Ctrl+V', action: () => paste(at) },
          'separator',
          ...TOOLS.map((t) => ({
            label: `Add ${t.type === 'qr' ? 'QR code' : ITEM_LABELS[t.type].toLowerCase()} here${t.type === 'image' ? '…' : ''}`,
            action: () => (t.type === 'image' ? pickImage(null, at) : addItem(t.type, {}, at)),
          })),
          'separator',
          { label: 'Undo', shortcut: 'Ctrl+Z', disabled: !undoCount, action: undo },
          { label: 'Redo', shortcut: 'Ctrl+Shift+Z', disabled: !redoCount, action: redo },
          { label: 'Zoom to fit', shortcut: 'Ctrl+0', action: () => editor?.fit() },
        ];
    menu = { x: client.x, y: client.y, entries };
  }

  /** The webview's own menu (Back, Reload, …) makes no sense here; text fields keep theirs.
   *  Dev builds keep it everywhere for "Inspect Element". */
  function onWindowContextMenu(e: MouseEvent) {
    if (import.meta.env.DEV) return;
    if (!(e.target as HTMLElement).closest('input, textarea, [contenteditable]')) e.preventDefault();
  }

  function deleteSelected() {
    if (!selectedId || refuseLocked(selected)) return;
    checkpoint();
    doc.items = doc.items.filter((i) => i.id !== selectedId);
    selectedId = null;
  }

  function duplicate(item: Item | null = selected, at?: { x: number; y: number }) {
    if (!item) return;
    checkpoint();
    const pos = at ?? { x: item.x + 24, y: item.y + 24 };
    const copy = { ...$state.snapshot(item), id: newId(), ...pos, locked: false } as Item;
    doc.items.push(copy);
    selectedId = copy.id;
  }

  function reorder(toFront: boolean) {
    const idx = doc.items.findIndex((i) => i.id === selectedId);
    if (idx < 0 || refuseLocked(doc.items[idx])) return;
    checkpoint();
    const [it] = doc.items.splice(idx, 1);
    if (toFront) doc.items.push(it);
    else doc.items.unshift(it);
  }

  function nudge(dx: number, dy: number) {
    if (!selected || refuseLocked(selected)) return;
    updateItem(selected.id, { x: selected.x + dx, y: selected.y + dy }, 'nudge');
  }

  // ------------------------------------------------------------ printer & media

  function hintFor(m: Media) {
    return { kind: m.kind, widthMm: m.width_mm, lengthMm: m.length_mm };
  }

  function setMedia(id: string, record = true) {
    const m = media.find((x) => x.id === id);
    if (!m) return;
    if (id === doc.mediaId) {
      doc.mediaHint = hintFor(m);
      return;
    }
    if (record) checkpoint();
    doc.mediaId = id;
    doc.mediaHint = hintFor(m);
    doc.alongTape = defaultAlongTape(m, doc.lengthMm);
  }

  /** Make sure the document uses a medium this printer has, keeping its size if possible. */
  function adoptMedia() {
    if (!media.length || media.some((m) => m.id === doc.mediaId)) {
      if (currentMedia) doc.mediaHint = hintFor(currentMedia);
      return;
    }
    const matched = matchMedia(media, doc.mediaHint);
    const m = matched ?? media[0];
    doc.mediaId = m.id;
    doc.mediaHint = hintFor(m);
    // An equivalent size keeps the user's orientation; a different size gets the default one.
    if (!matched) doc.alongTape = defaultAlongTape(m, doc.lengthMm);
  }

  function rotateLabel() {
    checkpoint();
    doc.alongTape = !doc.alongTape;
  }

  function defaultsFor(opts: OptionSpec[]): OptionValues {
    return Object.fromEntries(opts.map((o) => [o.key, o.default]));
  }

  async function refreshPrinters() {
    try {
      printers = await api.listPrinters();
    } catch (e) {
      printers = [];
      message = { kind: 'error', text: `Could not list printers: ${e}` };
    }
    if (!printers.some((p) => p.id === printerId)) {
      printerId = (printers.find((p) => p.can_detect && p.driver !== 'cups') ?? printers[0])?.id ?? null;
    }
  }

  async function selectPrinter(id: string | null, applyDetected: boolean) {
    printerId = id;
    status = null;
    detectError = null;
    if (!id) {
      media = [];
      options = [];
      return;
    }
    loadingPrinter = true;
    try {
      const d = await api.printerDetails(id);
      if (printerId !== id) return; // switched again meanwhile
      media = d.media;
      options = d.options;
      const saved = stored<{ copies?: number; values?: OptionValues }>(`lf.opts.${id}`, {});
      copies = saved.copies ?? 1;
      const defaults = defaultsFor(d.options);
      optionValues = Object.fromEntries(
        Object.entries(defaults).map(([k, v]) => [k, saved.values && k in saved.values ? saved.values[k] : v]),
      );
      adoptMedia();
    } catch (e) {
      media = [];
      options = [];
      detectError = String(e);
      return;
    } finally {
      loadingPrinter = false;
    }
    if (printer?.can_detect) await runDetect(applyDetected);
  }

  async function runDetect(apply: boolean) {
    if (!printerId) return;
    detecting = true;
    detectError = null;
    try {
      const s = await api.detect(printerId);
      status = s;
      if (s.errors.length) detectError = s.errors.join(', ');
      if (apply && s.media_id) setMedia(s.media_id);
    } catch (e) {
      status = null;
      detectError = String(e);
    } finally {
      detecting = false;
    }
  }

  function optionEnabled(o: OptionSpec) {
    return !o.requires || optionValues[o.requires] === true;
  }

  // ------------------------------------------------------------ print

  async function showPreview() {
    if (!currentMedia) return;
    try {
      preview = await renderLabel($state.snapshot(doc) as LabelDoc, currentMedia);
    } catch (e) {
      message = { kind: 'error', text: `Rendering failed: ${e}` };
    }
  }

  async function print() {
    if (!currentMedia || !printer || printing) return;
    printing = true;
    message = null;
    progress = { done: 0, total: copies };
    try {
      const r = await renderLabel($state.snapshot(doc) as LabelDoc, currentMedia);
      // Only send options that apply (e.g. no "cut every" without auto cut).
      const opts = Object.fromEntries(
        options.filter(optionEnabled).map((o) => [o.key, optionValues[o.key] ?? o.default]),
      );
      await api.printLabel({
        printerId: printer.id,
        mediaId: currentMedia.id,
        width: r.width,
        height: r.height,
        data: toBase64(r.packed),
        copies,
        options: opts,
      });
      const n = `${copies} label${copies > 1 ? 's' : ''}`;
      message = { kind: 'ok', text: printer.driver === 'cups' ? `Sent ${n} to ${printer.name}` : `Printed ${n}` };
      preview = null;
    } catch (e) {
      message = { kind: 'error', text: String(e) };
      if (printer?.can_detect) runDetect(false);
    } finally {
      printing = false;
      progress = null;
    }
  }

  // ------------------------------------------------------------ files

  const FILTERS = [{ name: 'Labelfoundry label', extensions: ['lfy'] }];

  async function confirmDiscard() {
    if (!dirty || doc.items.length === 0) return true;
    return ask('Discard unsaved changes to this label?', { title: 'Labelfoundry', kind: 'warning' });
  }

  async function newLabel() {
    if (!(await confirmDiscard())) return;
    const m = loadedMedia ?? currentMedia;
    doc = newDoc(m);
    if (m) doc.mediaHint = hintFor(m);
    filePath = null;
    selectedId = null;
    dirty = false;
    resetHistory();
  }

  async function openLabel() {
    if (!(await confirmDiscard())) return;
    const path = await openDialog({ filters: FILTERS, multiple: false, directory: false });
    if (!path) return;
    try {
      doc = parseDoc(await api.readTextFile(path));
      adoptMedia();
      filePath = path;
      selectedId = null;
      dirty = false;
      resetHistory();
    } catch (e) {
      message = { kind: 'error', text: `Could not open label: ${e}` };
    }
  }

  async function saveLabel(saveAs = false) {
    let path = saveAs ? null : filePath;
    if (!path) {
      path = await saveDialog({ filters: FILTERS, defaultPath: filePath ?? 'label.lfy' });
      if (!path) return;
      if (!path.endsWith('.lfy')) path += '.lfy';
    }
    try {
      await api.writeTextFile(path, JSON.stringify($state.snapshot(doc), null, 2));
      filePath = path;
      dirty = false;
      message = { kind: 'info', text: `Saved ${path.split('/').pop()}` };
    } catch (e) {
      message = { kind: 'error', text: `Could not save: ${e}` };
    }
  }

  // ------------------------------------------------------------ keys

  function onKey(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === 's') return (e.preventDefault(), saveLabel(e.shiftKey));
    if (mod && k === 'o') return (e.preventDefault(), openLabel());
    if (mod && k === 'n') return (e.preventDefault(), newLabel());
    if (mod && k === 'p') return (e.preventDefault(), print());
    if (e.key === 'Escape') {
      if (preview) preview = null;
      else selectedId = null;
      return;
    }
    const t = e.target as HTMLElement;
    if (t.closest('input, textarea, select, [contenteditable]')) return;
    if (mod && k === 'z') return (e.preventDefault(), e.shiftKey ? redo() : undo());
    if (mod && k === 'y') return (e.preventDefault(), redo());
    if (mod && k === 'd') return (e.preventDefault(), duplicate());
    if (mod && k === 'c' && selected) return void copySelected();
    if (mod && k === 'x' && selected) return void cutSelected();
    if (mod && k === 'v') return (e.preventDefault(), void paste());
    if (mod && (k === '=' || k === '+')) return (e.preventDefault(), editor?.setZoom(zoom * 1.2));
    if (mod && k === '-') return (e.preventDefault(), editor?.setZoom(zoom / 1.2));
    if (mod && k === '0') return (e.preventDefault(), editor?.fit());
    if (e.key === 'Delete' || e.key === 'Backspace') return (e.preventDefault(), deleteSelected());
    if (e.key === 'Enter' && selected?.type === 'text') return (e.preventDefault(), void editText(selected.id));
    const step = e.shiftKey ? Math.round(DOTS_PER_MM * 5) : Math.round(DOTS_PER_MM / 2);
    const arrows: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step],
    };
    if (arrows[e.key] && selected) {
      e.preventDefault();
      nudge(...arrows[e.key]);
    }
  }

  // ------------------------------------------------------------ init

  onMount(() => {
    const ed = new Editor(canvasEl, {
      onSelect: (id) => (selectedId = id),
      onItemChanged: (id, patch) => updateItem(id, patch),
      onEditText: editText,
      onContextMenu: openMenu,
      onLockedDrag: () => (message = { kind: 'info', text: LOCKED_HINT }),
    });
    ed.onZoom = (z) => (zoom = z);
    editor = ed;

    let unlisten: (() => void) | undefined;
    api.onPrintProgress((p) => (progress = p)).then((u) => (unlisten = u));

    (async () => {
      api.listFonts().then((f) => (fonts = f));
      let restored = false;
      try {
        const saved = JSON.parse(localStorage.getItem('lf.autosave') ?? 'null');
        if (saved?.doc) {
          doc = parseDoc(JSON.stringify(saved.doc));
          filePath = saved.filePath ?? null;
          dirty = !!saved.dirty;
          restored = doc.items.length > 0;
        }
      } catch {
        /* ignore broken autosave */
      }
      await refreshPrinters();
      // Follow the loaded roll automatically unless we restored a design made for another one.
      await selectPrinter(printerId, !restored);
    })();

    return () => {
      unlisten?.();
      ed.destroy();
    };
  });

  const TOOLS: { type: ItemType; icon: string }[] = [
    { type: 'text', icon: 'T' },
    { type: 'qr', icon: '▦' },
    { type: 'barcode', icon: '║▌' },
    { type: 'image', icon: '🖼' },
    { type: 'rect', icon: '▭' },
    { type: 'ellipse', icon: '◯' },
    { type: 'line', icon: '―' },
  ];
</script>

<svelte:window onkeydown={onKey} oncontextmenu={onWindowContextMenu} />

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} entries={menu.entries} onclose={() => (menu = null)} />
{/if}

<input bind:this={fileInput} type="file" accept="image/*" hidden onchange={onImageFile} />

<div class="app">
  <!-- ======================================================== toolbar -->
  <header class="toolbar">
    <div class="group">
      <span class="brand">Labelfoundry</span>
      <button onclick={newLabel} title="New label (Ctrl+N)">New</button>
      <button onclick={openLabel} title="Open (Ctrl+O)">Open…</button>
      <button onclick={() => saveLabel(false)} title="Save (Ctrl+S, Ctrl+Shift+S: save as)">Save</button>
      <span class="divider"></span>
      <button onclick={undo} disabled={undoCount === 0} title="Undo (Ctrl+Z)">↶</button>
      <button onclick={redo} disabled={redoCount === 0} title="Redo (Ctrl+Shift+Z)">↷</button>
    </div>

    <div class="group media">
      <select
        class="printer"
        value={printerId ?? ''}
        onchange={(e) => selectPrinter(e.currentTarget.value || null, true)}
        title={printer?.detail ?? 'Printer'}
      >
        {#if printers.length === 0}<option value="">No printers found</option>{/if}
        {#each printers as p (p.id)}
          <option value={p.id}>{p.name}</option>
        {/each}
      </select>
      <button
        onclick={async () => {
          await refreshPrinters();
          await selectPrinter(printerId, true);
        }}
        title="Look for printers again">⟳</button
      >
      <span class="divider"></span>
      <select
        class="media-select"
        value={doc.mediaId}
        onchange={(e) => setMedia(e.currentTarget.value)}
        disabled={loadingPrinter || media.length === 0}
        title="Label type"
      >
        {#if !currentMedia}<option value={doc.mediaId}>—</option>{/if}
        {#each groups as g (g.label)}
          <optgroup label={g.label}>
            {#each g.items as m (m.id)}
              <option value={m.id}>{m.name}</option>
            {/each}
          </optgroup>
        {/each}
      </select>
      {#if lengthRange}
        <div class="len" title={autoLength ? 'Label length (follows the content)' : 'Label length'}>
          <NumField
            label=""
            unit="mm"
            value={doc.lengthMm}
            step={1}
            min={lengthRange[0]}
            max={lengthRange[1]}
            decimals={autoLength ? 1 : 0}
            disabled={autoLength}
            onchange={(v) => {
              checkpoint('length');
              doc.lengthMm = v;
            }}
          />
        </div>
        <button
          class="toggle"
          class:on={autoLength}
          onclick={() => {
            checkpoint();
            doc.autoLength = !doc.autoLength;
          }}
          title="Size the label length to its content">Auto</button
        >
      {/if}
      <button onclick={rotateLabel} title="Rotate the design 90° on the label">⟳ Rotate</button>
      <span class="divider"></span>
      <button
        class="detect"
        onclick={() => runDetect(true)}
        disabled={detecting || !printer?.can_detect}
        title={printer?.can_detect ? 'Read the loaded labels from the printer' : "This printer can't report the loaded labels"}
      >
        {detecting ? 'Detecting…' : 'Detect'}
      </button>
      {#if detectError}
        <span class="chip bad" title={detectError}>⚠ {detectError}</span>
      {:else if status}
        {#if mismatch && loadedMedia}
          <span class="chip warn">
            Loaded: {loadedMedia.name}
            <button class="link" onclick={() => setMedia(loadedMedia.id)}>Use it</button>
          </span>
        {:else}
          <span class="chip good" title={printer?.detail}>
            ● {status.model || printer?.name} · {status.media_name ?? 'unknown media'}
          </span>
        {/if}
      {/if}
    </div>

  </header>

  <!-- ======================================================== tools -->
  <nav class="tools">
    {#each TOOLS as t (t.type)}
      <button onclick={() => (t.type === 'image' ? pickImage() : addItem(t.type))} title="Add {ITEM_LABELS[t.type]}">
        <span class="ico">{t.icon}</span>
        <span class="name">{ITEM_LABELS[t.type]}</span>
      </button>
    {/each}
  </nav>

  <!-- ======================================================== canvas -->
  <div class="canvas">
    <!-- Konva empties its container, so the stage gets its own element -->
    <div class="stage" bind:this={canvasEl}></div>
    <div class="zoombar">
      <button onclick={() => editor?.setZoom(zoom / 1.2)} title="Zoom out (Ctrl+−)">−</button>
      <span class="zoom">{Math.round(zoom * 100)}%</span>
      <button onclick={() => editor?.setZoom(zoom * 1.2)} title="Zoom in (Ctrl++)">+</button>
      <button onclick={() => editor?.fit()} title="Fit (Ctrl+0)">Fit</button>
    </div>
    {#if geom && currentMedia}
      <div class="dims">
        {currentMedia.name} · printable {dotsToMm(geom.designW).toFixed(1)} × {dotsToMm(geom.designH).toFixed(1)} mm
        {#if geom.alongTape}· text along tape{:else}· text across tape{/if}
      </div>
    {:else if !loadingPrinter}
      <div class="nomedia">
        {printers.length === 0 ? 'No printer found. Connect one and press ⟳.' : 'This printer has no usable label sizes.'}
      </div>
    {/if}
  </div>

  <!-- ======================================================== properties -->
  <aside class="panel">
    {#if selected}
      <Properties
        item={selected}
        {fonts}
        bind:textArea
        update={(patch, key) => updateItem(selected.id, patch, key)}
        onDelete={deleteSelected}
        onDuplicate={() => duplicate()}
        onFront={() => reorder(true)}
        onBack={() => reorder(false)}
        onReplaceImage={() => pickImage(selected.id)}
      />
    {:else}
      <div class="empty">
        <h3>Label</h3>
        {#if currentMedia && geom}
          <dl>
            <dt>Printer</dt>
            <dd>{printer?.name ?? '—'}</dd>
            <dt>Media</dt>
            <dd>{currentMedia.name}</dd>
            <dt>Printable area</dt>
            <dd>{dotsToMm(geom.designW).toFixed(1)} × {dotsToMm(geom.designH).toFixed(1)} mm</dd>
            <dt>Resolution</dt>
            <dd>
              {geom.alongTape ? geom.feedDots : geom.acrossDots} × {geom.alongTape ? geom.acrossDots : geom.feedDots} dots
              ({currentMedia.dpi} dpi)
            </dd>
            <dt>Objects</dt>
            <dd>{doc.items.length}</dd>
          </dl>
        {/if}
        <h4>Tips</h4>
        <ul class="tips">
          <li>Add objects from the left bar, drag them around, resize with the handles.</li>
          <li>Double-click text (or press <kbd>Enter</kbd>) to type in it; right-click for more options.</li>
          <li><kbd>Ctrl</kbd>+<kbd>V</kbd> pastes images (e.g. screenshots) and text from other apps.</li>
          <li><kbd>Del</kbd> delete · <kbd>Ctrl</kbd>+<kbd>D</kbd> duplicate · arrows nudge (Shift: 5 mm)</li>
          <li><kbd>Ctrl</kbd>+<kbd>P</kbd> prints, <kbd>Ctrl</kbd>+scroll zooms.</li>
          <li>Greyed-out areas are outside the printable area.</li>
        </ul>
      </div>
    {/if}
  </aside>

  <!-- ======================================================== print bar -->
  <footer class="printbar">
    <div class="opts">
      <NumField label="Copies" value={copies} min={1} max={999} decimals={0} onchange={(v) => (copies = Math.round(v))} />
      {#each options as o (o.key)}
        {#if o.type === 'bool'}
          <label class="check" class:off={!optionEnabled(o)}>
            <input
              type="checkbox"
              checked={optionValues[o.key] === true}
              disabled={!optionEnabled(o)}
              onchange={(e) => (optionValues[o.key] = e.currentTarget.checked)}
            />
            {o.label}
          </label>
        {:else if o.type === 'int'}
          <NumField
            label={o.label}
            value={Number(optionValues[o.key] ?? o.default)}
            min={o.min}
            max={o.max}
            decimals={0}
            disabled={!optionEnabled(o)}
            onchange={(v) => (optionValues[o.key] = Math.round(v))}
          />
        {:else}
          <label class="col">
            <span class="lbl">{o.label}</span>
            <select
              value={String(optionValues[o.key] ?? o.default)}
              disabled={!optionEnabled(o)}
              onchange={(e) => (optionValues[o.key] = e.currentTarget.value)}
            >
              {#each o.choices as c (c.value)}
                <option value={c.value}>{c.label}</option>
              {/each}
            </select>
          </label>
        {/if}
      {/each}
    </div>

    <div class="status">
      {#if printing && progress}
        <span class="msg info">Printing {progress.done}/{progress.total}…</span>
      {:else if message}
        <span class="msg {message.kind}" title={message.text}>{message.text}</span>
      {/if}
    </div>

    <div class="actions">
      <button onclick={showPreview} disabled={!currentMedia}>Preview</button>
      <button class="primary" onclick={print} disabled={printing || !currentMedia || !printer}>
        {printing ? 'Printing…' : 'Print'}
      </button>
    </div>
  </footer>
</div>

{#if preview}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="modal" onclick={() => (preview = null)}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="sheet" onclick={(e) => e.stopPropagation()}>
      <h3>
        Print preview <small>exact 1-bit output, {preview.designW} × {preview.designH} dots at {preview.dpi} dpi</small>
      </h3>
      <div class="pv">
        <img src={preview.previewUrl} alt="Label preview" />
      </div>
      <div class="sheet-actions">
        <span class="lbl">{copies} × {currentMedia?.name} on {printer?.name ?? 'no printer'}</span>
        <button onclick={() => (preview = null)}>Close</button>
        <button class="primary" onclick={print} disabled={printing || !printer}>Print</button>
      </div>
    </div>
  </div>
{/if}

<style>
  :global(:root) {
    --bg: #f3f4f7;
    --panel: #ffffff;
    --border: #d9dde5;
    --text: #1d2330;
    --muted: #6b7385;
    --accent: #2f6fed;
    --accent-ink: #1a4fc0;
    --accent-soft: #e3ecfd;
    --input-bg: #fff;
    font-family: system-ui, 'Cantarell', 'Noto Sans', sans-serif;
    font-size: 13px;
    color: var(--text);
    background: var(--bg);
  }
  :global(body) {
    margin: 0;
    overflow: hidden;
    user-select: none;
  }
  :global(button) {
    font: inherit;
    color: inherit;
    background: #fff;
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 5px 10px;
    cursor: pointer;
    white-space: nowrap;
  }
  :global(button:hover:not(:disabled)) {
    background: #f1f4fa;
  }
  :global(button:disabled) {
    opacity: 0.45;
    cursor: default;
  }
  :global(button.primary) {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
    font-weight: 600;
    padding: 7px 22px;
  }
  :global(button.primary:hover:not(:disabled)) {
    background: var(--accent-ink);
  }
  :global(select),
  :global(input[type='text']),
  :global(textarea) {
    font: inherit;
    color: inherit;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--input-bg);
    padding: 5px 6px;
    min-width: 0;
    user-select: text;
  }
  :global(select:focus),
  :global(input[type='text']:focus),
  :global(textarea:focus) {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  :global(kbd) {
    font-size: 11px;
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: 4px;
    padding: 0 4px;
    background: #fafbfc;
  }

  .app {
    height: 100vh;
    display: grid;
    grid-template-columns: 76px 1fr 290px;
    grid-template-rows: auto 1fr auto;
    grid-template-areas:
      'top top top'
      'tools canvas panel'
      'bottom bottom bottom';
  }

  .toolbar {
    grid-area: top;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
  }
  .group {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .group.media {
    flex: 1;
    justify-content: center;
    min-width: 0;
  }
  .brand {
    font-weight: 700;
    margin-right: 8px;
    letter-spacing: -0.01em;
  }
  .divider {
    width: 1px;
    height: 22px;
    background: var(--border);
    margin: 0 4px;
  }
  .len {
    width: 96px;
    flex-shrink: 0;
  }
  .zoombar {
    position: absolute;
    right: 12px;
    bottom: 10px;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 4px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 3px;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.06);
  }
  .zoombar button {
    border-color: transparent;
    padding: 3px 9px;
  }
  .zoom {
    width: 44px;
    text-align: center;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .detect {
    font-weight: 600;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 12px;
    max-width: 340px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip.good {
    background: #e6f6ea;
    color: #1d7a36;
  }
  .chip.warn {
    background: #fff4dc;
    color: #8a5a00;
  }
  .chip.bad {
    background: #fde8e8;
    color: #b42318;
  }
  .link {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent-ink);
    text-decoration: underline;
    font-weight: 600;
  }

  .tools {
    grid-area: tools;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 8px;
    background: var(--panel);
    border-right: 1px solid var(--border);
  }
  .tools button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 8px 2px;
    border-color: transparent;
    background: transparent;
  }
  .tools button:hover {
    border-color: var(--border);
  }
  .tools .ico {
    font-size: 18px;
    line-height: 1.2;
  }
  .tools .name {
    font-size: 10px;
    color: var(--muted);
  }

  .canvas {
    grid-area: canvas;
    position: relative;
    overflow: hidden;
    background: radial-gradient(circle, #dfe3ea 1px, transparent 1px) 0 0 / 18px 18px, var(--bg);
  }
  .stage {
    position: absolute;
    inset: 0;
  }
  .dims {
    position: absolute;
    left: 12px;
    bottom: 10px;
    font-size: 11px;
    color: var(--muted);
    pointer-events: none;
    z-index: 2;
  }

  .panel {
    grid-area: panel;
    background: var(--panel);
    border-left: 1px solid var(--border);
    padding: 14px;
    overflow-y: auto;
  }
  .empty h3 {
    margin: 0 0 10px;
    font-size: 14px;
  }
  .empty h4 {
    margin: 18px 0 6px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 12px;
    margin: 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .tips {
    margin: 0;
    padding-left: 16px;
    color: var(--muted);
    line-height: 1.6;
  }

  .printbar {
    grid-area: bottom;
    display: flex;
    align-items: flex-end;
    gap: 16px;
    padding: 10px 14px;
    background: var(--panel);
    border-top: 1px solid var(--border);
  }
  .opts {
    display: flex;
    align-items: flex-end;
    gap: 14px;
  }
  .opts :global(.num) {
    width: 96px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-bottom: 6px;
  }
  .col {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .lbl {
    font-size: 11px;
    color: var(--muted);
  }
  .status {
    flex: 1;
    min-width: 0;
    padding-bottom: 6px;
    text-align: right;
  }
  .msg {
    display: inline-block;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .msg.ok {
    color: #1d7a36;
  }
  .msg.error {
    color: #b42318;
  }
  .msg.info {
    color: var(--muted);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .modal {
    position: fixed;
    inset: 0;
    background: rgba(20, 24, 32, 0.45);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .sheet {
    background: var(--panel);
    border-radius: 12px;
    padding: 18px;
    max-width: 90vw;
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
  }
  .sheet h3 {
    margin: 0;
    font-size: 15px;
  }
  .sheet small {
    font-weight: 400;
    color: var(--muted);
    margin-left: 8px;
  }
  .pv {
    overflow: auto;
    background: #e9ecf1;
    padding: 16px;
    border-radius: 8px;
    display: flex;
    justify-content: center;
  }
  .pv img {
    image-rendering: pixelated;
    max-width: min(80vw, 1100px);
    max-height: 60vh;
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.15);
    background: #fff;
  }
  .sheet-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .sheet-actions .lbl {
    flex: 1;
  }
  .printer {
    min-width: 150px;
    max-width: 210px;
  }
  .toggle.on {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }
  .media-select {
    min-width: 170px;
    max-width: 230px;
  }
  .opts {
    flex-wrap: wrap;
    row-gap: 8px;
  }
  .check.off {
    opacity: 0.45;
  }
  .nomedia {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    font-size: 14px;
  }
</style>
