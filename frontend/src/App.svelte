<script lang="ts">
  import { onMount } from "svelte";
  import { api, AuthError, eventsUrl, getToken, setToken } from "./lib/api";
  import type { ActivityEvent, Checkpoint, GraphSnapshot, Telemetry } from "./lib/types";
  import {
    CHANNEL_COLORS,
    ENTITY_COLORS,
    channelColor,
    entityColor,
    namespaceColor,
  } from "./lib/format";
  import TelemetryBar from "./components/TelemetryBar.svelte";
  import GraphCanvas, { type Selection } from "./components/GraphCanvas.svelte";
  import Inspector from "./components/Inspector.svelte";
  import ActiveContext from "./components/ActiveContext.svelte";
  import Explorer from "./components/Explorer.svelte";
  import AuthModal from "./components/AuthModal.svelte";
  import AddMemoryModal from "./components/AddMemoryModal.svelte";
  import CheckpointModal from "./components/CheckpointModal.svelte";

  let telemetry = $state<Telemetry | null>(null);
  let snapshot = $state<GraphSnapshot | null>(null);
  let checkpoints = $state<Checkpoint[]>([]);
  let online = $state(true);
  let loadError = $state<string | null>(null);
  let view = $state<"graph" | "explorer">("graph");
  let selection = $state<Selection>(null);
  let authNeeded = $state(false);
  let hasToken = $state(getToken() !== null);
  let showAddMemory = $state(false);
  let checkpointEdit = $state<Checkpoint | null | undefined>(undefined);
  let refreshKey = $state(0);
  // Live Neural Pulse: latest activity event + stream state.
  let pulse = $state<{ event: ActivityEvent; nonce: number } | null>(null);
  let eventsLive = $state(false);

  // Filters: null = all. Toggling a chip isolates / restores.
  let namespaceFilter = $state<Set<string> | null>(null);
  let channelFilter = $state<Set<string> | null>(null);

  const namespaceNames = $derived(
    telemetry?.namespaces.map((n) => n.namespace) ?? [],
  );
  const channelNames = $derived(telemetry?.channels.map((c) => c.channel) ?? []);
  const entityTypes = $derived(
    [...new Set((snapshot?.nodes ?? []).map((n) => n.type))].sort(),
  );

  async function loadAll() {
    try {
      const [tel, graph, cps] = await Promise.all([
        api.telemetry(),
        api.graph(),
        api.checkpoints(10),
      ]);
      telemetry = tel;
      snapshot = graph;
      checkpoints = cps.checkpoints;
      online = true;
      loadError = null;
      authNeeded = false;
    } catch (err) {
      if (err instanceof AuthError) {
        authNeeded = true;
        online = true;
      } else {
        online = false;
        loadError = err instanceof Error ? err.message : String(err);
      }
    }
  }

  async function refresh() {
    refreshKey++;
    await loadAll();
  }

  function toggleFilter(
    current: Set<string> | null,
    value: string,
  ): Set<string> | null {
    if (!current) return new Set([value]);
    const next = new Set(current);
    if (next.has(value)) next.delete(value);
    else next.add(value);
    return next.size === 0 ? null : next;
  }

  function onAuthError() {
    authNeeded = true;
  }

  async function submitToken(token: string) {
    setToken(token);
    hasToken = true;
    authNeeded = false;
    await loadAll();
    if (authNeeded) {
      // Token rejected: keep modal open, drop the bad token.
      setToken(null);
      hasToken = false;
    } else {
      disconnectEvents();
      connectEvents();
    }
  }

  // ---- Live Neural Pulse event stream (SSE) ----------------------
  let eventSource: EventSource | null = null;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  let reconnectDelay = 1000;
  let refreshTimer: ReturnType<typeof setTimeout> | null = null;

  function scheduleRefresh() {
    // Let the pulse finish travelling on the current graph before
    // new nodes/checkpoints land (positions are preserved anyway).
    if (refreshTimer) clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => loadAll(), 1700);
  }

  function connectEvents() {
    if (eventSource || authNeeded) return;
    const source = new EventSource(eventsUrl());
    eventSource = source;
    source.addEventListener("open", () => {
      eventsLive = true;
      reconnectDelay = 1000;
    });
    source.addEventListener("activity", (raw) => {
      try {
        const event = JSON.parse((raw as MessageEvent).data) as ActivityEvent;
        pulse = { event, nonce: (pulse?.nonce ?? 0) + 1 };
        if (event.activity !== "recall") scheduleRefresh();
      } catch {
        /* malformed event: ignore, stream stays up */
      }
    });
    source.addEventListener("error", () => {
      eventsLive = false;
      source.close();
      if (eventSource === source) eventSource = null;
      if (authNeeded) return; // token prompt owns recovery
      reconnectTimer = setTimeout(connectEvents, reconnectDelay);
      reconnectDelay = Math.min(15000, reconnectDelay * 2);
    });
  }

  function disconnectEvents() {
    eventSource?.close();
    eventSource = null;
    eventsLive = false;
    if (reconnectTimer) clearTimeout(reconnectTimer);
  }

  onMount(() => {
    loadAll().then(connectEvents);
    const timer = setInterval(async () => {
      // Telemetry heartbeat; full reload only on demand/mutation.
      try {
        telemetry = await api.telemetry();
        online = true;
      } catch (err) {
        if (err instanceof AuthError) authNeeded = true;
        else online = false;
      }
    }, 15000);
    return () => {
      clearInterval(timer);
      disconnectEvents();
      if (refreshTimer) clearTimeout(refreshTimer);
    };
  });
