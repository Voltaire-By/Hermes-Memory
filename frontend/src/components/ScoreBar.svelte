<script lang="ts">
  import type { ScoreBreakdown } from "../lib/types";
  import { SCORE_COLORS, fmtScore } from "../lib/format";
  import InfoTip from "./InfoTip.svelte";

  interface Props {
    score: ScoreBreakdown;
    embeddingMode?: "api" | "fts5-graph";
  }
  let { score, embeddingMode = "fts5-graph" }: Props = $props();

  const vectorText = $derived(
    score.vector === null
      ? embeddingMode === "api"
        ? "Vector membandingkan makna kueri dan memori lewat embedding. Nilai — berarti memori atau kueri ini belum mempunyai vektor, jadi bobotnya dialihkan ke sinyal lain dan tidak dihitung sebagai nol."
        : "Vector membandingkan makna kueri dan memori lewat embedding. Nilai — berarti API key embedding belum diisi, sehingga server berjalan dalam mode FTS5 + Graph. Bobot Vector dialihkan ke sinyal lain, bukan dihitung sebagai nol."
      : "Vector membandingkan makna kueri dan memori lewat embedding, bukan hanya kata yang sama persis. Semakin dekat arah vektornya, semakin tinggi skornya; bobot awalnya 35%.",
  );

  const rows = $derived([
    {
      key: "vector",
      label: "VECTOR",
      value: score.vector,
      color: SCORE_COLORS.vector,
      title: "VECTOR · KEMIRIPAN MAKNA",
      text: vectorText,
      placement: "bottom-left" as const,
    },
    {
      key: "keyword",
      label: "BM25",
      value: score.keyword,
      color: SCORE_COLORS.keyword,
      title: "BM25 · KECOCOKAN KATA",
      text: "BM25 menilai kecocokan kata kueri dengan isi memori melalui indeks FTS5. Kata langka dan kemunculan yang relevan memberi nilai lebih besar; bobot awalnya 25%.",
      placement: "bottom-left" as const,
    },
    {
      key: "graph",
      label: "GRAPH",
      value: score.graph,
      color: SCORE_COLORS.graph,
      title: "GRAPH · KEDEKATAN ENTITAS",
      text: "Graph memberi nilai bila memori terhubung ke entitas yang disebut dalam kueri atau tetangga dekatnya di knowledge graph. Ini membantu menemukan konteks terkait walau kata-katanya berbeda; bobot awalnya 15%.",
      placement: "top-left" as const,
    },
    {
      key: "temporal",
      label: "TEMPORAL",
      value: score.temporal,
      color: SCORE_COLORS.temporal,
      title: "TEMPORAL DECAY · KESEGARAN",
      text: "Temporal Decay menurunkan relevansi memori lama secara bertahap, tetapi memori yang sering diakses tetap dipertahankan. Jadi konteks baru mudah naik tanpa menghapus fakta lama yang masih sering dipakai; bobot awalnya 15%.",
      placement: "top-left" as const,
    },
    {
      key: "importance",
      label: "IMPORTANCE",
      value: score.importance,
      color: SCORE_COLORS.importance,
      title: "IMPORTANCE · PRIORITAS",
      text: "Importance adalah prioritas yang disimpan bersama memori oleh agent atau pengguna. Nilai lebih tinggi membuat fakta penting lebih mudah muncul; bobot awalnya 10%.",
      placement: "top-left" as const,
    },
  ] as const);
</script>

<div class="font-mono text-[10px] leading-none">
  {#each rows as row (row.key)}
    <div class="flex items-center gap-1.5 py-[3px]">
      <span class="flex w-[96px] shrink-0 items-center gap-1 tracking-[0.06em] text-faint">
        <span>{row.label}</span>
        <InfoTip
          title={row.title}
          text={row.text}
          label={`Penjelasan skor ${row.label}`}
          placement={row.placement}
        />
      </span>
      <span class="relative h-[5px] flex-1 overflow-hidden rounded-[2px] bg-line-soft">
        {#if row.value !== null}
          <span
            class="absolute inset-y-0 left-0 rounded-[2px] transition-[width] duration-200 ease-out"
            style="width:{Math.round(row.value * 100)}%;background:{row.color}"
          ></span>
        {/if}
      </span>
      <span class="w-[38px] shrink-0 text-right {row.value === null ? 'text-faint' : 'text-dim'}">
        {fmtScore(row.value)}
      </span>
    </div>
  {/each}
  <div class="mt-1 flex items-center gap-1.5 border-t border-line-soft pt-1.5">
    <span class="w-[96px] shrink-0 tracking-[0.06em] text-dim">TOTAL</span>
    <span class="relative h-[5px] flex-1 overflow-hidden rounded-[2px] bg-line-soft">
      <span
        class="absolute inset-y-0 left-0 rounded-[2px] bg-teal transition-[width] duration-200 ease-out"
        style="width:{Math.round(score.total * 100)}%"
      ></span>
    </span>
    <span class="w-[38px] shrink-0 text-right font-semibold text-teal">
      {fmtScore(score.total)}
    </span>
  </div>
</div>
