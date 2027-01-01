<script setup lang="ts">
import { isWaitingPoint, liveEntries, tagTone } from '~/utils/board'
import { isLive } from '~/utils/desk'
import { plainText } from '~/utils/markdown'
import { codeRefs, plainNotes } from '~/utils/words'
import { beginsOpen, inForceFirst, sheetCount } from '~/utils/sheets'
import type { SectionKey, Sheet, Template } from '~/utils/types'

// One section's page, drawn with the template the agent picked for it.
const props = defineProps<{ section: SectionKey }>()
const s = useSession()
const sec = computed(() => s.desk.value?.sections.find(x => x.key === props.section))
const TEMPLATE_LABEL: Record<Template, string> = { notes: 'Notes', frontend: 'Front-end', backend: 'Back-end', requirements: 'Requirements', decisions: 'Decisions' }
const crumb = computed(() => sec.value?.group === 'shape' ? `Shape / ${sec.value.label}` : sec.value?.label ?? '')
const allNotes = computed(() => s.desk.value ? liveEntries(s.desk.value, props.section, 'note') : [])
// On the back-end page, code refs are listed under the diagram rather than with the notes.
const refs = computed(() => s.desk.value && s.pkg.value && sec.value?.template === 'backend' ? codeRefs(s.desk.value, s.pkg.value, props.section) : [])
const notes = computed(() => sec.value?.template === 'backend' ? plainNotes(allNotes.value) : allNotes.value)
const points = computed(() => s.desk.value?.points.filter(p => p.section === props.section && p.state !== 'withdrawn') ?? [])
const openPoints = computed(() => points.value.filter(isWaitingPoint))
const decidedPoints = computed(() => points.value.filter(p => p.state === 'resolved'))
const sheets = computed(() => inForceFirst(s.pkg.value?.sheets.filter(x => x.section === props.section) ?? []))
/** The cards that the reader opened or closed. The others are as the page begins. */
const folded = useFolded()
const key = (x: Sheet) => `${s.slug.value}/${x.ref}`
const inForce = computed(() => sheets.value.filter(x => isLive(x.status)).length)
const isOpen = (x: Sheet) => folded.get(key(x)) ?? beginsOpen(x, inForce.value)
const allOpen = computed(() => sheets.value.every(isOpen))
function foldAll(open: boolean) {
  for (const x of sheets.value) folded.set(key(x), open)
}
const figures = computed(() => s.desk.value?.figures.filter(f => f.section === props.section && !f.withdrawn_reason) ?? [])
</script>

