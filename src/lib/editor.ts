import Konva from 'konva';
import { applyItem, createNode, snapQrSize } from './nodes';
import type { Geometry } from './geometry';
import type { Item } from './types';

export interface EditorCallbacks {
  onSelect(id: string | null): void;
  /** A finished drag/transform. The patch should be committed to the document (with undo). */
  onItemChanged(id: string, patch: Partial<Item>): void;
  onEditText(id: string): void;
  /** Right click: the object under the pointer (already selected) or null, the position on
   *  the label in design dots, and the pointer position in the window. */
  onContextMenu(id: string | null, at: { x: number; y: number }, client: { x: number; y: number }): void;
  /** The user tried to drag a locked object. */
  onLockedDrag?(id: string): void;
}

const SNAP_PX = 7;
const ACCENT = '#2f6fed';

export class Editor {
  private stage: Konva.Stage;
  private bg = new Konva.Layer({ listening: false });
  private layer = new Konva.Layer({ imageSmoothingEnabled: false });
  private ui = new Konva.Layer();
  private tr: Konva.Transformer;
  private guides = new Konva.Group({ listening: false });
  /** Thin outline around the object under the pointer: shows what a click or drag will grab. */
  private hoverBox = new Konva.Rect({ stroke: ACCENT, strokeWidth: 1, strokeScaleEnabled: false, listening: false, visible: false });
  private hovered: string | null = null;
  private dragging = false;
  /** Pointer pressed on a locked object: where, to notice a drag attempt. */
  private lockedPress: { id: string; x: number; y: number; told: boolean } | null = null;
  /** "Locked" badge above a selected locked object, drawn at a constant screen size. */
  private lockBadge = new Konva.Label({ listening: false, visible: false });
  private mask = new Konva.Group({ listening: false });
  private nodes = new Map<string, Konva.Shape>();
  private applied = new Map<string, string>();
  private items = new Map<string, Item>();
  private geom: Geometry | null = null;
  private selected: string | null = null;
  private queue: Promise<void> = Promise.resolve();
  private resizeObs: ResizeObserver;
  private activeAnchor: string | null = null;
  private fitMode = true;
  private editing: { id: string; ta: HTMLTextAreaElement; node: Konva.Text; done: () => void } | null = null;
  zoom = 1;
  onZoom: (z: number) => void = () => {};

