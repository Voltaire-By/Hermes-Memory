<script lang="ts">
  import { Pencil, Plus, Search, Trash2 } from "@lucide/svelte";
  import { api, AuthError } from "../lib/api";
  import type { Memory, ScoredMemory } from "../lib/types";
  import { channelColor, fmtAgo, namespaceColor } from "../lib/format";
  import ScoreBar from "./ScoreBar.svelte";
  import MemoryEditModal from "./MemoryEditModal.svelte";
  import type { Selection } from "./GraphCanvas.svelte";

  interface Props {
    namespaces: string[];
    channels: string[];
    embeddingMode: "api" | "fts5-graph";
    onSelect: (sel: Selection) => void;
    onAddMemory: () => void;
    onChanged: () => void;
    onAuthError: () => void;
    refreshKey: number;
  }
  let {
    namespaces,
    channels,
    embeddingMode,
    onSelect,
    onAddMemory,
    onChanged,
    onAuthError,
    refreshKey,
  }: Props = $props();

  let query = $state("");
  let namespace = $state("");
  let channel = $state("");
  let results = $state<ScoredMemory[] | null>(null);
  let recent = $state<Memory[]>([]);
  let searching = $state(false);
  let error = $state<string | null>(null);
  let editingMemory = $state<Memory | null>(null);
  let confirmingDeleteId = $state<number | null>(null);
  let deletingId = $state<number | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function runSearch() {
    const text = query.trim();
    if (!text) {
      results = null;
      await loadRecent();
      return;
    }
    searching = true;
    error = null;
    try {
      const data = await api.search(
        text,
        namespace || undefined,
        channel || undefined,
        20,
      );
      results = data.results;
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      searching = false;
    }
  }

  async function loadRecent() {
    try {
      const data = await api.listMemories(
        namespace || undefined,
        channel || undefined,
        30,
      );
      recent = data.memories;
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    }
  }

  function handleSaved(updated: Memory) {
    if (results) {
      results = results.map((result) =>
        result.memory.id === updated.id ? { ...result, memory: updated } : result,
      );
    }
    recent = recent.map((memory) => (memory.id === updated.id ? updated : memory));
    onChanged();
  }

  async function deleteMemory(memory: Memory) {
    deletingId = memory.id;
    error = null;
    try {
      await api.deleteMemory(memory.id);
      if (results) results = results.filter((result) => result.memory.id !== memory.id);
      recent = recent.filter((item) => item.id !== memory.id);
      confirmingDeleteId = null;
      onChanged();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      deletingId = null;
    }
  }

  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(runSearch, 240);
  }

  $effect(() => {
    void refreshKey;
    if (query.trim()) runSearch();
    else loadRecent();
  });
</script>

