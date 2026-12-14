<script lang="ts">
  import { untrack } from "svelte";
  import { X } from "@lucide/svelte";
  import { api, AuthError } from "../lib/api";
  import type { Checkpoint } from "../lib/types";

  interface Props {
    existing: Checkpoint | null;
    namespaces: string[];
    onClose: () => void;
    onSaved: () => void;
    onAuthError: () => void;
  }
  let { existing, namespaces, onClose, onSaved, onAuthError }: Props = $props();

  // Form fields seed once from the checkpoint being edited.
  const seed = untrack(() => existing);
  let topic = $state(seed?.topic ?? "");
  let summary = $state(seed?.summary ?? "");
  let progress = $state(seed?.progress ?? "");
  let nextAction = $state(seed?.next_action ?? "");
  let namespace = $state(seed?.namespace ?? "PERSONAL");
  let contextText = $state(
    seed ? JSON.stringify(seed.context ?? {}, null, 2) : "{\n  \n}",
  );
  let saving = $state(false);
  let error = $state<string | null>(null);

  const inputCls =
    "mt-1.5 w-full rounded border border-line bg-panel px-3 py-2 text-[13px] text-ink focus:border-teal focus:outline-none";
  const labelCls = "font-mono text-[10px] tracking-[0.14em] text-faint";

  async function save() {
    let context: unknown;
    try {
      context = JSON.parse(contextText || "{}");
    } catch {
      error = "Context harus JSON yang valid.";
      return;
    }
    saving = true;
    error = null;
    try {
      await api.addCheckpoint({
        topic: topic.trim(),
        summary: summary.trim(),
        namespace,
        progress: progress.trim() || undefined,
        next_action: nextAction.trim() || undefined,
        context,
      });
      onSaved();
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
  aria-label="Checkpoint konteks aktif"
>
  <form
    class="modal max-h-[92vh] w-[560px] max-w-[94vw] overflow-y-auto rounded-md border border-line bg-obsidian px-6 py-5 shadow-[0_24px_64px_rgba(0,0,0,0.55)]"
    onsubmit={(e) => {
      e.preventDefault();
      if (topic.trim() && summary.trim()) save();
    }}
  >
    <div class="flex items-center">
      <h2 class="text-[15px] font-semibold">
        {existing ? "Edit checkpoint" : "Checkpoint baru"}
      </h2>
      <span class="ml-2 font-mono text-[10px] text-faint">
        tersimpan sebagai versi baru
      </span>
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
      <span class={labelCls}>TOPIK BERJALAN</span>
      <input class={inputCls} bind:value={topic} placeholder="Mis. Sinkronisasi Dapodik semester genap" />
    </label>
    <label class="mt-3 block">
      <span class={labelCls}>RINGKASAN KONTEKS</span>
      <textarea class={inputCls} rows="3" bind:value={summary}></textarea>
    </label>
    <div class="mt-3 grid grid-cols-[1fr_170px] gap-3">
      <label class="block">
        <span class={labelCls}>STATUS PROGRES</span>
        <input class={inputCls} bind:value={progress} placeholder="Mis. 70% — menunggu validasi" />
      </label>
      <label class="block">
        <span class={labelCls}>NAMESPACE</span>
        <select class="{inputCls} font-mono text-[12px]" bind:value={namespace}>
          {#each [...new Set(["SEKOLAH", "KULIAH_UT", "PERSONAL", "SYSTEM", ...namespaces])] as ns (ns)}
            <option value={ns}>{ns}</option>
          {/each}
        </select>
      </label>
    </div>
    <label class="mt-3 block">
      <span class={labelCls}>NEXT ACTION</span>
      <input class={inputCls} bind:value={nextAction} />
    </label>
    <label class="mt-3 block">
      <span class={labelCls}>VARIABEL / FILE TERKAIT (JSON)</span>
      <textarea
        class="{inputCls} font-mono text-[12px] leading-relaxed"
        rows="5"
        bind:value={contextText}
        spellcheck="false"
      ></textarea>
    </label>

    {#if error}
      <p class="mt-3 rounded border border-rose/40 bg-rose/10 px-3 py-2 text-[12.5px] text-rose">{error}</p>
    {/if}

    <div class="mt-5 flex gap-2">
      <button
        type="submit"
        class="rounded bg-teal px-4 py-2 text-[12.5px] font-semibold text-on-accent transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
        disabled={saving || !topic.trim() || !summary.trim()}
      >
        {saving ? "Menyimpan…" : "Simpan checkpoint"}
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