  constructor(
    private container: HTMLDivElement,
    private cb: EditorCallbacks,
  ) {
    this.stage = new Konva.Stage({
      container,
      width: container.clientWidth,
      height: container.clientHeight,
    });
    this.tr = new Konva.Transformer({
      rotateEnabled: true,
      rotationSnaps: [0, 90, 180, 270],
      rotationSnapTolerance: 6,
      anchorSize: 9,
      anchorCornerRadius: 2,
      borderStroke: ACCENT,
      anchorStroke: ACCENT,
      ignoreStroke: true,
      flipEnabled: false,
    });
    this.lockBadge.add(new Konva.Tag({ fill: '#5b6472', cornerRadius: 4 }));
    this.lockBadge.add(new Konva.Text({ text: '🔒 Locked', fontSize: 11, padding: 4, fill: '#fff', fontFamily: 'sans-serif' }));
    this.ui.add(this.mask, this.hoverBox, this.guides, this.tr, this.lockBadge);
    this.stage.add(this.bg, this.layer, this.ui);

    this.stage.on('mousedown touchstart', (e) => {
      if (e.target === this.stage || e.target.getLayer() === this.bg) this.cb.onSelect(null);
    });
    this.layer.on('mousedown touchstart', (e) => {
      const id = e.target.id();
      if (id) this.cb.onSelect(id);
      const p = this.stage.getPointerPosition();
      this.lockedPress = id && this.items.get(id)?.locked && p ? { id, x: p.x, y: p.y, told: false } : null;
    });
    // Dragging a locked object does nothing; say why instead of silently ignoring it.
    this.stage.on('mousemove touchmove', () => {
      const lp = this.lockedPress;
      const p = this.stage.getPointerPosition();
      if (!lp || lp.told || !p || Math.hypot(p.x - lp.x, p.y - lp.y) < 5) return;
      lp.told = true;
      this.stage.container().style.cursor = 'not-allowed';
      this.cb.onLockedDrag?.(lp.id);
    });
    this.stage.on('mouseup touchend', () => {
      if (!this.lockedPress) return;
      this.lockedPress = null;
      this.updateHover();
    });
    // A click selects; a double click on text edits it.
    this.layer.on('dblclick dbltap', (e) => {
      const t = e.target as Konva.Node;
      if (t.getAttr('itemType') === 'text') this.cb.onEditText(t.id());
    });
    this.stage.on('contextmenu', (e) => {
      e.evt.preventDefault();
      const t = e.target as Konva.Node;
      let id: string | null = null;
      if (t.getLayer() === this.layer) id = t.id() || null;
      else if (t.getLayer() === this.ui && this.selected) id = this.selected; // transformer handles
      if (id) this.cb.onSelect(id);
      const p = this.layer.getRelativePointerPosition() ?? { x: 0, y: 0 };
      this.cb.onContextMenu(id, { x: Math.round(p.x), y: Math.round(p.y) }, { x: e.evt.clientX, y: e.evt.clientY });
    });
    this.layer.on('mouseover', (e) => {
      this.hovered = e.target.id() || null;
      this.updateHover();
    });
    this.layer.on('mouseout', () => {
      this.hovered = null;
      this.updateHover();
    });
    this.layer.on('dragstart', () => {
      this.dragging = true;
      this.updateHover();
    });
    this.layer.on('dragmove', (e) => this.snap(e.target as Konva.Shape));
    this.layer.on('dragend', (e) => {
      this.dragging = false;
      this.updateHover();
      this.guides.destroyChildren();
      const n = e.target;
      this.cb.onItemChanged(n.id(), { x: round(n.x()), y: round(n.y()) });
    });
    this.tr.on('transformstart', () => (this.activeAnchor = this.tr.getActiveAnchor()));
    this.tr.on('transform', () => this.liveTransform());
    this.tr.on('transformend', () => this.endTransform());
    this.stage.on('wheel', (e) => {
      if (!e.evt.ctrlKey) return;
      e.evt.preventDefault();
      this.setZoom(this.zoom * (e.evt.deltaY < 0 ? 1.1 : 1 / 1.1));
    });

    this.resizeObs = new ResizeObserver(() => {
      this.stage.size({ width: container.clientWidth, height: container.clientHeight });
      if (this.fitMode) this.fit();
      else this.position();
    });
    this.resizeObs.observe(container);
  }

  destroy() {
    this.resizeObs.disconnect();
    this.stage.destroy();
  }

  // ------------------------------------------------------------ layout

  setGeometry(g: Geometry) {
    const changed =
      !this.geom || this.geom.designW !== g.designW || this.geom.designH !== g.designH || this.geom.round !== g.round;
    this.geom = g;
    this.drawBackground();
    if (changed) {
      if (this.fitMode) this.fit();
      else this.position();
    }
  }

