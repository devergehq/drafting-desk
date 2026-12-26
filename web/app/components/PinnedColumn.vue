<script setup lang="ts">
import { boardTiles, sectionLabel } from '~/utils/board'
import { pagePeek, pageTally } from '~/utils/focus'
import { plainText } from '~/utils/markdown'
import type { SectionKey } from '~/utils/types'

// Focus's pinned column: the page folded to what you need beside the thread. The same shell
// for the Board and the Workbook; only the top block differs. The Board keeps its counts and
// Review and confirm, with the tiles a click away; the Workbook keeps the page's title, its
// counts and the rows still open, with the sections to switch between.
const props = defineProps<{ view: 'board' | 'workbook', section: SectionKey }>()
const s = useSession()
const d = computed(() => s.desk.value)
const p = computed(() => s.pkg.value)
const peek = ref<SectionKey | null>(null)
const tile = computed(() => d.value && p.value && peek.value ? boardTiles(d.value, p.value).find(t => t.key === peek.value) ?? null : null)
const sec = computed(() => d.value?.sections.find(x => x.key === props.section))
const rows = computed(() => d.value ? pagePeek(d.value, props.section) : [])
const tally = computed(() => d.value ? pageTally(d.value, props.section) : [])
const review = ref<{ show: () => void } | null>(null)
const exitLabel = computed(() => props.view === 'board' ? 'Full Board' : `${d.value ? sectionLabel(d.value, props.section) : ''} page`)

function ask(point: string | null) {
  if (point) s.asked.value = point
}
</script>

<template>
  <aside v-if="d && p" class="pinned panel" data-test="pinned" :data-pinned="view">
    <button class="btn exit" data-test="exit-pinned" @click="s.focus.value = false">← {{ exitLabel }} · Esc</button>
    <template v-if="view === 'board'">
      <p class="eyebrow">Board · pinned while you focus</p>
      <h2>Everything we know about {{ p.session.source_ref ?? plainText(p.session.title) }}</h2>
      <div class="top">
        <span class="chip" :class="{ live: d.counts.needs_you }" data-test="pinned-needs-you"><span class="dot" :class="d.counts.needs_you ? 'open' : 'ok'" /><b>{{ d.counts.needs_you }}</b> need you <span class="faint">{{ d.counts.needs_you - d.counts.to_confirm }} + {{ d.counts.to_confirm }}</span></span>
        <ReviewPanel ref="review" />
      </div>
      <p class="eyebrow">Tiles · click one to peek</p>
      <SectionList :open="peek" @pick="k => peek = peek === k ? null : k">
        <template #after="{ section: k }">
          <div v-if="tile && k === peek" class="peek" data-test="tile-peek"><BoardTile :tile="tile" inner /></div>
        </template>
      </SectionList>
    </template>
    <template v-else>
      <p class="eyebrow">Workbook · pinned while you focus</p>
      <h2>{{ sec?.label }}</h2>
      <p v-if="sec?.heading" class="muted small">{{ plainText(sec.heading) }}</p>
      <div v-if="tally.length" class="tally"><span v-for="t in tally" :key="t.text" class="tag" :class="t.tone">{{ t.text }}</span></div>
      <template v-if="rows.length">
        <p class="eyebrow">Page peek · open on this page</p>
        <button v-for="r in rows" :key="r.key" class="prow" :class="r.tone" :data-peek="r.key" :disabled="!r.point" @click="ask(r.point)">
          <span class="mono n">{{ r.label }}</span>
          <span><InlineText class="t" data-field="pinned-row" :text="r.text" nolinks /><span class="mono sub">{{ r.sub }}</span></span>
        </button>
        <p class="faint small">Click a row to open its question beside the thread. Sheets and agreed rows stay on the page.</p>
      </template>
      <p v-else class="faint small">Nothing open on this page.</p>
      <p class="eyebrow">Sections · click one to switch</p>
      <SectionList :current="section" here="you are here" @pick="s.openSection" />
    </template>
  </aside>
</template>

<style scoped>
.pinned { padding: 14px; display: grid; gap: 8px; align-content: start; height: calc(100vh - var(--top) - var(--said, 0px) - 28px); position: sticky; top: calc(var(--top) + 14px); overflow-y: auto }
.exit { justify-self: start; font-size: 12.5px }
.eyebrow { margin-top: 8px }
h2 { font-size: 17px }
.top { display: flex; gap: 8px; flex-wrap: wrap; align-items: center }
.chip { display: inline-flex; align-items: center; gap: 6px; border: 1px solid var(--line); border-radius: var(--radius); padding: 5px 10px; color: var(--muted); font-size: 13px }
.chip b { font-size: 16px; color: var(--ink) }
.chip.live { border-color: var(--open) }
.top :deep(.review) { display: contents }
.tally { display: flex; gap: 4px; flex-wrap: wrap }
.prow { display: grid; grid-template-columns: 24px 1fr; gap: 8px; text-align: left; font: inherit; font-size: 13px; border: 0; background: var(--open-soft); border-radius: 8px; padding: 7px 10px; cursor: pointer; color: var(--ink) }
.prow.gap { background: var(--gap-soft) }
.prow:disabled { cursor: default }
.prow .n { font-size: 11px; color: var(--muted); padding-top: 2px }
.t { display: block }
.sub { display: block; font-size: 10.5px; color: var(--open); text-transform: uppercase; letter-spacing: .04em }
.prow.gap .sub { color: var(--gap) }
.small { font-size: 12px }
.peek { padding: 2px 0 6px 12px }
</style>
