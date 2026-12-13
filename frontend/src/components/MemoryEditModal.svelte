<script lang="ts">
  import { untrack } from "svelte";
  import { X } from "@lucide/svelte";
  import { api, AuthError } from "../lib/api";
  import type { Memory } from "../lib/types";

  interface Props {
    memory: Memory;
    onClose: () => void;
    onSaved: (memory: Memory) => void;
    onAuthError: () => void;
  }

  let { memory, onClose, onSaved, onAuthError }: Props = $props();

  const seed = untrack(() => memory);
  let content = $state(seed.content);
  let summary = $state(seed.summary ?? "");
  let importance = $state(seed.importance);
  let tags = $state(seed.tags.join(", "));
  let saving = $state(false);
  let error = $state<string | null>(null);

  const inputCls =
    "mt-1.5 w-full rounded border border-line bg-panel px-3 py-2 text-[13px] text-ink focus:border-teal focus:outline-none";
  const labelCls = "font-mono text-[10px] tracking-[0.14em] text-faint";

  async function save() {
    saving = true;
    error = null;
    try {
      const data = await api.updateMemory(seed.id, {
        content: content.trim(),
        summary: summary.trim() || undefined,
        importance,
        tags: tags
          .split(",")
          .map((tag) => tag.trim())
          .filter(Boolean),
      });
      onSaved(data.memory);
      onClose();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
</script>

<div
  class="fixed inset-0 z-40 flex items-center justify-center bg-void/78 backdrop-blur-[3px]"
  role="dialog"
  aria-modal="true"
  aria-label="Edit memori"
>
  <form
    class="modal max-h-[92vh] w-[560px] max-w-[94vw] overflow-y-auto rounded-md border border-line bg-obsidian px-6 py-5 shadow-[0_24px_64px_rgba(0,0,0,0.55)]"
    onsubmit={(event) => {
      event.preventDefault();
      if (content.trim()) save();
    }}
  >
    <div class="flex items-center">
      <h2 class="text-[15px] font-semibold">Edit memori</h2>
      <span class="ml-2 font-mono text-[10px] text-faint">#{seed.id} · {seed.namespace}</span>
      <div class="flex-1"></div>
      <button
        type="button"
        class="rounded p-1.5 text-dim hover:bg-hover hover:text-ink"
        aria-label="Tutup"
        onclick={onClose}
      >
        <X size={15} />
      </button>
    </div>

    <label class="mt-4 block">
      <span class={labelCls}>ISI MEMORI</span>
      <textarea class="{inputCls} leading-relaxed" rows="6" bind:value={content}></textarea>
    </label>
    <label class="mt-3 block">
      <span class={labelCls}>RINGKASAN</span>
      <input class={inputCls} bind:value={summary} placeholder="Opsional" />
    </label>
    <label class="mt-3 block">
      <span class="flex justify-between {labelCls}">
        <span>IMPORTANCE</span>
        <span class="text-dim">{importance.toFixed(2)}</span>
      </span>
      <input
        type="range"
        min="0"
        max="1"
        step="0.05"
        class="mt-2 w-full accent-[#f07ea8]"
        bind:value={importance}
      />
    </label>
    <label class="mt-3 block">
      <span class={labelCls}>TAGS (pisah koma)</span>
      <input class="{inputCls} font-mono text-[12px]" bind:value={tags} />
    </label>

    {#if error}
      <p class="mt-3 rounded border border-rose/40 bg-rose/10 px-3 py-2 text-[12.5px] text-rose">
        {error}
      </p>
    {/if}

    <div class="mt-5 flex gap-2">
      <button
        type="submit"
        class="rounded bg-teal px-4 py-2 text-[12.5px] font-semibold text-[#06201e] transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
        disabled={saving || !content.trim()}
      >
        {saving ? "Menyimpan…" : "Simpan ke SQLite"}
      </button>
      <button
        type="button"
        class="rounded border border-line px-4 py-2 text-[12.5px] text-dim hover:text-ink"
        onclick={onClose}
      >
        Batal
      </button>
    </div>
  </form>
</div>

<style>
  .modal {
    animation: modal-in 200ms cubic-bezier(0.23, 1, 0.32, 1);
  }
  @keyframes modal-in {
    from {
      transform: scale(0.96) translateY(6px);
      opacity: 0;
    }
    to {
      transform: scale(1) translateY(0);
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .modal {
      animation: none;
    }
  }
</style>
