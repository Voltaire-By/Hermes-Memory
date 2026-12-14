<script lang="ts">
  import { Pencil, Trash2, X } from "@lucide/svelte";
  import { api, AuthError } from "../lib/api";
  import type { Entity, GraphSnapshot, Memory } from "../lib/types";
  import {
    channelColor,
    entityColor,
    fmtAgo,
    fmtTime,
    namespaceColor,
  } from "../lib/format";
  import type { Selection } from "./GraphCanvas.svelte";
  import MemoryEditModal from "./MemoryEditModal.svelte";

  interface Props {
    selection: Exclude<Selection, null>;
    snapshot: GraphSnapshot | null;
    onSelect: (sel: Selection) => void;
    onClose: () => void;
    onChanged: () => void;
    onAuthError: () => void;
  }
  let { selection, snapshot, onSelect, onClose, onChanged, onAuthError }: Props =
    $props();

  let memory = $state<Memory | null>(null);
  let memoryEntities = $state<Entity[]>([]);
  let entityMemories = $state<Memory[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let editing = $state(false);
  let confirmingDelete = $state(false);
  let saving = $state(false);

  let editContent = $state("");
  let editSummary = $state("");
  let editImportance = $state(0.5);
  let editTags = $state("");

  let entityOverride = $state<Entity | null>(null);
  let editingEntity = $state(false);
  let confirmingDeleteEntity = $state(false);
  let deletingEntity = $state(false);
  let editEntityName = $state("");
  let editEntityType = $state("");
  let editEntityNamespace = $state("");
  let editEntityDescription = $state("");
  let editingRelatedMemory = $state<Memory | null>(null);
  let confirmingDeleteMemoryId = $state<number | null>(null);
  let deletingMemoryId = $state<number | null>(null);

  const entity = $derived(
    selection.kind === "entity"
      ? (snapshot?.nodes.find((n) => n.id === selection.id) ?? null)
      : null,
  );
  const shownEntity = $derived(
    entity && entityOverride?.id === entity.id
      ? { ...entity, ...entityOverride }
      : entity,
  );
  const relations = $derived(
    selection.kind === "entity" && snapshot
      ? snapshot.relations.filter(
          (r) => r.source_entity === selection.id || r.target_entity === selection.id,
        )
      : [],
  );
  const entityName = (id: number) =>
    snapshot?.nodes.find((n) => n.id === id)?.name ?? `#${id}`;

  async function load() {
    loading = true;
    error = null;
    editing = false;
    confirmingDelete = false;
    entityOverride = null;
    editingEntity = false;
    confirmingDeleteEntity = false;
    confirmingDeleteMemoryId = null;
    try {
      if (selection.kind === "memory") {
        const data = await api.getMemory(selection.id);
        memory = data.memory;
        memoryEntities = data.entities;
      } else {
        const data = await api.entityMemories(selection.id);
        entityMemories = data.memories;
      }
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void selection.kind;
    void selection.id;
    load();
  });

  function startEdit() {
    if (!memory) return;
    editContent = memory.content;
    editSummary = memory.summary ?? "";
    editImportance = memory.importance;
    editTags = memory.tags.join(", ");
    editing = true;
  }

  async function saveEdit() {
    if (!memory) return;
    saving = true;
    try {
      const data = await api.updateMemory(memory.id, {
        content: editContent,
        summary: editSummary || undefined,
        importance: editImportance,
        tags: editTags
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean),
      });
      memory = data.memory;
      memoryEntities = data.entities;
      editing = false;
      onChanged();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }

  async function doDelete() {
    if (!memory) return;
    saving = true;
    try {
      await api.deleteMemory(memory.id);
      onChanged();
      onClose();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
  function startEntityEdit() {
    if (!shownEntity) return;
    editEntityName = shownEntity.name;
    editEntityType = shownEntity.type;
    editEntityNamespace = shownEntity.namespace;
    editEntityDescription = shownEntity.description ?? "";
    editingEntity = true;
    confirmingDeleteEntity = false;
  }

  async function saveEntity() {
    if (!shownEntity) return;
    saving = true;
    error = null;
    try {
      const data = await api.updateEntity(shownEntity.id, {
        namespace: editEntityNamespace.trim(),
        name: editEntityName.trim(),
        type: editEntityType.trim(),
        description: editEntityDescription.trim(),
      });
      entityOverride = data.entity;
      editingEntity = false;
      onChanged();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }

  async function deleteEntity() {
    if (!shownEntity) return;
    deletingEntity = true;
    error = null;
    try {
      await api.deleteEntity(shownEntity.id);
      onChanged();
      onClose();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      deletingEntity = false;
    }
  }

  function handleRelatedSaved(updated: Memory) {
    entityMemories = entityMemories.map((item) =>
      item.id === updated.id ? updated : item,
    );
    onChanged();
  }

  async function deleteRelatedMemory(memory: Memory) {
    deletingMemoryId = memory.id;
    error = null;
    try {
      await api.deleteMemory(memory.id);
      entityMemories = entityMemories.filter((item) => item.id !== memory.id);
      confirmingDeleteMemoryId = null;
      onChanged();
    } catch (err) {
      if (err instanceof AuthError) onAuthError();
      else error = err instanceof Error ? err.message : String(err);
    } finally {
      deletingMemoryId = null;
    }
  }

</script>

<aside
  class="inspector absolute inset-y-0 right-0 z-20 flex w-[392px] max-w-[92vw] flex-col border-l border-line bg-obsidian/97 shadow-[-18px_0_42px_rgba(0,0,0,0.45)] backdrop-blur"
  aria-label="Inspector"
>
  <div class="flex h-11 shrink-0 items-center gap-2 border-b border-line-soft px-4">
    <span class="font-mono text-[10px] tracking-[0.14em] text-faint">
      {selection.kind === "entity" ? "ENTITY INSPECTOR" : "MEMORY INSPECTOR"}
    </span>
    <span class="font-mono text-[10px] text-faint">#{selection.id}</span>
    <div class="flex-1"></div>
    {#if selection.kind === "memory" && memory && !editing}
      <button
        class="flex items-center gap-1.5 rounded border border-line px-2.5 py-1 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
        title="Edit memori"
        aria-label="Edit memori"
        onclick={startEdit}
      >
        <Pencil size={12} /> Edit
      </button>
      <button
        class="flex items-center gap-1.5 rounded border border-line px-2.5 py-1 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-rose/60 hover:text-rose"
        title="Delete memori"
        aria-label="Delete memori"
        onclick={() => (confirmingDelete = true)}
      >
        <Trash2 size={12} /> Delete
      </button>
    {/if}
    <button
      class="rounded p-1.5 text-dim transition-colors duration-150 hover:bg-hover hover:text-ink"
      title="Tutup inspector"
      aria-label="Tutup inspector"
      onclick={onClose}
    >
      <X size={15} />
    </button>
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto px-4 py-4">
    {#if loading}
      <div class="space-y-2">
        <div class="skeleton h-4 w-2/3 rounded-sm"></div>
        <div class="skeleton h-3 w-full rounded-sm"></div>
        <div class="skeleton h-3 w-5/6 rounded-sm"></div>
        <div class="skeleton h-3 w-4/6 rounded-sm"></div>
      </div>
    {:else if error}
      <p class="rounded border border-rose/40 bg-rose/10 px-3 py-2 text-[12.5px] text-rose">
        {error}
      </p>
    {:else if selection.kind === "entity" && shownEntity}
      <div class="flex items-start gap-3">
        <span
          class="mt-1.5 inline-block h-3 w-3 shrink-0 rounded-full border-2"
          style="border-color:{entityColor(shownEntity.type)};background:color-mix(in srgb, {entityColor(shownEntity.type)} 20%, transparent)"
        ></span>
        <div>
          <h2 class="text-[19px] leading-tight font-semibold">{shownEntity.name}</h2>
          <div class="mt-1 flex flex-wrap items-center gap-2 font-mono text-[10.5px]">
            <span style="color:{entityColor(shownEntity.type)}">{shownEntity.type.toUpperCase()}</span>
            <span class="text-faint">·</span>
            <span style="color:{namespaceColor(shownEntity.namespace)}">{shownEntity.namespace}</span>
            <span class="text-faint">·</span>
            <span class="text-dim">{shownEntity.memory_count} memori terkait</span>
          </div>
        </div>
      </div>
      {#if shownEntity.description}
        <p class="mt-3 text-[13px] leading-relaxed text-dim">{shownEntity.description}</p>
      {/if}

      {#if editingEntity}
        <div class="mt-4 space-y-3 rounded border border-line-soft bg-panel px-3.5 py-3.5">
          <label class="block">
            <span class="font-mono text-[10px] tracking-[0.14em] text-faint">NAMA ENTITAS</span>
            <input class="mt-1.5 w-full rounded border border-line bg-obsidian px-3 py-2 text-[13px] text-ink focus:border-teal focus:outline-none" bind:value={editEntityName} />
          </label>
          <div class="grid grid-cols-2 gap-3">
            <label class="block">
              <span class="font-mono text-[10px] tracking-[0.14em] text-faint">TYPE</span>
              <input class="mt-1.5 w-full rounded border border-line bg-obsidian px-3 py-2 font-mono text-[12px] text-ink focus:border-teal focus:outline-none" bind:value={editEntityType} />
            </label>
            <label class="block">
              <span class="font-mono text-[10px] tracking-[0.14em] text-faint">NAMESPACE</span>
              <input class="mt-1.5 w-full rounded border border-line bg-obsidian px-3 py-2 font-mono text-[12px] text-ink focus:border-teal focus:outline-none" bind:value={editEntityNamespace} />
            </label>
          </div>
          <label class="block">
            <span class="font-mono text-[10px] tracking-[0.14em] text-faint">DESKRIPSI</span>
            <textarea class="mt-1.5 w-full rounded border border-line bg-obsidian px-3 py-2 text-[13px] leading-relaxed text-ink focus:border-teal focus:outline-none" rows="3" bind:value={editEntityDescription}></textarea>
          </label>
          <div class="flex gap-2">
            <button
              class="rounded bg-teal px-4 py-2 text-[12.5px] font-semibold text-on-accent transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
              disabled={saving || !editEntityName.trim() || !editEntityType.trim() || !editEntityNamespace.trim()}
              onclick={saveEntity}
            >
              {saving ? "Menyimpan…" : "Simpan ke SQLite"}
            </button>
            <button class="rounded border border-line px-4 py-2 text-[12.5px] text-dim hover:text-ink" onclick={() => (editingEntity = false)}>
              Batal
            </button>
          </div>
        </div>
      {:else}
        <div class="mt-4 flex items-center gap-2">
          <button
            class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
            onclick={startEntityEdit}
            aria-label={`Edit entitas ${shownEntity.name}`}
          >
            <Pencil size={12} /> Edit
          </button>
          <button
            class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-rose/60 hover:text-rose"
            onclick={() => (confirmingDeleteEntity = true)}
            aria-label={`Delete entitas ${shownEntity.name}`}
          >
            <Trash2 size={12} /> Delete
          </button>
        </div>
      {/if}

      {#if confirmingDeleteEntity}
        <div class="mt-4 rounded border border-rose/40 bg-rose/10 px-3 py-3">
          <p class="text-[12.5px] leading-relaxed text-ink">
            Hapus entitas ini beserta relasinya dari SQLite? Memori terkait tetap tersimpan.
          </p>
          <div class="mt-2.5 flex gap-2">
            <button
              class="rounded bg-rose px-3 py-1.5 text-[12px] font-semibold text-on-rose transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
              disabled={deletingEntity}
              onclick={deleteEntity}
            >
              {deletingEntity ? "Menghapus…" : "Ya, Delete"}
            </button>
            <button class="rounded border border-line px-3 py-1.5 text-[12px] text-dim hover:text-ink" onclick={() => (confirmingDeleteEntity = false)}>
              Batal
            </button>
          </div>
        </div>
      {/if}

      {#if relations.length > 0}
        <h3 class="mt-6 mb-2 font-mono text-[10px] tracking-[0.14em] text-faint">
          RELASI
        </h3>
        <ul class="divide-y divide-line-soft border-y border-line-soft">
          {#each relations as rel (rel.id)}
            {@const outgoing = rel.source_entity === shownEntity.id}
            {@const otherId = outgoing ? rel.target_entity : rel.source_entity}
            <li>
              <button
                class="flex w-full items-center gap-2 px-1 py-2 text-left text-[12.5px] transition-colors duration-150 hover:bg-hover"
                onclick={() => onSelect({ kind: "entity", id: otherId })}
              >
                <span class="font-mono text-[10.5px] text-teal">
                  {outgoing ? "—" : "←"} {rel.relation_type} {outgoing ? "→" : ""}
                </span>
                <span class="text-ink">{entityName(otherId)}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      <h3 class="mt-6 mb-2 font-mono text-[10px] tracking-[0.14em] text-faint">
        MEMORI TERKAIT
      </h3>
      {#if entityMemories.length === 0}
        <p class="text-[12.5px] text-faint">Belum ada memori aktif terkait entitas ini.</p>
      {:else}
        <ul class="space-y-2">
          {#each entityMemories as mem (mem.id)}
            <li class="rounded border border-line-soft bg-panel px-3 py-2.5 transition-colors duration-150 hover:border-line">
              <button
                class="w-full text-left"
                onclick={() => onSelect({ kind: "memory", id: mem.id })}
              >
                <span class="line-clamp-2 text-[12.5px] leading-snug text-ink">
                  {mem.content}
                </span>
                <span class="mt-1.5 flex items-center gap-2 font-mono text-[10px] text-faint">
                  <span
                    class="inline-block h-[6px] w-[6px] rotate-45"
                    style="background:{channelColor(mem.channel)}"
                  ></span>
                  {mem.channel ?? "unknown"} · {mem.namespace} · {fmtAgo(mem.created_at)}
                </span>
              </button>
              <div class="mt-2.5 flex items-center justify-end gap-2 border-t border-line-soft pt-2.5">
                {#if confirmingDeleteMemoryId === mem.id}
                  <span class="mr-auto text-[11px] text-rose">Hapus permanen?</span>
                  <button
                    class="rounded bg-rose px-2.5 py-1 text-[11px] font-semibold text-on-rose transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
                    disabled={deletingMemoryId === mem.id}
                    onclick={() => deleteRelatedMemory(mem)}
                  >
                    {deletingMemoryId === mem.id ? "Menghapus…" : "Ya, Delete"}
                  </button>
                  <button
                    class="rounded border border-line px-2.5 py-1 text-[11px] text-dim hover:text-ink"
                    onclick={() => (confirmingDeleteMemoryId = null)}
                  >
                    Batal
                  </button>
                {:else}
                  <button
                    class="flex items-center gap-1.5 rounded border border-line px-2.5 py-1 text-[11px] font-medium text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
                    onclick={() => (editingRelatedMemory = mem)}
                    aria-label={`Edit memori terkait ${mem.id}`}
                  >
                    <Pencil size={11} /> Edit
                  </button>
                  <button
                    class="flex items-center gap-1.5 rounded border border-line px-2.5 py-1 text-[11px] font-medium text-dim transition-colors duration-150 hover:border-rose/60 hover:text-rose"
                    onclick={() => (confirmingDeleteMemoryId = mem.id)}
                    aria-label={`Delete memori terkait ${mem.id}`}
                  >
                    <Trash2 size={11} /> Delete
                  </button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    {:else if selection.kind === "memory" && memory}
      {#if editing}
        <label class="block">
          <span class="font-mono text-[10px] tracking-[0.14em] text-faint">ISI MEMORI</span>
          <textarea
            class="mt-1.5 w-full rounded border border-line bg-panel px-3 py-2 text-[13px] leading-relaxed text-ink focus:border-teal focus:outline-none"
            rows="6"
            bind:value={editContent}
          ></textarea>
        </label>
        <label class="mt-3 block">
          <span class="font-mono text-[10px] tracking-[0.14em] text-faint">RINGKASAN</span>
          <input
            class="mt-1.5 w-full rounded border border-line bg-panel px-3 py-2 text-[13px] text-ink focus:border-teal focus:outline-none"
            bind:value={editSummary}
            placeholder="Opsional"
          />
        </label>
        <label class="mt-3 block">
          <span class="flex justify-between font-mono text-[10px] tracking-[0.14em] text-faint">
            <span>IMPORTANCE</span>
            <span class="text-dim">{editImportance.toFixed(2)}</span>
          </span>
          <input
            type="range"
            min="0"
            max="1"
            step="0.05"
            class="mt-2 w-full accent-rose"
            bind:value={editImportance}
          />
        </label>
        <label class="mt-3 block">
          <span class="font-mono text-[10px] tracking-[0.14em] text-faint">
            TAGS (pisah koma)
          </span>
          <input
            class="mt-1.5 w-full rounded border border-line bg-panel px-3 py-2 font-mono text-[12px] text-ink focus:border-teal focus:outline-none"
            bind:value={editTags}
          />
        </label>
        <div class="mt-4 flex gap-2">
          <button
            class="rounded bg-teal px-4 py-2 text-[12.5px] font-semibold text-on-accent transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
            disabled={saving || !editContent.trim()}
            onclick={saveEdit}
          >
            {saving ? "Menyimpan…" : "Simpan ke SQLite"}
          </button>
          <button
            class="rounded border border-line px-4 py-2 text-[12.5px] text-dim transition-colors duration-150 hover:text-ink"
            onclick={() => (editing = false)}
          >
            Batal
          </button>
        </div>
      {:else}
        <div class="flex flex-wrap items-center gap-2 font-mono text-[10.5px]">
          <span
            class="rounded-sm border px-1.5 py-0.5"
            style="color:{namespaceColor(memory.namespace)};border-color:color-mix(in srgb, {namespaceColor(memory.namespace)} 33%, transparent)"
          >
            {memory.namespace}
          </span>
          <span class="flex items-center gap-1.5 text-dim">
            <span
              class="inline-block h-[6px] w-[6px] rotate-45"
              style="background:{channelColor(memory.channel)}"
            ></span>
            {memory.channel ?? "unknown"}
          </span>
          {#if memory.model}
            <span class="text-faint">• {memory.model}</span>
          {/if}
        </div>

        <p class="mt-3 text-[14.5px] leading-relaxed text-ink">{memory.content}</p>
        {#if memory.summary}
          <p class="mt-2 border-l-2 border-line pl-3 text-[12.5px] leading-relaxed text-dim">
            {memory.summary}
          </p>
        {/if}

        {#if memory.tags.length > 0}
          <div class="mt-3 flex flex-wrap gap-1.5">
            {#each memory.tags as tag (tag)}
              <span class="rounded-sm bg-raised px-1.5 py-0.5 font-mono text-[10.5px] text-dim">
                #{tag}
              </span>
            {/each}
          </div>
        {/if}

        <div class="mt-4 flex items-center gap-2">
          <button
            class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
            onclick={startEdit}
            aria-label="Edit memori ini"
          >
            <Pencil size={12} /> Edit
          </button>
          <button
            class="flex items-center gap-1.5 rounded border border-line px-3 py-1.5 text-[11.5px] font-medium text-dim transition-colors duration-150 hover:border-rose/60 hover:text-rose"
            onclick={() => (confirmingDelete = true)}
            aria-label="Delete memori ini"
          >
            <Trash2 size={12} /> Delete
          </button>
        </div>

        {#if confirmingDelete}
          <div class="mt-3 rounded border border-rose/40 bg-rose/10 px-3 py-3">
            <p class="text-[12.5px] text-ink">
              Hapus memori ini permanen dari SQLite?
            </p>
            <div class="mt-2.5 flex gap-2">
              <button
                class="rounded bg-rose px-3 py-1.5 text-[12px] font-semibold text-on-rose transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
                disabled={saving}
                onclick={doDelete}
              >
                {saving ? "Menghapus…" : "Ya, Delete"}
              </button>
              <button
                class="rounded border border-line px-3 py-1.5 text-[12px] text-dim hover:text-ink"
                onclick={() => (confirmingDelete = false)}
              >
                Batal
              </button>
            </div>
          </div>
        {/if}

        <dl class="mt-5 grid grid-cols-[110px_1fr] gap-x-3 gap-y-1.5 border-t border-line-soft pt-4 font-mono text-[11px]">
          <dt class="text-faint">importance</dt>
          <dd class="text-dim">{memory.importance.toFixed(2)}</dd>
          <dt class="text-faint">dibuat</dt>
          <dd class="text-dim">{fmtTime(memory.created_at)} · {fmtAgo(memory.created_at)}</dd>
          <dt class="text-faint">diperbarui</dt>
          <dd class="text-dim">{fmtTime(memory.updated_at)}</dd>
          <dt class="text-faint">akses</dt>
          <dd class="text-dim">
            {memory.access_count}×{memory.last_accessed_at
              ? ` · terakhir ${fmtAgo(memory.last_accessed_at)}`
              : ""}
          </dd>
          {#if memory.session_id}
            <dt class="text-faint">session</dt>
            <dd class="truncate text-dim" title={memory.session_id}>{memory.session_id}</dd>
          {/if}
          {#if memory.source}
            <dt class="text-faint">source</dt>
            <dd class="text-dim">{memory.source}</dd>
          {/if}
          <dt class="text-faint">hash</dt>
          <dd class="truncate text-faint" title={memory.content_hash}>
            {memory.content_hash.slice(0, 16)}…
          </dd>
        </dl>

        {#if memoryEntities.length > 0}
          <h3 class="mt-6 mb-2 font-mono text-[10px] tracking-[0.14em] text-faint">
            ENTITAS TERKAIT
          </h3>
          <div class="flex flex-wrap gap-1.5">
            {#each memoryEntities as ent (ent.id)}
              <button
                class="flex items-center gap-1.5 rounded border border-line-soft bg-panel px-2 py-1 text-[12px] text-ink transition-colors duration-150 hover:border-line hover:bg-hover"
                onclick={() => onSelect({ kind: "entity", id: ent.id })}
              >
                <span
                  class="inline-block h-[7px] w-[7px] rounded-full"
                  style="background:{entityColor(ent.type)}"
                ></span>
                {ent.name}
                <span class="font-mono text-[9.5px] text-faint">{ent.type}</span>
              </button>
            {/each}
          </div>
        {/if}

      {/if}
    {/if}
  </div>
</aside>

{#if editingRelatedMemory}
  <MemoryEditModal
    memory={editingRelatedMemory}
    onClose={() => (editingRelatedMemory = null)}
    onSaved={handleRelatedSaved}
    {onAuthError}
  />
{/if}

<style>
  .inspector {
    animation: inspector-in 320ms cubic-bezier(0.32, 0.72, 0, 1);
  }
  @keyframes inspector-in {
    from {
      transform: translateX(28px);
      opacity: 0;
    }
    to {
      transform: translateX(0);
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .inspector {
      animation: none;
    }
  }
</style>
