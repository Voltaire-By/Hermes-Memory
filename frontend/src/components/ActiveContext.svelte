<script lang="ts">
  import { ArrowRight, History, PencilLine, Plus } from "@lucide/svelte";
  import type { Checkpoint } from "../lib/types";
  import { channelColor, fmtAgo, fmtTime, namespaceColor } from "../lib/format";
  import InfoTip from "./InfoTip.svelte";

  interface Props {
    checkpoints: Checkpoint[];
    onEdit: (checkpoint: Checkpoint | null) => void;
    onNew: () => void;
  }
  let { checkpoints, onEdit, onNew }: Props = $props();

  const active = $derived(checkpoints[0] ?? null);
  const history = $derived(checkpoints.slice(1));

  function contextEntries(context: unknown): [string, string][] {
    if (!context || typeof context !== "object" || Array.isArray(context)) return [];
    return Object.entries(context as Record<string, unknown>).map(([key, value]) => [
      key,
      typeof value === "string" ? value : JSON.stringify(value),
    ]);
  }
</script>

<section class="flex min-h-0 flex-1 flex-col" aria-label="Active Context dan Session Handoff">
  <div class="flex h-11 shrink-0 items-center gap-2 border-b border-line-soft px-4">
    <span class="font-mono text-[9px] tracking-[0.04em] whitespace-nowrap text-faint">
      ACTIVE CONTEXT · SESSION HANDOFF
    </span>
    <InfoTip
      title="ACTIVE CONTEXT · SESSION HANDOFF"
      text="Checkpoint aktif menyimpan topik, ringkasan, progres, variabel/file terkait, dan next action. Saat berpindah dari Telegram ke CLI atau mengganti model LLM, Hermes mengambil checkpoint ini beserta memori paling relevan, sehingga sesi baru bisa melanjutkan konteks tanpa mengulang percakapan. Checkpoint lama tetap tersimpan sebagai riwayat."
      label="Penjelasan Active Context dan Session Handoff"
      placement="bottom-right"
      widthClass="w-[310px]"
    />
    <div class="flex-1"></div>
    {#if active}
      <button
        class="flex items-center gap-1.5 rounded border border-line px-1.5 py-1 text-[11px] text-dim transition-colors duration-150 hover:border-teal/60 hover:text-ink"
        onclick={() => onEdit(active)}
        title="Edit checkpoint (tersimpan sebagai versi baru)"
      >
        <PencilLine size={12} /> Edit
      </button>
    {/if}
    <button
      class="flex items-center gap-1.5 rounded border border-teal/45 bg-teal/[0.07] px-1.5 py-1 text-[11px] font-medium text-teal transition-colors duration-150 hover:border-teal/70 hover:bg-teal/[0.12] hover:text-ink"
      onclick={onNew}
      title="Buat checkpoint baru; riwayat lama tetap tersimpan"
    >
      <Plus size={12} /> New
    </button>
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto px-4 py-4">
    {#if !active}
      <p class="text-[13px] leading-relaxed text-dim">
        Belum ada checkpoint. Hermes menyimpan konteks aktif di sini agar sesi
        berikutnya — dari konektor atau model mana pun — bisa melanjutkan tanpa
        mengulang percakapan.
      </p>
    {:else}
      <div class="flex flex-wrap items-center gap-2 font-mono text-[10.5px]">
        <span
          class="rounded-sm border px-1.5 py-0.5"
          style="color:{namespaceColor(active.namespace)};border-color:color-mix(in srgb, {namespaceColor(active.namespace)} 33%, transparent)"
        >
          {active.namespace}
        </span>
        <span class="flex items-center gap-1.5 text-dim">
          <span
            class="inline-block h-[6px] w-[6px] rounded-full"
            style="background:{channelColor(active.channel)}"
          ></span>
          {active.channel ?? "unknown"}
          {#if active.model}<span class="text-faint">• {active.model}</span>{/if}
        </span>
        <span class="text-faint">{fmtAgo(active.created_at)}</span>
      </div>

      <h2 class="mt-2.5 text-[16.5px] leading-snug font-semibold">{active.topic}</h2>
      <p class="mt-1.5 text-[13px] leading-relaxed text-dim">{active.summary}</p>

      {#if active.progress}
        <div class="mt-3.5">
          <div class="font-mono text-[9.5px] tracking-[0.14em] text-faint">PROGRES</div>
          <p class="mt-1 text-[12.5px] leading-relaxed text-ink">{active.progress}</p>
        </div>
      {/if}

      {#if active.next_action}
        <div class="mt-3.5 rounded border border-teal/35 bg-teal/[0.07] px-3 py-2.5">
          <div class="font-mono text-[9.5px] tracking-[0.14em] text-teal">NEXT ACTION</div>
          <p class="mt-1 flex items-start gap-1.5 text-[13px] leading-snug text-ink">
            <ArrowRight size={14} class="mt-0.5 shrink-0 text-teal" />
            {active.next_action}
          </p>
        </div>
      {/if}

      {#if contextEntries(active.context).length > 0}
        <div class="mt-3.5">
          <div class="font-mono text-[9.5px] tracking-[0.14em] text-faint">
            VARIABEL / FILE TERKAIT
          </div>
          <dl class="mt-1.5 space-y-1 rounded border border-line-soft bg-panel px-3 py-2.5 font-mono text-[11px]">
            {#each contextEntries(active.context) as [key, value] (key)}
              <div class="flex gap-2">
                <dt class="shrink-0 text-teal">{key}</dt>
                <dd class="min-w-0 truncate text-dim" title={value}>{value}</dd>
              </div>
            {/each}
          </dl>
        </div>
      {/if}

      {#if history.length > 0}
        <div class="mt-5 border-t border-line-soft pt-3.5">
          <div class="flex items-center gap-1.5 font-mono text-[9.5px] tracking-[0.14em] text-faint">
            <History size={11} /> RIWAYAT CHECKPOINT
          </div>
          <ul class="mt-2 space-y-2.5">
            {#each history as cp (cp.id)}
              <li class="border-l border-line pl-3">
                <div class="flex flex-wrap items-center gap-2 font-mono text-[10px] text-faint">
                  <span
                    class="inline-block h-[6px] w-[6px] rounded-full"
                    style="background:{channelColor(cp.channel)}"
                  ></span>
                  <span class="text-dim">{cp.channel ?? "unknown"}</span>
                  {#if cp.model}<span>• {cp.model}</span>{/if}
                  <span>· {fmtTime(cp.created_at)}</span>
                </div>
                <p class="mt-0.5 text-[12.5px] leading-snug text-ink">{cp.topic}</p>
                <p class="line-clamp-2 text-[11.5px] leading-snug text-faint">{cp.summary}</p>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
  </div>
</section>