<section class="flex min-h-0 flex-1 flex-col" aria-label="Memory Explorer">
  <!-- Search playground controls -->
  <div class="shrink-0 border-b border-line-soft px-5 py-4">
    <div class="flex flex-wrap items-center gap-2.5">
      <label
        class="flex min-w-[280px] flex-1 items-center gap-2.5 rounded border border-line bg-panel px-3.5 py-2.5 transition-colors duration-150 focus-within:border-teal/70"
      >
        <Search size={16} class="shrink-0 text-faint" />
        <input
          class="w-full bg-transparent text-[14px] text-ink outline-none placeholder:text-faint"
          placeholder="Uji hybrid search — mis. “jadwal Dapodik” atau “prompt soal latihan”…"
          bind:value={query}
          oninput={schedule}
          aria-label="Kueri hybrid search"
        />
        {#if searching}
          <span class="font-mono text-[10px] text-teal">…</span>
        {/if}
      </label>

      <select
        class="rounded border border-line bg-panel px-2.5 py-2.5 font-mono text-[11.5px] text-dim focus:border-teal/70 focus:outline-none"
        bind:value={namespace}
        onchange={runSearch}
        aria-label="Filter namespace"
      >
        <option value="">SEMUA NAMESPACE</option>
        {#each namespaces as ns (ns)}
          <option value={ns}>{ns}</option>
        {/each}
      </select>

      <select
        class="rounded border border-line bg-panel px-2.5 py-2.5 font-mono text-[11.5px] text-dim focus:border-teal/70 focus:outline-none"
        bind:value={channel}
        onchange={runSearch}
        aria-label="Filter channel"
      >
        <option value="">SEMUA CHANNEL</option>
        {#each channels as ch (ch)}
          <option value={ch}>{ch.toUpperCase()}</option>
        {/each}
      </select>

      <button
        class="flex items-center gap-1.5 rounded bg-teal px-3.5 py-2.5 text-[12.5px] font-semibold text-on-accent transition-opacity duration-150 hover:opacity-90"
        onclick={onAddMemory}
      >
        <Plus size={15} /> Add Memory
      </button>
    </div>
    <p class="mt-2 font-mono text-[10.5px] text-faint">
      {#if results}
        {results.length} hasil hybrid · skor = vector .35 + BM25 .25 + graph .15 +
        temporal .15 + importance .10 (sinyal absen didistribusikan ulang)
      {:else}
        memori terbaru — ketik kueri untuk menguji hybrid search dengan rincian skor
      {/if}
    </p>
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto px-5 py-4">
    {#if error}
      <p class="rounded border border-rose/40 bg-rose/10 px-3 py-2 text-[12.5px] text-rose">
        {error}
      </p>
    {:else if results}
      {#if results.length === 0}
        <p class="py-10 text-center font-mono text-[12px] text-faint">
          tidak ada hasil untuk kueri ini
        </p>
      {:else}
        <ol class="grid grid-cols-1 gap-3 xl:grid-cols-2">
          {#each results as result, i (result.memory.id)}
            {@const mem = result.memory}
            <li
              class="rounded border border-line-soft bg-panel px-4 py-3.5 transition-colors duration-150 hover:border-line"
            >
              <div class="flex items-start gap-3">
                <span class="font-mono text-[11px] text-faint">
                  {String(i + 1).padStart(2, "0")}
                </span>
                <button
                  class="min-w-0 flex-1 text-left"
                  onclick={() => onSelect({ kind: "memory", id: mem.id })}
                >
                  <span class="line-clamp-3 text-[13.5px] leading-relaxed text-ink">
                    {mem.content}
                  </span>
                </button>
                <span class="shrink-0 font-mono text-[15px] font-semibold text-teal">
                  {result.score.total.toFixed(3)}
                </span>
              </div>
              <div class="mt-2.5 flex flex-wrap items-center gap-2 pl-7 font-mono text-[10px]">
                <span
                  class="rounded-sm border px-1.5 py-0.5"
                  style="color:{namespaceColor(mem.namespace)};border-color:color-mix(in srgb, {namespaceColor(mem.namespace)} 33%, transparent)"
                >
                  {mem.namespace}
                </span>
                <span class="flex items-center gap-1.5 text-dim">
                  <span
                    class="inline-block h-[6px] w-[6px] rotate-45"
                    style="background:{channelColor(mem.channel)}"
                  ></span>
                  {mem.channel ?? "unknown"}
                  {#if mem.model}<span class="text-faint">• {mem.model}</span>{/if}
                </span>
                <span class="text-faint">{fmtAgo(mem.created_at)}</span>
                {#each mem.tags as tag (tag)}
                  <span class="rounded-sm bg-raised px-1.5 py-0.5 text-dim">#{tag}</span>
                {/each}
              </div>
              <div class="mt-3 border-t border-line-soft pt-2.5 pl-7">
                <ScoreBar score={result.score} {embeddingMode} />
              </div>
              <div class="mt-3 flex items-center justify-end gap-2 border-t border-line-soft pt-3">
                {#if confirmingDeleteId === mem.id}
                  <span class="mr-auto text-[11.5px] text-rose">Hapus permanen dari SQLite?</span>
                  <button
                    class="rounded bg-rose px-3 py-1.5 text-[11.5px] font-semibold text-on-rose transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
                    disabled={deletingId === mem.id}
                    onclick={() => deleteMemory(mem)}
                  >
                    {deletingId === mem.id ? "Menghapus…" : "Ya, Delete"}
                  </button>
                  <button
                    class="rounded border border-line px-3 py-1.5 text-[11.5px] text-dim hover:text-ink"
                    onclick={() => (confirmingDeleteId = null)}
                  >
                    Batal
                  </button>
                {:else}
                  <button
                    class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
                    onclick={() => (editingMemory = mem)}
                    aria-label={`Edit memori ${mem.id}`}
                  >
                    <Pencil size={12} /> Edit
                  </button>
                  <button
                    class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-rose/60 hover:text-rose"
                    onclick={() => (confirmingDeleteId = mem.id)}
                    aria-label={`Delete memori ${mem.id}`}
                  >
                    <Trash2 size={12} /> Delete
                  </button>
                {/if}
              </div>
            </li>
          {/each}
        </ol>
      {/if}
    {:else if recent.length === 0}
      <p class="py-10 text-center font-mono text-[12px] text-faint">
        belum ada memori pada filter ini
      </p>
    {:else}
      <ol class="grid grid-cols-1 gap-3 xl:grid-cols-2">
        {#each recent as mem (mem.id)}
          <li class="rounded border border-line-soft bg-panel px-4 py-3.5 transition-colors duration-150 hover:border-line">
            <button
              class="w-full text-left"
              onclick={() => onSelect({ kind: "memory", id: mem.id })}
            >
              <span class="line-clamp-3 text-[13.5px] leading-relaxed text-ink">
                {mem.content}
              </span>
              <span class="mt-2.5 flex flex-wrap items-center gap-2 font-mono text-[10px]">
                <span
                  class="rounded-sm border px-1.5 py-0.5"
                  style="color:{namespaceColor(mem.namespace)};border-color:color-mix(in srgb, {namespaceColor(mem.namespace)} 33%, transparent)"
                >
                  {mem.namespace}
                </span>
                <span class="flex items-center gap-1.5 text-dim">
                  <span
                    class="inline-block h-[6px] w-[6px] rotate-45"
                    style="background:{channelColor(mem.channel)}"
                  ></span>
                  {mem.channel ?? "unknown"}
                  {#if mem.model}<span class="text-faint">• {mem.model}</span>{/if}
                </span>
                <span class="text-faint">{fmtAgo(mem.created_at)}</span>
                {#each mem.tags as tag (tag)}
                  <span class="rounded-sm bg-raised px-1.5 py-0.5 text-dim">#{tag}</span>
                {/each}
              </span>
            </button>
            <div class="mt-3 flex items-center justify-end gap-2 border-t border-line-soft pt-3">
              {#if confirmingDeleteId === mem.id}
                <span class="mr-auto text-[11.5px] text-rose">Hapus permanen dari SQLite?</span>
                <button
                  class="rounded bg-rose px-3 py-1.5 text-[11.5px] font-semibold text-on-rose transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
                  disabled={deletingId === mem.id}
                  onclick={() => deleteMemory(mem)}
                >
                  {deletingId === mem.id ? "Menghapus…" : "Ya, Delete"}
                </button>
                <button
                  class="rounded border border-line px-3 py-1.5 text-[11.5px] text-dim hover:text-ink"
                  onclick={() => (confirmingDeleteId = null)}
                >
                  Batal
                </button>
              {:else}
                <button
                  class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
                  onclick={() => (editingMemory = mem)}
                  aria-label={`Edit memori ${mem.id}`}
                >
                  <Pencil size={12} /> Edit
                </button>
                <button
                  class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-rose/60 hover:text-rose"
                  onclick={() => (confirmingDeleteId = mem.id)}
                  aria-label={`Delete memori ${mem.id}`}
                >
                  <Trash2 size={12} /> Delete
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ol>
    {/if}
  </div>
</section>

{#if editingMemory}
  <MemoryEditModal
    memory={editingMemory}
    onClose={() => (editingMemory = null)}
    onSaved={handleSaved}
    {onAuthError}
  />
{/if}
