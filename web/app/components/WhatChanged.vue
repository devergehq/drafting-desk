<script setup lang="ts">
import { reliance } from '~/utils/review'
import { OnScreen } from '~/utils/shown'
import type { AmendedCause, Decision, ReconfirmCause, Requirement, Sheet, WhatChanged } from '~/utils/types'
import { drawings, named, reasons, saysNow, sinceLine, spots, theirWords } from '~/utils/whatChanged'

// At the top of an item that changed since you last acted on it: why, and what. Once all of it was
// on the screen, a change that came while you were elsewhere needs no second press (DEV-1711). One
// that comes while you look at the item still does.
const props = defineProps<{
  slug: string
  item: { ref: string, hash: string }
  kind: 'requirement' | 'sheet' | 'decision'
  says: Requirement | Sheet | Decision
  what: WhatChanged
  /** Only the item's own words: the page says itself which requirements changed. */
  own?: boolean
}>()
const now = computed(() => saysNow(props.kind, props.says))
const texts = computed(() => props.what.was ? spots(props.what.was, now.value) : [])
const drawn = computed(() => drawings(props.what.was, now.value))
const why = computed(() => reasons(props.what))
const asked = computed(() => theirWords(props.what))
const causes = computed(() => props.own ? [] : props.what.causes)
const isAmended = (c: ReconfirmCause): c is AmendedCause => c.kind === 'amended'
const KIND = { requirement: 'Requirement', sheet: 'Sheet', decision: 'Decision' } as const
/** Its own words are as they were, and something took the place of something else. */
const sameWords = computed(() => !texts.value.length && !drawn.value && props.what.from !== props.item.ref)

const el = ref<HTMLElement | null>(null)
const screen = new OnScreen()
const key = computed(() => JSON.stringify([props.slug, props.item.ref, props.item.hash, props.what]))
function look() {
  const box = el.value
  if (!box || document.hidden || !props.what.whole) return
  // Behind a dialog it is not before them.
  if (document.querySelector('[aria-modal="true"]')) return
  // Until a drawing is there, what is on the screen is not all of it.
  if ([...box.querySelectorAll('.mmd')].some(f => !f.querySelector('svg, .failed'))) return
  const { top, height } = box.getBoundingClientRect()
  if (!screen.look(key.value, height, -top, window.innerHeight - top, performance.now())) return
  useShown().sawChange(readOf(props.slug, [props.item])[0]!, props.own ? [] : named(props.what).map(r => `${props.slug}/${r}`))
}
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => { timer = setInterval(look, 100) })
onUnmounted(() => clearInterval(timer))
</script>

<template>
  <section ref="el" class="what" data-test="what-changed" :data-what="item.ref" aria-label="What changed">
    <p class="since" data-test="what-since">{{ sinceLine(item.ref, what) }}</p>
    <template v-if="what.was || what.from !== item.ref">
      <p v-for="(r, i) in why" :key="i" class="why" data-test="what-why"><InlineText :text="r" /></p>
      <p v-if="!why.length" class="faint" data-test="what-no-why">No reason was recorded.</p>
    </template>
    <p v-if="sameWords" class="faint">Its words are the same.</p>
    <div v-if="drawn" class="two" data-test="what-drawings">
      <div v-for="[name, source] in ([['Before', drawn.was], ['Now', drawn.now]] as const)" :key="name" class="side">
        <h3>{{ name }}</h3>
        <MermaidFigure v-if="source.trim()" :id="`what-${item.ref}-${name}`" :source="source" :title="`${item.ref}, ${name.toLowerCase()}`" />
        <p v-else class="faint">No drawing</p>
      </div>
    </div>
    <div v-for="t in texts" :key="t.name" class="text" :data-what-text="t.name" :data-how="t.how">
      <h3>{{ t.name }}</h3>
      <div v-if="t.how === 'beside'" class="two">
        <div v-for="[name, gone] in ([['Before', 'add'], ['Now', 'del']] as const)" :key="name" class="side">
          <h3>{{ name }}</h3>
          <p class="words"><template v-for="(p, i) in t.parts" :key="i"><template v-if="p.op === gone" /><del v-else-if="p.op === 'del'">{{ p.text }}</del><ins v-else-if="p.op === 'add'">{{ p.text }}</ins><template v-else>{{ p.text }}</template></template></p>
        </div>
      </div>
      <p v-else class="words"><template v-for="(p, i) in t.parts" :key="i"><del v-if="p.op === 'del'">{{ p.text }}</del><ins v-else-if="p.op === 'add'">{{ p.text }}</ins><template v-else>{{ p.text }}</template></template></p>
    </div>
    <div v-for="(c, i) in causes" :key="i" class="text" data-test="what-cause">
      <template v-if="isAmended(c)">
        <h3>{{ c.requirement }} was reworded</h3>
        <p class="small">{{ reliance(c, KIND[kind]) }}</p>
        <CauseDiff :cause="c" />
      </template>
      <p v-else-if="c.kind === 'linked'">Now also answers {{ c.requirement }}<template v-if="c.rationale">: <InlineText :text="c.rationale" /></template></p>
    </div>
    <p v-if="what.refs.length" data-test="what-refs">Now also refers to <span class="mono">{{ what.refs.join(', ') }}</span></p>
    <details v-if="what.reply" data-test="what-reply">
      <summary>What the agent told you</summary>
      <BlockText :text="what.reply.body" />
    </details>
    <details v-if="asked" data-test="what-asked">
      <summary>What you wrote</summary>
      <BlockText :text="asked" />
    </details>
  </section>
</template>

<style scoped>
.what { display: grid; gap: 10px; padding: 12px 14px; border: 1px solid var(--open); border-radius: 8px; background: var(--panel); min-width: 0 }
.what > *, .text, .side { min-width: 0 }
p { margin: 0 }
h3 { margin: 0; font: 500 12px var(--body); letter-spacing: 0; color: var(--muted) }
.since { color: var(--open); font-weight: 600; font-size: 13px }
.why { font-size: 15px; line-height: 1.5; overflow-wrap: anywhere }
.small { font-size: 12.5px }
.text { display: grid; gap: 4px }
.two { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 10px; align-items: start }
.side { display: grid; gap: 4px; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px }
.words { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.55 }
.words del { color: var(--gap); text-decoration-color: var(--gap); background: var(--gap-soft); border-radius: 3px }
.words ins { text-decoration: none; color: var(--accept); background: var(--accept-soft); border-radius: 3px }
details summary { cursor: pointer; font-size: 12.5px; color: var(--agent); width: max-content }
details[open] summary { margin-bottom: 4px }
@media (max-width: 700px) { .two { grid-template-columns: minmax(0, 1fr) } }
</style>
