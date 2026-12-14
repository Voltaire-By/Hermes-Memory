<script lang="ts">
  import { Activity, BrainCircuit, KeyRound, Palette, RefreshCw } from "@lucide/svelte";
  import { setTheme, THEMES, themeState, type ThemeId } from "../lib/theme.svelte";
  import type { Telemetry } from "../lib/types";
  import { channelColor, fmtAgo, fmtUptime } from "../lib/format";
  import InfoTip from "./InfoTip.svelte";

  interface Props {
    telemetry: Telemetry | null;
    online: boolean;
    view: "graph" | "explorer";
    hasToken: boolean;
    onView: (view: "graph" | "explorer") => void;
    onRefresh: () => void;
    onClearToken: () => void;
  }
  let { telemetry, online, view, hasToken, onView, onRefresh, onClearToken }: Props =
    $props();
</script>

<header
  class="relative z-30 flex h-12 shrink-0 items-stretch border-b border-line bg-obsidian select-none"
>
  <!-- Wordmark -->
  <div class="flex items-center gap-2.5 pr-4 pl-4">
    <svg width="22" height="22" viewBox="0 0 32 32" aria-hidden="true">
      <path d="M16 16 6 8M16 16l11-6M16 16l8 10" class="stroke-logo-line" stroke-width="1.4" />
      <circle cx="16" cy="16" r="4.6" class="fill-teal" />
      <circle cx="6" cy="8" r="2.8" class="fill-violet" />
      <circle cx="27" cy="10" r="2.8" class="fill-amber" />
      <circle cx="24" cy="26" r="2.8" class="fill-sky" />
    </svg>
    <div class="leading-none">
      <div class="text-[13px] font-semibold tracking-[0.14em]">HERMES MEMORY</div>
      <div class="mt-0.5 font-mono text-[9.5px] tracking-[0.08em] text-faint">
        NEURAL TELEMETRY
      </div>
    </div>
  </div>

  <div class="my-2.5 w-px bg-line-soft"></div>

  <!-- Live status + counters -->
  <div class="flex items-center gap-5 px-4 font-mono text-[11px]">
    <span class="flex items-center gap-2" title={online ? "Server terhubung" : "Server tidak terjangkau"}>
      <span
        class="inline-block h-[7px] w-[7px] rounded-full {online
          ? 'live-dot bg-teal'
          : 'bg-rose'}"
      ></span>
      <span class={online ? "text-dim" : "text-rose"}>{online ? "LIVE" : "OFFLINE"}</span>
    </span>
    {#if telemetry}
      <span class="hidden items-center gap-4 lg:flex">
        <span><span class="text-ink">{telemetry.memories}</span> <span class="text-faint">memori</span></span>
        <span><span class="text-ink">{telemetry.entities}</span> <span class="text-faint">entitas</span></span>
        <span><span class="text-ink">{telemetry.relations}</span> <span class="text-faint">relasi</span></span>
        <span><span class="text-ink">{telemetry.checkpoints}</span> <span class="text-faint">checkpoint</span></span>
      </span>
    {:else}
      <span class="skeleton h-3 w-56 rounded-sm"></span>
    {/if}
  </div>

  <div class="flex-1"></div>

  <!-- Embedding mode -->
  {#if telemetry}
    <div
      class="hidden items-center gap-2 px-3 font-mono text-[11px] md:flex"
      title={telemetry.embedding.mode === "api"
        ? `Embedding API aktif (${telemetry.embedding.provider}, ${telemetry.embedding.dimension} dimensi)`
        : "Tanpa embedding API: pencarian FTS5 + graph"}
    >
      <BrainCircuit size={14} class={telemetry.embedding.mode === "api" ? "text-violet" : "text-faint"} />
      <span class="text-dim">
        {telemetry.embedding.mode === "api"
          ? `VECTOR ${telemetry.embedding.dimension}d`
          : "FTS5 + GRAPH"}
      </span>
    </div>
  {/if}

  <!-- Session handoff indicator -->
  {#if telemetry?.last_channel}
    <div
      class="hidden items-center gap-2 border-l border-line-soft px-4 font-mono text-[11px] sm:flex"
      title="Channel dan model LLM terakhir yang aktif"
    >
      <Activity size={13} class="text-faint" />
      <span
        class="inline-block h-[7px] w-[7px] rounded-full"
        style="background:{channelColor(telemetry.last_channel)}"
      ></span>
      <span class="text-ink">{telemetry.last_channel}</span>
      <span class="text-faint">•</span>
      <span class="text-dim">{telemetry.last_model ?? "model?"}</span>
      <span class="text-faint">{fmtAgo(telemetry.last_activity_at)}</span>
      <InfoTip
        title="SESSION HANDOFF"
        text="Indikator ini menunjukkan channel dan model LLM terakhir yang aktif. Konteks disinkronkan lintas Telegram, CLI, dan dashboard melalui checkpoint serta memori bersama, jadi saat konektor atau model berganti, sesi baru dapat melanjutkan pekerjaan terakhir tanpa mengulang penjelasan."
        label="Penjelasan indikator Session Handoff"
        placement="bottom-right"
        widthClass="w-[310px]"
      />
    </div>
  {/if}

  <!-- View switch -->
  <nav class="flex items-center gap-1 border-l border-line-soft px-3" aria-label="Tampilan">
    {#each [["graph", "Graph"], ["explorer", "Explorer"]] as [key, label]}
      <button
        class="rounded px-3 py-1.5 text-[12.5px] font-medium transition-colors duration-150 {view ===
        key
          ? 'bg-raised text-ink shadow-[inset_0_0_0_1px_var(--color-line)]'
          : 'text-dim hover:text-ink'}"
        aria-pressed={view === key}
        onclick={() => onView(key as "graph" | "explorer")}
      >
        {label}
      </button>
    {/each}
  </nav>

  <!-- Theme template picker -->
  <div class="flex items-center gap-1.5 border-l border-line-soft px-3">
    <Palette size={14} class="text-faint" />
    <span class="hidden gap-1 md:flex" aria-hidden="true">
      {#each THEMES.find((t) => t.id === themeState.id)?.swatch ?? [] as dot}
        <span
          class="inline-block h-[9px] w-[9px] rounded-full shadow-[inset_0_0_0_1px_var(--color-line)]"
          style="background:{dot}"
        ></span>
      {/each}
    </span>
    <select
      class="cursor-pointer rounded bg-transparent py-1 text-[12px] font-medium text-dim transition-colors duration-150 outline-none hover:text-ink focus-visible:text-ink"
      aria-label="Tema dashboard"
      title="Tema dashboard"
      value={themeState.id}
      onchange={(e) => setTheme(e.currentTarget.value as ThemeId)}
    >
      {#each THEMES as theme}
        <option value={theme.id} class="bg-panel text-ink">{theme.name}</option>
      {/each}
    </select>
  </div>

  <div class="flex items-center gap-1 border-l border-line-soft pr-3 pl-2">
    {#if hasToken}
      <button
        class="rounded p-2 text-dim transition-colors duration-150 hover:bg-hover hover:text-ink"
        title="Token tersimpan di browser — klik untuk menghapus"
        aria-label="Hapus token tersimpan"
        onclick={onClearToken}
      >
        <KeyRound size={15} />
      </button>
    {/if}
    <button
      class="rounded p-2 text-dim transition-colors duration-150 hover:bg-hover hover:text-ink"
      title="Muat ulang data"
      aria-label="Muat ulang data"
      onclick={onRefresh}
    >
      <RefreshCw size={15} />
    </button>
    {#if telemetry}
      <span class="hidden pl-1 font-mono text-[10px] text-faint xl:block">
        v{telemetry.version} · up {fmtUptime(telemetry.uptime_secs)}
      </span>
    {/if}
  </div>
</header>
