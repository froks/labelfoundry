<script lang="ts">
  import NumField from './NumField.svelte';
  import { DOTS_PER_MM, PT_TO_DOTS } from '../geometry';
  import { ITEM_LABELS } from '../doc';
  import type { BarcodeFormat, Item } from '../types';

  interface Props {
    item: Item;
    fonts: string[];
    /** Apply a change. `key` groups rapid edits of the same field into one undo step. */
    update: (patch: Partial<Item>, key: string) => void;
    onDelete: () => void;
    onDuplicate: () => void;
    onFront: () => void;
    onBack: () => void;
    onReplaceImage: () => void;
    textArea?: HTMLTextAreaElement | null;
  }
  let {
    item,
    fonts,
    update,
    onDelete,
    onDuplicate,
    onFront,
    onBack,
    onReplaceImage,
    textArea = $bindable(null),
  }: Props = $props();

  const MM = DOTS_PER_MM;
  const FORMATS: BarcodeFormat[] = ['CODE128', 'CODE39', 'EAN13', 'EAN8', 'UPC', 'ITF14', 'codabar'];

  const fontList = $derived(
    item.type === 'text' && !fonts.includes(item.fontFamily) ? [item.fontFamily, ...fonts] : fonts,
  );

  // Typed shortcuts so the template can use type-specific fields.
  const u = (patch: Record<string, unknown>, key: string) => update(patch as Partial<Item>, key);
  const str = (e: Event) => (e.currentTarget as HTMLInputElement).value;
  const checked = (e: Event) => (e.currentTarget as HTMLInputElement).checked;
</script>