  private drawBackground() {
    const g = this.geom!;
    this.bg.destroyChildren();
    const outer = { x: -g.padX, y: -g.padY, width: g.designW + 2 * g.padX, height: g.designH + 2 * g.padY };
    const shadow = { shadowColor: '#000', shadowBlur: 18, shadowOpacity: 0.18, shadowOffsetY: 4 };
    if (g.round) {
      this.bg.add(
        new Konva.Ellipse({
          x: outer.x + outer.width / 2,
          y: outer.y + outer.height / 2,
          radiusX: outer.width / 2,
          radiusY: outer.height / 2,
          fill: '#fff',
          ...shadow,
        }),
      );
    } else {
      this.bg.add(new Konva.Rect({ ...outer, fill: '#fff', cornerRadius: g.continuous ? 0 : 24, ...shadow }));
    }
    if (g.continuous) {
      // torn-edge hint at the cut ends
      for (const x of [outer.x, outer.x + outer.width]) {
        this.bg.add(new Konva.Line({ points: [x, outer.y - 30, x, outer.y + outer.height + 30], stroke: '#9aa3b2', dash: [10, 8], strokeWidth: 2, strokeScaleEnabled: false }));
      }
    }
    // printable area
    this.bg.add(
      new Konva.Rect({
        x: 0,
        y: 0,
        width: g.designW,
        height: g.designH,
        stroke: '#8fb0f5',
        strokeWidth: 1,
        strokeScaleEnabled: false,
        dash: [6, 4],
        dashEnabled: true,
      }),
    );
    // Grey out everything outside the printable area: it won't be printed.
    this.mask.destroyChildren();
    const fill = 'rgba(228, 232, 239, 0.72)';
    const B = 1e5;
    for (const r of [
      { x: -B, y: -B, width: 2 * B, height: B }, // above
      { x: -B, y: g.designH, width: 2 * B, height: B }, // below
      { x: -B, y: 0, width: B, height: g.designH }, // left
      { x: g.designW, y: 0, width: B, height: g.designH }, // right
    ]) {
      this.mask.add(new Konva.Rect({ ...r, fill }));
    }
    this.bg.batchDraw();
    this.ui.batchDraw();
  }

  fit() {
    if (!this.geom) return;
    const g = this.geom;
    const margin = 48;
    const w = g.designW + 2 * g.padX;
    const h = g.designH + 2 * g.padY;
    const z = Math.min((this.stage.width() - 2 * margin) / w, (this.stage.height() - 2 * margin) / h);
    this.fitMode = true;
    this.applyZoom(Math.max(0.05, Math.min(z, 8)));
  }

  setZoom(z: number) {
    this.fitMode = false;
    this.applyZoom(Math.max(0.05, Math.min(z, 8)));
  }

  private applyZoom(z: number) {
    this.zoom = z;
    this.stage.scale({ x: z, y: z });
    this.placeLockBadge();
    this.position();
    this.onZoom(z);
  }

  private position() {
    if (!this.geom) return;
    const g = this.geom;
    this.stage.position({
      x: Math.round((this.stage.width() - g.designW * this.zoom) / 2),
      y: Math.round((this.stage.height() - g.designH * this.zoom) / 2),
    });
    this.stage.batchDraw();
    this.layoutTextEditor();
  }

  // ------------------------------------------------------------ hover feedback

  /**
   * Cursor and outline for the object under the pointer: an open hand where a drag moves it,
   * a closed hand while dragging, the normal arrow on locked objects. The transformer sets its own resize/rotate cursors on its
   * handles.
   */
  private updateHover() {
    const node = this.hovered ? this.nodes.get(this.hovered) : undefined;
    const item = this.hovered ? this.items.get(this.hovered) : undefined;
    const style = this.stage.container().style;
    if (!node || !item || this.editing?.id === item.id) {
      style.cursor = '';
      this.hoverBox.visible(false);
    } else {
      const selected = item.id === this.selected;
      // open hand: can be grabbed; closed hand: being dragged
      style.cursor = this.dragging ? 'grabbing' : item.locked ? '' : 'grab';
      // the outline follows the shape's own rotation and origin
      const r = node.getSelfRect();
      this.hoverBox.setAttrs({
        x: node.x(),
        y: node.y(),
        rotation: node.rotation(),
        scaleX: node.scaleX(),
        scaleY: node.scaleY(),
        offsetX: -r.x,
        offsetY: -r.y,
        width: r.width,
        height: r.height,
        stroke: item.locked ? '#8a93a0' : ACCENT,
        dash: item.locked ? [4, 3] : [],
        visible: !selected && !this.dragging,
      });
    }
    this.ui.batchDraw();
  }

  // ------------------------------------------------------------ inline text editing

  get editingId() {
    return this.editing?.id ?? null;
  }

