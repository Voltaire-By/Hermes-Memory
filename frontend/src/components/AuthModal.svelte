<script lang="ts">
  import { KeyRound } from "@lucide/svelte";

  interface Props {
    onSubmit: (token: string) => void;
  }
  let { onSubmit }: Props = $props();
  let token = $state("");
</script>

<div
  class="fixed inset-0 z-40 flex items-center justify-center bg-void/78 backdrop-blur-[3px]"
  role="dialog"
  aria-modal="true"
  aria-label="Autentikasi dashboard"
>
  <form
    class="modal w-[380px] max-w-[92vw] rounded-md border border-line bg-obsidian px-6 py-6 shadow-[0_24px_64px_rgba(0,0,0,0.55)]"
    onsubmit={(e) => {
      e.preventDefault();
      if (token.trim()) onSubmit(token.trim());
    }}
  >
    <div class="flex items-center gap-2.5">
      <span class="rounded border border-line bg-panel p-2 text-teal">
        <KeyRound size={16} />
      </span>
      <div>
        <h2 class="text-[15px] font-semibold">Dashboard terkunci</h2>
        <p class="font-mono text-[10px] tracking-[0.1em] text-faint">
          401 · BEARER TOKEN DIPERLUKAN
        </p>
      </div>
    </div>
    <p class="mt-3.5 text-[12.5px] leading-relaxed text-dim">
      Server ini mengaktifkan <span class="font-mono text-ink">auth_token</span>.
      Masukkan token untuk membuka API dashboard; token disimpan di
      localStorage browser ini saja.
    </p>
    <input
      type="password"
      class="mt-4 w-full rounded border border-line bg-panel px-3 py-2.5 font-mono text-[13px] text-ink focus:border-teal focus:outline-none"
      placeholder="Bearer token"
      bind:value={token}
      autocomplete="current-password"
      aria-label="Bearer token"
    />
    <button
      class="mt-3.5 w-full rounded bg-teal px-4 py-2.5 text-[13px] font-semibold text-[#06201e] transition-opacity duration-150 hover:opacity-90 disabled:opacity-50"
      disabled={!token.trim()}
      type="submit"
    >
      Buka dashboard
    </button>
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
