<script lang="ts">
  import { CircleHelp } from "@lucide/svelte";

  interface Props {
    title: string;
    text: string;
    label?: string;
    placement?: "bottom-left" | "bottom-right" | "top-left" | "top-right";
    widthClass?: string;
  }

  let {
    title,
    text,
    label = "Penjelasan",
    placement = "bottom-left",
    widthClass = "w-[280px]",
  }: Props = $props();

  let open = $state(false);

  const placementClass = $derived(
    {
      "bottom-left": "top-full left-0 mt-2 origin-top-left",
      "bottom-right": "top-full right-0 mt-2 origin-top-right",
      "top-left": "bottom-full left-0 mb-2 origin-bottom-left",
      "top-right": "bottom-full right-0 mb-2 origin-bottom-right",
    }[placement],
  );
</script>

<span class="relative inline-flex shrink-0 align-middle">
  <button
    type="button"
    class="inline-flex h-[18px] w-[18px] items-center justify-center rounded-full text-faint transition-colors duration-150 hover:bg-hover hover:text-teal focus-visible:text-teal"
    aria-label={label}
    aria-expanded={open}
    onmouseenter={() => (open = true)}
    onmouseleave={() => (open = false)}
    onclick={(event) => {
      event.stopPropagation();
      open = !open;
    }}
    onfocus={() => (open = true)}
    onblur={() => (open = false)}
  >
    <CircleHelp size={13} strokeWidth={1.8} />
  </button>

  {#if open}
    <span
      class="info-tip absolute z-[90] block {widthClass} max-w-[calc(100vw-32px)] rounded border border-line bg-[#0b1017]/98 px-3.5 py-3 text-left shadow-[0_18px_44px_rgba(0,0,0,0.52)] backdrop-blur {placementClass}"
      role="tooltip"
    >
      <span class="block font-mono text-[9.5px] tracking-[0.14em] text-teal">
        {title}
      </span>
      <span class="mt-1.5 block font-display text-[12px] leading-relaxed font-normal tracking-normal text-dim normal-case">
        {text}
      </span>
    </span>
  {/if}
</span>

<style>
  .info-tip {
    animation: info-tip-in 160ms cubic-bezier(0.23, 1, 0.32, 1);
  }

  @keyframes info-tip-in {
    from {
      opacity: 0;
      transform: translateY(3px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .info-tip {
      animation: none;
    }
  }
</style>