</script>

<div class="flex h-dvh flex-col bg-void">
  <TelemetryBar
    {telemetry}
    {online}
    {view}
    {hasToken}
    onView={(v) => (view = v)}
    onRefresh={refresh}
    onClearToken={() => {
      setToken(null);
      hasToken = false;
      disconnectEvents();
      loadAll().then(connectEvents);
    }}
  />

  {#if loadError && !telemetry}
    <div class="flex flex-1 items-center justify-center px-6">
      <div class="max-w-md text-center">
        <p class="font-mono text-[11px] tracking-[0.14em] text-rose">SERVER TIDAK TERJANGKAU</p>
        <p class="mt-2 text-[13.5px] leading-relaxed text-dim">
          Dashboard tidak bisa menghubungi API hermes-memory ({loadError}).
          Pastikan binary berjalan, lalu coba lagi.
        </p>
        <button
          class="mt-4 rounded border border-line px-4 py-2 text-[12.5px] text-ink transition-colors duration-150 hover:border-teal/60"
          onclick={refresh}
        >
          Coba lagi
        </button>
      </div>
    </div>
  {:else if view === "graph"}
    <main class="relative flex min-h-0 flex-1">
      <!-- Graph column -->
      <section class="relative min-w-0 flex-1 bg-obsidian" aria-label="Knowledge graph">
        <!-- Filter bar -->
        <div
          class="absolute top-0 right-0 left-0 z-10 flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3"
        >
          <div class="flex items-center gap-1.5">
            <span class="mr-0.5 font-mono text-[9.5px] tracking-[0.14em] text-faint">
              NAMESPACE
            </span>
            {#each namespaceNames as ns (ns)}
              {@const active = !namespaceFilter || namespaceFilter.has(ns)}
              <button
                class="rounded-sm border px-2 py-1 font-mono text-[10.5px] transition-opacity duration-150 {active
                  ? ''
                  : 'opacity-35'}"
                style="color:{namespaceColor(ns)};border-color:color-mix(in srgb, {namespaceColor(ns)} 40%, transparent);background:color-mix(in srgb, {namespaceColor(ns)} 8%, transparent)"
                aria-pressed={active}
                onclick={() => (namespaceFilter = toggleFilter(namespaceFilter, ns))}
              >
                {ns}
              </button>
            {/each}
          </div>
          <div class="flex items-center gap-1.5">
            <span class="mr-0.5 font-mono text-[9.5px] tracking-[0.14em] text-faint">
              CHANNEL
            </span>
            {#each channelNames as ch (ch)}
              {@const active = !channelFilter || channelFilter.has(ch)}
              <button
                class="flex items-center gap-1.5 rounded-sm border border-line px-2 py-1 font-mono text-[10.5px] text-dim transition-opacity duration-150 {active
                  ? ''
                  : 'opacity-35'}"
                aria-pressed={active}
                onclick={() => (channelFilter = toggleFilter(channelFilter, ch))}
              >
                <span
                  class="inline-block h-[6px] w-[6px] rotate-45"
                  style="background:{channelColor(ch)}"
                ></span>
                {ch}
              </button>
            {/each}
          </div>
          {#if namespaceFilter || channelFilter}
            <button
              class="font-mono text-[10.5px] text-teal hover:underline"
              onclick={() => {
                namespaceFilter = null;
                channelFilter = null;
              }}
            >
              reset filter
            </button>
          {/if}
        </div>

        <GraphCanvas
          {snapshot}
          namespaces={namespaceFilter}
          channels={channelFilter}
          {selection}
          {pulse}
          {eventsLive}
          onSelect={(sel) => (selection = sel)}
        />

        <!-- Legend -->
        {#if entityTypes.length > 0}
          <div
            class="pointer-events-none absolute top-14 left-4 rounded border border-line-soft bg-obsidian/82 px-3 py-2.5 backdrop-blur"
          >
            <div class="font-mono text-[9px] tracking-[0.14em] text-faint">TIPE ENTITAS</div>
            <ul class="mt-1.5 space-y-1">
              {#each entityTypes as type (type)}
                <li class="flex items-center gap-2 text-[11px] text-dim">
                  <span
                    class="inline-block h-[8px] w-[8px] rounded-full border-[1.5px]"
                    style="border-color:{entityColor(type)};background:color-mix(in srgb, {entityColor(type)} 20%, transparent)"
                  ></span>
                  {type}
                </li>
              {/each}
              <li class="flex items-center gap-2 pt-0.5 text-[11px] text-dim">
                <span class="inline-block h-[7px] w-[7px] rotate-45 bg-dim"></span>
                memori (warna = channel)
              </li>
            </ul>
          </div>
        {/if}
      </section>

      <!-- Right rail: active context -->
      <aside
        class="hidden w-[384px] shrink-0 flex-col border-l border-line bg-obsidian lg:flex"
      >
        <ActiveContext
          {checkpoints}
          onEdit={(cp) => (checkpointEdit = cp)}
          onNew={() => (checkpointEdit = null)}
        />
      </aside>

      {#if selection}
        <Inspector
          {selection}
          {snapshot}
          onSelect={(sel) => (selection = sel)}
          onClose={() => (selection = null)}
          onChanged={refresh}
          {onAuthError}
        />
      {/if}
    </main>
  {:else}
    <main class="relative flex min-h-0 flex-1 bg-obsidian">
      <Explorer
        namespaces={namespaceNames}
        channels={channelNames}
        embeddingMode={telemetry?.embedding.mode ?? "fts5-graph"}
        onSelect={(sel) => (selection = sel)}
        onAddMemory={() => (showAddMemory = true)}
        onChanged={refresh}
        {onAuthError}
        {refreshKey}
      />
      {#if selection}
        <Inspector
          {selection}
          {snapshot}
          onSelect={(sel) => (selection = sel)}
          onClose={() => (selection = null)}
          onChanged={refresh}
          {onAuthError}
        />
      {/if}
    </main>
  {/if}
</div>

{#if authNeeded}
  <AuthModal onSubmit={submitToken} />
{/if}
{#if showAddMemory}
  <AddMemoryModal
    namespaces={namespaceNames}
    onClose={() => (showAddMemory = false)}
    onSaved={refresh}
    {onAuthError}
  />
{/if}
{#if checkpointEdit !== undefined}
  <CheckpointModal
    existing={checkpointEdit}
    namespaces={namespaceNames}
    onClose={() => (checkpointEdit = undefined)}
    onSaved={refresh}
    {onAuthError}
  />
{/if}
