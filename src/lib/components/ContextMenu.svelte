<script lang="ts" module>
  export type MenuEntry =
    | { label: string; action: () => unknown; shortcut?: string; disabled?: boolean; danger?: boolean }
    | 'separator';
</script>

<script lang="ts">
  import { onMount, tick } from 'svelte';

  let {
    x,
    y,
    entries,
    onclose,
  }: { x: number; y: number; entries: MenuEntry[]; onclose: () => void } = $props();

  let menu: HTMLDivElement;
  let left = $state(0);
  let top = $state(0);
  let active = $state(-1);

  const actionable = $derived(
    entries.flatMap((e, i) => (e !== 'separator' && !e.disabled ? [i] : [])),
  );

  onMount(async () => {
    left = x;
    top = y;
    await tick();
    // keep the whole menu on screen
    const r = menu.getBoundingClientRect();
    if (left + r.width > innerWidth - 4) left = Math.max(4, x - r.width);
    if (top + r.height > innerHeight - 4) top = Math.max(4, innerHeight - r.height - 4);
    menu.focus();
  });

  function run(i: number) {
    const e = entries[i];
    if (e === 'separator' || e.disabled) return;
    onclose();
    e.action();
  }

  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') return onclose();
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const pos = actionable.indexOf(active);
      const n = actionable.length;
      if (!n) return;
      const next = e.key === 'ArrowDown' ? (pos + 1) % n : (pos <= 0 ? n : pos) - 1;
      active = actionable[next];
    }
    if ((e.key === 'Enter' || e.key === ' ') && active >= 0) {
      e.preventDefault();
      run(active);
    }
  }

  function onpointerdownOutside(e: PointerEvent) {
    if (!menu.contains(e.target as Node)) onclose();
  }
</script>

<svelte:window onpointerdowncapture={onpointerdownOutside} onblur={onclose} onresize={onclose} onwheelcapture={onclose} />

<div
  class="menu"
  role="menu"
  tabindex="-1"
  bind:this={menu}
  style:left="{left}px"
  style:top="{top}px"
  {onkeydown}
  oncontextmenu={(e) => e.preventDefault()}
>
  {#each entries as e, i (i)}
    {#if e === 'separator'}
      <div class="sep" role="separator"></div>
    {:else}
      <button
        role="menuitem"
        class:active={active === i}
        class:danger={e.danger}
        disabled={e.disabled}
        tabindex="-1"
        onpointerenter={() => (active = e.disabled ? -1 : i)}
        onclick={() => run(i)}
      >
        <span>{e.label}</span>
        {#if e.shortcut}<kbd>{e.shortcut}</kbd>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 100;
    min-width: 200px;
    padding: 4px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.16);
    outline: none;
    font-size: 13px;
  }
  button {
    display: flex;
    width: 100%;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 5px 10px;
    border: none;
    border-radius: 5px;
    background: none;
    text-align: left;
    cursor: default;
  }
  button.active {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  button.danger.active {
    background: #fde8e8;
    color: #b42318;
  }
  button:disabled {
    opacity: 0.45;
  }
  kbd {
    font: inherit;
    font-size: 12px;
    opacity: 0.6;
    border: none;
    background: none;
    padding: 0;
  }
  .sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border);
  }
</style>