<template>
  <article v-if="sec && s.pkg.value && s.desk.value" class="page" :data-page="section" :data-template="sec.template">
    <header class="head">
      <div class="r1">
        <span class="eyebrow">{{ crumb }}</span>
        <span class="tpl mono" data-test="template">{{ TEMPLATE_LABEL[sec.template] }} template · {{ sec.template_picked ? 'picked by the agent' : 'default' }}</span>
      </div>
      <h1>{{ plainText(sec.heading) || sec.label }}</h1>
      <BlockText v-if="sec.intro" class="muted intro" data-field="intro" :text="sec.intro" />
      <PrCard v-if="section === 'delivery'" />
    </header>

    <!-- Front end: frames with captions and status, then the states table -->
    <template v-if="sec.template === 'frontend'">
      <div v-if="figures.length" class="frames" data-test="frames">
        <figure v-for="f in figures" :key="f.ref" class="frame" :data-ref="f.ref">
          <a :href="`/api/sessions/${s.slug.value}/figures/${f.ref}.png`" target="_blank" rel="noopener"><img :src="`/api/sessions/${s.slug.value}/figures/${f.ref}.png`" :alt="plainText(f.title)" loading="lazy"></a>
          <figcaption>
            <b>{{ plainText(f.title) }}</b>
            <span v-if="f.tag" class="tag" :class="tagTone(f.tag)">{{ f.tag }}</span>
            <InlineText v-if="f.caption" class="muted" data-field="caption" :text="f.caption" />
            <WrittenBy :of="s.pkg.value?.writers?.[f.ref]" />
          </figcaption>
        </figure>
      </div>
      <p v-else class="empty">No frames yet. The agent exports them from pen with <code>drafting-desk figure add</code>.</p>
      <StatesTable :section="section" />
    </template>

    <!-- Back end: the diagram, then each open point as an option table -->
    <template v-else-if="sec.template === 'backend'">
      <div v-if="sheets.length > 1" class="sheetbar" data-test="sheet-bar">
        <span class="muted">{{ sheetCount(sheets) }}. A sheet is one write-up: text, tables or a diagram.</span>
        <button class="btn" data-test="fold-all" @click="foldAll(!allOpen)">{{ allOpen ? 'Close all' : 'Open all' }}</button>
      </div>
      <SheetCard v-for="x in sheets" :key="x.ref" :sheet="x" :closed="!isOpen(x)" @toggle="folded.set(key(x), $event)" />
      <p v-if="!sheets.length" class="empty">No diagram yet. The agent draws one with <code>drafting-desk sheet add --section {{ section }}</code>.</p>
      <section v-if="refs.length" class="panel refs" data-test="code-refs">
        <p class="eyebrow">Where it lives in the code<template v-if="refs[0]?.from === 'sheet'"> · from the sheet's text</template></p>
        <ul>
          <li v-for="r in refs" :key="r.at" :data-ref="r.ref ?? undefined" :data-code-ref="r.at">
            <code>{{ r.at }}</code>
            <InlineText v-if="r.note" class="muted" data-field="ref-note" :text="r.note" />
            <button v-if="r.point" class="linkish mono faint" @click="s.openPoint(r.point)">{{ s.desk.value.points.find(q => q.ref === r.point)?.label ?? r.point }} →</button>
          </li>
        </ul>
      </section>
      <OptionTable v-for="p in points" :key="p.ref" :point="p" />
    </template>

    <RequirementsTable v-else-if="sec.template === 'requirements'" />

    <DecisionsPage v-else-if="sec.template === 'decisions'" />

    <!-- Every template: notes, and anything else filed here -->
    <ul v-if="notes.length" class="notes panel" data-test="notes">
      <li v-for="e in notes" :key="e.ref" :data-ref="e.ref"><span class="dot" :class="tagTone(e.tag)" /><span><InlineText :text="e.text" /><span v-if="e.detail" class="faint"> · <InlineText :text="e.detail" /></span> <WrittenBy :of="s.pkg.value?.writers?.[e.ref]" /></span></li>
    </ul>
    <template v-if="sec.template !== 'backend' && sec.template !== 'decisions'">
      <div v-if="sheets.length > 1" class="sheetbar" data-test="sheet-bar">
        <span class="muted">{{ sheetCount(sheets) }}. A sheet is one write-up: text, tables or a diagram.</span>
        <button class="btn" data-test="fold-all" @click="foldAll(!allOpen)">{{ allOpen ? 'Close all' : 'Open all' }}</button>
      </div>
      <SheetCard v-for="x in sheets" :key="x.ref" :sheet="x" :closed="!isOpen(x)" @toggle="folded.set(key(x), $event)" />
    </template>
    <!-- Only points still waiting are "open". A decided one is a quiet line naming its decision. -->
    <div v-if="sec.template !== 'backend' && openPoints.length" class="plist" data-test="open-points">
      <p class="eyebrow">Open points on this page</p>
      <button v-for="p in openPoints" :key="p.ref" class="prow" :data-open-point="p.ref" @click="s.openPoint(p.ref)">
        <span class="tag open">{{ p.kind === 'scope' ? 'Scope' : p.label }}</span>
        <span>{{ plainText(p.question) }}</span>
        <span class="mono faint">{{ p.state === 'answered' ? 'answered' : 'open' }} →</span>
      </button>
    </div>
    <div v-if="sec.template !== 'backend' && decidedPoints.length" class="plist decided" data-test="decided-points">
      <p class="eyebrow">Decided</p>
      <button v-for="p in decidedPoints" :key="p.ref" class="prow" :data-decided-point="p.ref" @click="s.openPoint(p.ref)">
        <span class="mono faint">{{ p.kind === 'scope' ? 'Scope' : p.label }}</span>
        <span>{{ plainText(p.title) }}</span>
        <span class="mono faint">decided → {{ p.resolved_by }}</span>
      </button>
    </div>
    <p v-if="sec.template === 'notes' && !notes.length && !points.length && !sheets.length" class="empty">Nothing on this page yet. It fills as the agent works.</p>
  </article>
</template>

<style scoped>
.page { display: grid; gap: 14px; align-content: start; min-width: 0 }
.head { display: grid; gap: 6px }
.r1 { display: flex; justify-content: space-between; gap: 10px; flex-wrap: wrap; align-items: center }
.tpl { font-size: 11px; letter-spacing: .06em; text-transform: uppercase; color: var(--agent); background: var(--agent-soft); padding: 3px 8px; border-radius: 6px }
.intro { max-width: 80ch }
.frames { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 14px }
.frame { margin: 0; display: grid; gap: 6px; align-content: start }
.frame img { width: 100%; aspect-ratio: 16 / 11; object-fit: cover; border-radius: 8px; border: 1px solid var(--line); background: #1d1f2b; display: block }
figcaption { display: grid; gap: 4px; justify-items: start; font-size: 13px }
.sheetbar { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 13px }
.notes { list-style: none; margin: 0; padding: 12px 14px; display: grid; gap: 6px }
.notes li { display: grid; grid-template-columns: 8px 1fr; gap: 9px; align-items: baseline }
.plist { display: grid; gap: 6px }
.prow { display: grid; grid-template-columns: auto 1fr auto; gap: 10px; align-items: center; text-align: left; font: inherit; border: 1px solid var(--line); background: var(--panel); border-radius: var(--radius); padding: 8px 12px; cursor: pointer }
.decided .prow { background: none; border-style: dashed; color: var(--muted); font-size: 13px; padding: 5px 12px }
.refs { padding: 12px 14px; display: grid; gap: 6px }
.refs ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 5px }
.refs li { display: flex; gap: 10px; align-items: baseline; flex-wrap: wrap; font-size: 13px }
.refs code { font-size: 12px; background: var(--panel-2); padding: 1px 6px; border-radius: 5px }
.linkish { font-size: 11px; background: none; border: 0; padding: 0; cursor: pointer }
.empty { color: var(--faint); border: 1px dashed var(--line-strong); border-radius: var(--radius); padding: 14px }
</style>
