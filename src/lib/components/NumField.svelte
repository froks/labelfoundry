<script lang="ts">
  interface Props {
    label: string;
    /** Value in internal units (usually printer dots). */
    value: number;
    /** Internal units per displayed unit (e.g. dots per mm). */
    factor?: number;
    unit?: string;
    step?: number;
    min?: number;
    max?: number;
    decimals?: number;
    disabled?: boolean;
    onchange: (v: number) => void;
  }
  let { label, value, factor = 1, unit = '', step = 1, min, max, decimals = 1, disabled = false, onchange }: Props = $props();

  const display = $derived(Number((value / factor).toFixed(decimals)));

  function commit(e: Event) {
    const raw = parseFloat((e.currentTarget as HTMLInputElement).value);
    if (Number.isNaN(raw)) return;
    let v = raw;
    if (min !== undefined) v = Math.max(min, v);
    if (max !== undefined) v = Math.min(max, v);
    onchange(v * factor);
  }
</script>

<label class="num">
  <span class="lbl">{label}</span>
  <span class="field">
    <input type="number" value={display} {step} min={min} max={max} {disabled} oninput={commit} />
    {#if unit}<span class="unit">{unit}</span>{/if}
  </span>
</label>

<style>
  .num {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .lbl {
    font-size: 11px;
    color: var(--muted);
  }
  .field {
    display: flex;
    align-items: center;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--input-bg);
    padding-right: 6px;
  }
  .field:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  input {
    border: none;
    background: transparent;
    width: 100%;
    min-width: 0;
    padding: 5px 6px;
    font: inherit;
    color: inherit;
    outline: none;
  }
  .unit {
    font-size: 11px;
    color: var(--muted);
  }
</style>