<div class="props">
  <div class="head">
    <h3>{ITEM_LABELS[item.type]}</h3>
    <div class="icons">
      <button title="Bring to front" onclick={onFront} disabled={!!item.locked}>⤒</button>
      <button title="Send to back" onclick={onBack} disabled={!!item.locked}>⤓</button>
      <button title="Duplicate (Ctrl+D)" onclick={onDuplicate}>⧉</button>
      <button title="Delete (Del)" class="danger" onclick={onDelete} disabled={!!item.locked}>🗑</button>
    </div>
  </div>

  {#if item.locked}
    <p class="locked-note">🔒 Locked. Untick “Locked” below to change it.</p>
  {/if}

  <!-- a locked object can't be changed: every control except "Locked" is disabled -->
  <fieldset class="lockable" disabled={!!item.locked}>
  {#if item.type === 'text'}
    <section>
      <textarea
        bind:this={textArea}
        rows="3"
        value={item.text}
        oninput={(e) => u({ text: str(e) }, 'text')}
        placeholder="Label text"
      ></textarea>
      <label class="col">
        <span class="lbl">Font</span>
        <select value={item.fontFamily} onchange={(e) => u({ fontFamily: str(e) }, 'font')}>
          {#each fontList as f (f)}
            <option value={f} style="font-family: '{f}'">{f}</option>
          {/each}
        </select>
      </label>
      <div class="row">
        <NumField label="Size" unit="pt" value={item.fontSizePt} step={0.5} min={1} max={400} onchange={(v) => u({ fontSizePt: v }, 'size')} />
        <NumField label="Line spacing" value={item.lineHeight} step={0.05} min={0.5} max={3} decimals={2} onchange={(v) => u({ lineHeight: v }, 'lh')} />
      </div>
      <div class="seg">
        <button class:on={item.bold} onclick={() => u({ bold: !item.bold }, 'bold')} title="Bold"><b>B</b></button>
        <button class:on={item.italic} onclick={() => u({ italic: !item.italic }, 'italic')} title="Italic"><i>I</i></button>
        <button class:on={item.underline} onclick={() => u({ underline: !item.underline }, 'ul')} title="Underline"><u>U</u></button>
        <span class="sep"></span>
        {#each ['left', 'center', 'right'] as const as a (a)}
          <button class:on={item.align === a} onclick={() => u({ align: a }, 'align')} title="Align {a}">
            {a === 'left' ? '⯇' : a === 'center' ? '≡' : '⯈'}
          </button>
        {/each}
      </div>
      <p class="hint">≈ {(item.fontSizePt * PT_TO_DOTS / MM).toFixed(1)} mm line height</p>
    </section>
  {:else if item.type === 'qr'}
    <section>
      <textarea rows="3" value={item.data} oninput={(e) => u({ data: str(e) }, 'data')} placeholder="URL or text"></textarea>
      <div class="row">
        <label class="col">
          <span class="lbl">Error correction</span>
          <select value={item.ecc} onchange={(e) => u({ ecc: str(e) }, 'ecc')}>
            <option value="L">Low (7%)</option>
            <option value="M">Medium (15%)</option>
            <option value="Q">Quartile (25%)</option>
            <option value="H">High (30%)</option>
          </select>
        </label>
        <NumField label="Size" unit="mm" factor={MM} value={item.size} step={0.5} min={2} onchange={(v) => u({ size: Math.round(v) }, 'qsize')} />
      </div>
    </section>
  {:else if item.type === 'barcode'}
    <section>
      <input type="text" value={item.data} oninput={(e) => u({ data: str(e) }, 'data')} placeholder="Barcode data" />
      <div class="row">
        <label class="col">
          <span class="lbl">Format</span>
          <select value={item.format} onchange={(e) => u({ format: str(e) }, 'fmt')}>
            {#each FORMATS as f (f)}<option value={f}>{f}</option>{/each}
          </select>
        </label>
        <NumField label="Bar width" unit="dots" value={item.module} min={1} max={12} decimals={0} onchange={(v) => u({ module: Math.round(v) }, 'mod')} />
      </div>
      <div class="row">
        <NumField label="Bar height" unit="mm" factor={MM} value={item.barHeight} step={0.5} min={1} onchange={(v) => u({ barHeight: Math.round(v) }, 'bh')} />
        <label class="check"><input type="checkbox" checked={item.showText} onchange={(e) => u({ showText: checked(e) }, 'st')} /> Show text</label>
      </div>
    </section>
  {:else if item.type === 'image'}
    <section>
      <button class="wide" onclick={onReplaceImage}>Replace image…</button>
      <div class="seg">
        <button class:on={item.mode === 'dither'} onclick={() => u({ mode: 'dither' }, 'mode')} title="Dithering: shades of grey as dot patterns. For photos.">Photo</button>
        <button class:on={item.mode === 'threshold'} onclick={() => u({ mode: 'threshold' }, 'mode')} title="Hard threshold: darker than the threshold prints black. For logos and line art.">Logo</button>
        <button class:on={item.mode === 'adaptive'} onclick={() => u({ mode: 'adaptive' }, 'mode')} title="Keeps text, thin lines and light borders by comparing each pixel with its surroundings. For screenshots.">Screenshot</button>
      </div>
      {#if item.mode !== 'adaptive'}
        <label class="col">
          <span class="lbl">Brightness threshold: {item.threshold}</span>
          <input type="range" min="10" max="245" value={item.threshold} oninput={(e) => u({ threshold: +str(e) }, 'thr')} />
        </label>
      {/if}
      <label class="check"><input type="checkbox" checked={item.invert} onchange={(e) => u({ invert: checked(e) }, 'inv')} /> Invert</label>
    </section>
  {:else if item.type === 'rect' || item.type === 'ellipse'}
    <section>
      <div class="row">
        <NumField label="Line" unit="mm" factor={MM} value={item.strokeWidth} step={0.1} min={0.1} onchange={(v) => u({ strokeWidth: Math.max(1, Math.round(v)) }, 'sw')} />
        {#if item.type === 'rect'}
          <NumField label="Corner radius" unit="mm" factor={MM} value={item.radius} step={0.5} min={0} onchange={(v) => u({ radius: Math.round(v) }, 'rad')} />
        {/if}
      </div>
      <label class="check"><input type="checkbox" checked={item.filled} onchange={(e) => u({ filled: checked(e) }, 'fill')} /> Filled</label>
    </section>
  {:else if item.type === 'line'}
    <section>
      <NumField label="Thickness" unit="mm" factor={MM} value={item.strokeWidth} step={0.1} min={0.1} onchange={(v) => u({ strokeWidth: Math.max(1, Math.round(v)) }, 'sw')} />
    </section>
  {/if}

  <section>
    <h4>Position</h4>
    <div class="row">
      <NumField label="X" unit="mm" factor={MM} value={item.x} step={0.5} onchange={(v) => u({ x: Math.round(v) }, 'x')} />
      <NumField label="Y" unit="mm" factor={MM} value={item.y} step={0.5} onchange={(v) => u({ y: Math.round(v) }, 'y')} />
    </div>
    <div class="row">
      {#if 'width' in item && item.type !== 'text'}
        <NumField label="Width" unit="mm" factor={MM} value={item.width} step={0.5} min={0.1} onchange={(v) => u({ width: Math.max(2, Math.round(v)) }, 'w')} />
      {:else if item.type === 'text'}
        <NumField
          label="Box width"
          unit="mm"
          factor={MM}
          value={item.width}
          step={0.5}
          min={1}
          disabled={!!item.autoWidth}
          onchange={(v) => u({ width: Math.max(20, Math.round(v)) }, 'w')}
        />
        <label class="check" title="Size the box to the text instead of wrapping">
          <input type="checkbox" checked={!!item.autoWidth} onchange={(e) => u({ autoWidth: checked(e) }, 'aw')} /> Auto width
        </label>
      {/if}
      {#if 'height' in item}
        <NumField label="Height" unit="mm" factor={MM} value={item.height} step={0.5} min={0.1} onchange={(v) => u({ height: Math.max(2, Math.round(v)) }, 'h')} />
      {/if}
    </div>
    <div class="row">
      <NumField label="Rotation" unit="°" value={item.rotation} step={90} decimals={0} onchange={(v) => u({ rotation: ((v % 360) + 360) % 360 }, 'rot')} />
    </div>
  </section>
  </fieldset>

  <section>
    <label class="check" title="Protect this object from changes: it can still be selected and copied">
      <input type="checkbox" checked={!!item.locked} onchange={(e) => u({ locked: checked(e) }, 'lock')} /> Locked
    </label>
  </section>
</div>

<style>
  .lockable {
    border: 0;
    margin: 0;
    padding: 0;
    min-width: 0;
    display: contents;
  }
  .lockable:disabled :global(*) {
    cursor: not-allowed;
  }
  .locked-note {
    margin: 0 0 10px;
    padding: 6px 8px;
    border-radius: 6px;
    background: #eef0f3;
    color: #4a5260;
    font-size: 12px;
  }
  .props {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h3 {
    margin: 0;
    font-size: 14px;
  }
  h4 {
    margin: 0 0 2px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    align-items: end;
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
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-bottom: 6px;
  }
  .icons {
    display: flex;
    gap: 4px;
  }
  .icons button {
    width: 28px;
    height: 28px;
    padding: 0;
  }
  .danger:hover {
    background: #fde8e8;
    border-color: #f3b0b0;
  }
  .seg {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .seg button {
    flex: 1;
    min-width: 32px;
  }
  .seg button.on {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  .sep {
    width: 8px;
  }
  .hint {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
  }
  .wide {
    width: 100%;
  }
  textarea {
    resize: vertical;
  }
</style>