  /**
   * Edit a text object in place: a textarea styled like the text replaces it on the canvas.
   * `onInput` gets the text after every change; editing ends on Escape, Ctrl+Enter or when the
   * textarea loses focus.
   */
  editText(id: string, cb: { onInput(text: string): void; onDone?(): void }, selectAll = false) {
    if (this.editing?.id === id) return;
    this.stopEditing();
    const node = this.nodes.get(id);
    if (!(node instanceof Konva.Text)) return;
    const ta = document.createElement('textarea');
    ta.value = node.text();
    ta.spellcheck = false;
    ta.setAttribute('aria-label', 'Text');
    Object.assign(ta.style, {
      position: 'absolute',
      margin: '0',
      padding: '0',
      border: 'none',
      outline: `1px dashed ${ACCENT}`,
      outlineOffset: '2px',
      background: 'transparent',
      color: '#000',
      overflow: 'hidden',
      resize: 'none',
      transformOrigin: 'left top',
      zIndex: '1',
    });
    this.container.appendChild(ta);
    this.editing = { id, ta, node, done: cb.onDone ?? (() => {}) };
    node.visible(false);
    this.tr.visible(false);
    this.placeLockBadge();
    this.updateHover();
    this.layer.batchDraw();
    this.ui.batchDraw();
    this.layoutTextEditor();

    ta.addEventListener('input', () => {
      cb.onInput(ta.value);
      this.layoutTextEditor();
    });
    ta.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' || (e.key === 'Enter' && (e.ctrlKey || e.metaKey))) {
        e.preventDefault();
        e.stopPropagation();
        this.stopEditing();
      }
    });
    ta.addEventListener('blur', () => this.stopEditing());
    ta.focus();
    if (selectAll) ta.select();
    else ta.setSelectionRange(ta.value.length, ta.value.length);
  }

  stopEditing() {
    const e = this.editing;
    if (!e) return;
    this.editing = null;
    e.ta.remove();
    e.node.visible(true);
    this.tr.visible(true);
    this.placeLockBadge();
    this.updateHover();
    this.layer.batchDraw();
    this.ui.batchDraw();
    e.done();
  }

  /** Match the textarea to the (hidden) text node: position, rotation, font and size. */
  private layoutTextEditor() {
    const e = this.editing;
    if (!e) return;
    const { ta, node } = e;
    const z = this.zoom;
    const p = node.getAbsolutePosition();
    const fontSize = node.fontSize() * z;
    const style = node.fontStyle();
    const item = this.items.get(e.id);
    const auto = item?.type === 'text' && !!item.autoWidth;
    Object.assign(ta.style, {
      left: `${p.x}px`,
      top: `${p.y}px`,
      transform: `rotate(${node.getAbsoluteRotation()}deg)`,
      fontFamily: `"${node.fontFamily()}"`,
      fontSize: `${fontSize}px`,
      fontWeight: style.includes('bold') ? 'bold' : 'normal',
      fontStyle: style.includes('italic') ? 'italic' : 'normal',
      textDecoration: node.textDecoration() || 'none',
      lineHeight: String(node.lineHeight()),
      textAlign: node.align(),
      whiteSpace: auto ? 'pre' : 'pre-wrap',
      overflowWrap: auto ? 'normal' : 'break-word',
      // auto width: room for the next character until the node catches up
      width: `${node.width() * z + (auto ? fontSize : 0)}px`,
      height: `${Math.max(node.height(), node.fontSize() * node.lineHeight()) * z}px`,
    });
  }

  // ------------------------------------------------------------ items

  /** Bring the canvas in line with the document. Calls are serialised. */
  sync(items: Item[]): Promise<void> {
    const snapshot = items.map((i) => ({ ...i }));
    this.queue = this.queue.then(() => this.doSync(snapshot)).catch((e) => console.error('sync failed', e));
    return this.queue;
  }

  private async doSync(items: Item[]) {
    const ids = new Set(items.map((i) => i.id));
    for (const [id, node] of this.nodes) {
      if (!ids.has(id)) {
        node.destroy();
        this.nodes.delete(id);
        this.applied.delete(id);
        this.items.delete(id);
      }
    }
    for (const [index, item] of items.entries()) {
      let node = this.nodes.get(item.id);
      if (node && node.getAttr('itemType') !== item.type) {
        node.destroy();
        node = undefined;
      }
      if (!node) {
        node = createNode(item);
        this.nodes.set(item.id, node);
        this.layer.add(node);
      }
      const json = JSON.stringify(item);
      if (this.applied.get(item.id) !== json) {
        await applyItem(node, item, { cacheFilters: true });
        this.applied.set(item.id, json);
      }
      this.items.set(item.id, item);
      node.zIndex(index);
    }
    this.updateTransformer();
    if (this.hovered && !this.nodes.has(this.hovered)) this.hovered = null;
    this.updateHover();
    if (this.editing) {
      if (this.nodes.get(this.editing.id) === this.editing.node) this.layoutTextEditor();
      else this.stopEditing();
    }
    this.layer.batchDraw();
  }

  select(id: string | null) {
    if (this.editing && this.editing.id !== id) this.stopEditing();
    this.selected = id;
    this.updateHover();
    this.updateTransformer();
  }

  private updateTransformer() {
    const node = this.selected ? this.nodes.get(this.selected) : undefined;
    const item = this.selected ? this.items.get(this.selected) : undefined;
    if (!node || !item) {
      this.tr.nodes([]);
      this.lockBadge.visible(false);
      this.ui.batchDraw();
      return;
    }
    const corners = ['top-left', 'top-right', 'bottom-left', 'bottom-right'];
    const sides = ['middle-left', 'middle-right'];
    const all = [...corners, ...sides, 'top-center', 'bottom-center'];
    let anchors = all;
    let keepRatio = false;
    switch (item.type) {
      case 'text':
        anchors = [...corners, ...sides];
        keepRatio = true;
        break;
      case 'line':
        anchors = sides;
        break;
      case 'qr':
        anchors = corners;
        keepRatio = true;
        break;
      case 'image':
        keepRatio = true;
        break;
    }
    this.tr.setAttrs({
      enabledAnchors: item.locked ? [] : anchors,
      rotateEnabled: !item.locked,
      keepRatio,
      borderDash: item.locked ? [4, 4] : undefined,
    });
    this.tr.nodes([node]);
    this.tr.moveToTop();
    this.placeLockBadge();
    this.ui.batchDraw();
  }

  private placeLockBadge() {
    const node = this.selected ? this.nodes.get(this.selected) : undefined;
    const item = this.selected ? this.items.get(this.selected) : undefined;
    if (!node || !item?.locked || this.editing) {
      this.lockBadge.visible(false);
      return;
    }
    const r = node.getClientRect({ relativeTo: this.layer });
    const k = 1 / this.zoom;
    this.lockBadge.setAttrs({ x: r.x, y: r.y - (this.lockBadge.height() + 4) * k, scaleX: k, scaleY: k, visible: true });
    this.lockBadge.moveToTop();
  }

  /** Text: stretching from the sides changes the box width rather than squashing the glyphs. */
  private liveTransform() {
    const node = this.tr.nodes()[0] as Konva.Shape | undefined;
    if (!node || node.getAttr('itemType') !== 'text') return;
    const anchor = this.tr.getActiveAnchor();
    if (anchor === 'middle-left' || anchor === 'middle-right') {
      node.setAttrs({ width: Math.max(20, node.width() * node.scaleX()), wrap: 'word', scaleX: 1, scaleY: 1 });
    }
  }

  private endTransform() {
    const node = this.tr.nodes()[0] as Konva.Shape | undefined;
    if (!node) return;
    const item = this.items.get(node.id());
    if (!item) return;
    const sx = node.scaleX();
    const sy = node.scaleY();
    const base = { x: round(node.x()), y: round(node.y()), rotation: round(node.rotation(), 100) };
    let patch: Partial<Item>;
    switch (item.type) {
      case 'text': {
        // Dragging a side handle fixes the box width (text wraps from then on).
        const side = this.activeAnchor === 'middle-left' || this.activeAnchor === 'middle-right';
        patch = {
          ...base,
          width: round(node.width() * sx),
          fontSizePt: Math.max(1, round(item.fontSizePt * sy, 10)),
          ...(side ? { autoWidth: false } : {}),
        };
        break;
      }
      case 'line':
        patch = { ...base, width: Math.max(2, round(item.width * sx)) };
        break;
      case 'qr': {
        const size = Math.max(21, round(item.size * Math.max(sx, sy)));
        patch = { ...base, size: snapQrSize({ ...item, size }) };
        break;
      }
      case 'barcode':
        patch = {
          ...base,
          module: Math.max(1, Math.round(item.module * sx)),
          barHeight: Math.max(10, round(item.barHeight * sy)),
        };
        break;
      default:
        patch = {
          ...base,
          width: Math.max(2, round((item as { width: number }).width * sx)),
          height: Math.max(2, round((item as { height: number }).height * sy)),
        };
    }
    node.scale({ x: 1, y: 1 });
    this.cb.onItemChanged(item.id, patch);
  }

  // ------------------------------------------------------------ snapping

  private snap(node: Konva.Shape) {
    if (!this.geom) return;
    const g = this.geom;
    this.guides.destroyChildren();
    const tol = SNAP_PX / this.zoom;
    const box = node.getClientRect({ relativeTo: this.layer, skipShadow: true });

    const vTargets = [0, g.designW / 2, g.designW];
    const hTargets = [0, g.designH / 2, g.designH];
    for (const [id, other] of this.nodes) {
      if (id === node.id()) continue;
      const r = other.getClientRect({ relativeTo: this.layer, skipShadow: true });
      vTargets.push(r.x, r.x + r.width / 2, r.x + r.width);
      hTargets.push(r.y, r.y + r.height / 2, r.y + r.height);
    }
    const best = (edges: number[], targets: number[]) => {
      let res: { d: number; t: number } | null = null;
      for (const e of edges)
        for (const t of targets) {
          const d = t - e;
          if (Math.abs(d) <= tol && (!res || Math.abs(d) < Math.abs(res.d))) res = { d, t };
        }
      return res;
    };
    const v = best([box.x, box.x + box.width / 2, box.x + box.width], vTargets);
    const h = best([box.y, box.y + box.height / 2, box.y + box.height], hTargets);
    if (v) {
      node.x(node.x() + v.d);
      this.guides.add(new Konva.Line({ points: [v.t, -1e4, v.t, 1e4], stroke: '#e0457b', strokeWidth: 1, strokeScaleEnabled: false }));
    }
    if (h) {
      node.y(node.y() + h.d);
      this.guides.add(new Konva.Line({ points: [-1e4, h.t, 1e4, h.t], stroke: '#e0457b', strokeWidth: 1, strokeScaleEnabled: false }));
    }
  }

  /**
   * Bounding box of all items in design dots (rotation included), or null when empty.
   * Waits for pending syncs so freshly changed items are measured correctly.
   */
  async contentBounds(): Promise<{ minX: number; minY: number; maxX: number; maxY: number } | null> {
    await this.queue;
    let b: { minX: number; minY: number; maxX: number; maxY: number } | null = null;
    for (const node of this.nodes.values()) {
      const r = node.getClientRect({ relativeTo: this.layer, skipShadow: true });
      if (!b) b = { minX: r.x, minY: r.y, maxX: r.x + r.width, maxY: r.y + r.height };
      else {
        b.minX = Math.min(b.minX, r.x);
        b.minY = Math.min(b.minY, r.y);
        b.maxX = Math.max(b.maxX, r.x + r.width);
        b.maxY = Math.max(b.maxY, r.y + r.height);
      }
    }
    return b;
  }

  /** Unrotated width of an item's node in design dots (e.g. the current width of auto-sized text). */
  nodeWidth(id: string): number | null {
    return this.nodes.get(id)?.width() ?? null;
  }

  /** Centre of the design area, for placing new items. */
  center() {
    return this.geom ? { x: this.geom.designW / 2, y: this.geom.designH / 2 } : { x: 100, y: 100 };
  }

  /** Measured size of an item's node (useful for centring freshly added items). */
  measure(id: string): { width: number; height: number } | null {
    const n = this.nodes.get(id);
    if (!n) return null;
    const r = n.getClientRect({ relativeTo: this.layer, skipShadow: true });
    return { width: r.width, height: r.height };
  }
}

function round(v: number, f = 1) {
  return Math.round(v * f) / f;
}
