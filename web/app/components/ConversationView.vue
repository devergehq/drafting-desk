<script setup lang="ts">
import { panelLabel, stateTone } from '~/utils/activity'
import { bullets, isWaitingPoint, sectionLabel, tagTone, threadFor } from '~/utils/board'
import { plainText } from '~/utils/markdown'
import { pointFigures } from '~/utils/words'

// One conversation per open point, at full width, with what the point rests on beside it.
const props = defineProps<{ point: string | null }>()
const s = useSession()
const d = computed(() => s.desk.value)
const waiting = computed(() => d.value?.points.filter(isWaitingPoint) ?? [])
const settled = computed(() => d.value?.points.filter(p => p.state === 'resolved') ?? [])
const current = computed(() => d.value?.points.find(p => p.ref === props.point) ?? waiting.value[0] ?? settled.value[0] ?? null)
const thread = computed(() => d.value && current.value ? threadFor(d.value.messages, { kind: 'point', ref: current.value.ref }) : [])
const criteria = computed(() => current.value?.requirements.map(r => ({ ref: r, text: s.pkg.value?.requirements.find(x => x.ref === r)?.text ?? '' })) ?? [])
const states = computed(() => d.value && current.value ? d.value.entries.filter(e => e.kind === 'state' && e.point === current.value!.ref && !e.withdrawn_reason) : [])
// The frame the agent tied to this point; failing that, the frames on its page, said as such.
const frames = computed(() => d.value && current.value ? pointFigures(d.value, current.value) : { figures: [], linked: false })
const notes = computed(() => d.value && current.value ? d.value.entries.filter(e => e.kind === 'note' && e.point === current.value!.ref && !e.withdrawn_reason) : [])
const decision = computed(() => current.value?.resolved_by ? s.pkg.value?.decisions.find(x => x.ref === current.value!.resolved_by) : null)
const unsentOn = (ref: string) => useDrafts().has(s.draftKey(`point:${ref}`))
// The thread sits under the options, so it opens at the top; after that the same rules as
// the agent panel: a quiet poll never moves it, and new messages follow only at the bottom.
const scroller = ref<HTMLElement | null>(null)
const { unseen, jump } = useStickyScroll(scroller, () => thread.value, { scope: () => current.value?.ref, startAtBottom: false })
</script>

<template>
  <div v-if="d" class="conv" data-test="conversation">
    <nav class="list panel" aria-label="Open points">
      <p class="eyebrow">Open points · {{ d.counts.open_points }}<template v-if="d.counts.scope_questions"> + {{ d.counts.scope_questions }} scope</template></p>
      <button v-for="p in waiting" :key="p.ref" class="pt" :class="{ on: current?.ref === p.ref }" :data-point-row="p.ref" @click="s.openPoint(p.ref)">
        <span class="tag open">{{ p.kind === 'scope' ? 'Scope' : p.label }}</span>
        <span><span class="t">{{ plainText(p.title) }}</span><span v-if="unsentOn(p.ref)" class="tag open" data-test="unsent">Not sent</span><span class="mono faint sec">{{ sectionLabel(d, p.section) }}<template v-if="p.state === 'answered'"> · answered</template></span></span>
      </button>
      <p v-if="!waiting.length" class="faint small">No open points. The agent adds one when a question needs you.</p>
      <template v-if="settled.length">
        <p class="eyebrow settled">Settled</p>
        <button v-for="p in settled" :key="p.ref" class="pt" :class="{ on: current?.ref === p.ref }" :data-point-row="p.ref" @click="s.openPoint(p.ref)">
          <span class="tag ok">{{ p.label }}</span>
          <span><span class="t">{{ plainText(p.title) }}</span><span v-if="unsentOn(p.ref)" class="tag open" data-test="unsent">Not sent</span><span class="mono faint sec">{{ p.resolved_by }}</span></span>
        </button>
      </template>
      <p class="faint small foot">One conversation per open point. The agent posts; you decide.</p>
    </nav>

    <section v-if="current" v-shows="readOf(s.slug.value, [{ ref: current.ref, hash: current.content_hash }])" class="main panel" :data-thread="current.ref">
      <header class="th">
        <div class="r1">
          <span class="tag" :class="current.state === 'resolved' ? 'ok' : 'open'">{{ current.kind === 'scope' ? 'Scope question' : `Open point ${current.label}` }}</span>
          <h1>{{ plainText(current.question) }}</h1>
          <span class="state mono" data-test="thread-agent-state"><span class="dot" :class="stateTone(d.activity.state)" /> {{ panelLabel(d.activity.state) }}</span>
        </div>
        <BlockText v-if="current.context" class="muted" data-field="point-context" :text="current.context" />
        <WrittenBy :of="s.pkg.value?.writers?.[current.ref]" />
        <OpenAgain :point="current" />
      </header>
      <div ref="scroller" class="scroll" data-test="conversation-thread">
        <ChangedNote v-if="s.developer.value && current.state === 'open'" :items="readOf(s.slug.value, [{ ref: current.ref, hash: current.content_hash }])" then="choose" />
        <HeardNote :point="current" />
        <WithdrawNote :point="current" />
        <div class="options">
          <div v-for="o in current.options" :key="o.label" class="option" :class="{ was: current.answer?.option === o.label }" :data-option="o.label">
            <span class="eyebrow">Option {{ o.label }}</span>
            <h3>{{ plainText(o.title) }}</h3>
            <BlockText v-if="o.summary" class="muted" data-field="option-summary" :text="o.summary" />
            <template v-if="o.cost">
              <span class="eyebrow">What it costs</span>
              <ul data-field="option-cost"><li v-for="c in bullets(o.cost)" :key="c"><InlineText :text="c" /></li></ul>
            </template>
            <template v-if="o.undo"><span class="eyebrow">How hard to undo</span><BlockText data-field="option-undo" :text="o.undo" /></template>
            <button
              v-if="s.developer.value && current.state === 'open'" class="btn accept" :data-busy="s.busy.value || null"
              :data-choose="`${current.ref}:${o.label}`" v-signs:choose-here="{ on: o.label, items: readOf(s.slug.value, [{ ref: current.ref, hash: current.content_hash }]) }" @click="s.choose(current.ref, o.label, current.content_hash)"
            >✓ Choose {{ o.label }}</button>
          </div>
        </div>
        <SignOffWhy v-if="current.state === 'open' && s.canWrite.value" />
        <p v-if="s.closed.value && current.state === 'open'" class="faint" data-test="closed-why">Closed: reopen the session to choose.</p>
        <p v-if="current.state === 'answered'" class="answered" data-test="answered">You chose {{ current.answer?.option }}.<template v-if="current.answer?.heard"> Said in the conversation.</template></p>
        <TrailNote v-if="current.state === 'answered' || current.state === 'resolved'" :point="current.ref" />
        <DecisionCard v-if="decision" :decision="decision" />
        <MessageList :messages="thread" />
        <NewPill :count="unseen" @jump="jump" />
      </div>
      <Composer :section="current.section" :ref-id="current.ref" :placeholder="`Answer open point ${current.label}, or ask about it…`" :with-not-yet="true" />
    </section>
    <section v-else class="main panel empty"><p class="faint">Nothing to talk through yet.</p></section>

    <aside v-if="current" class="rail panel" data-test="context-rail">
      <p class="eyebrow">On this point</p>
      <div v-if="frames.figures.length" class="frames" data-test="point-figures" :data-linked="frames.linked">
        <p v-if="!frames.linked" class="faint small">On the {{ sectionLabel(d, current.section) }} page</p>
        <figure v-for="f in frames.figures" :key="f.ref" class="frame" :data-figure="f.ref">
          <a :href="`/api/sessions/${s.slug.value}/figures/${f.ref}.png`" target="_blank" rel="noopener"><img :src="`/api/sessions/${s.slug.value}/figures/${f.ref}.png`" :alt="plainText(f.title)"></a>
          <figcaption>{{ plainText(f.title) }}<span v-if="f.caption" class="faint" data-field="caption"> · <InlineText :text="f.caption" /></span></figcaption>
        </figure>
      </div>
      <template v-if="criteria.length">
        <p class="eyebrow">Criteria</p>
        <ul class="dl"><li v-for="c in criteria" :key="c.ref"><span class="dot open" /><span><span class="mono">{{ c.ref }}</span> · <InlineText data-field="criterion" :text="c.text" /></span></li></ul>
      </template>
      <template v-if="states.length">
        <p class="eyebrow">States</p>
        <ul class="dl"><li v-for="e in states" :key="e.ref"><span class="dot" :class="tagTone(e.tag)" /><span><InlineText :text="e.text" /> <WrittenBy :of="s.pkg.value?.writers?.[e.ref]" /></span></li></ul>
      </template>
      <template v-if="notes.length">
        <p class="eyebrow">Where this lives</p>
        <ul class="dl mono small"><li v-for="e in notes" :key="e.ref"><span class="dot" /><span><InlineText :text="e.text" /><template v-if="e.detail"> · <InlineText :text="e.detail" /></template> <WrittenBy :of="s.pkg.value?.writers?.[e.ref]" /></span></li></ul>
      </template>
      <button class="btn quiet" @click="s.openSection(current.section)">Open the {{ sectionLabel(d, current.section) }} page →</button>
    </aside>
  </div>
</template>

<style scoped>
.conv { display: grid; grid-template-columns: 260px minmax(0, 1fr) 300px; gap: 14px; height: calc(100vh - var(--top) - var(--said, 0px) - 28px) }
.list, .rail { padding: 14px; display: grid; gap: 6px; align-content: start; overflow-y: auto }
.pt { display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: start; font: inherit; color: inherit; text-align: left; background: transparent; border: 1px solid transparent; border-radius: 8px; padding: 8px; cursor: pointer }
.pt:hover { background: var(--panel-2) }
.pt.on { border-color: var(--agent-line); background: var(--agent-soft) }
.t { display: block; font-weight: 500 }
.sec { display: block; font-size: 11px }
.settled { margin-top: 12px }
.small { font-size: 12.5px }
.foot { margin-top: 14px }
.main { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; overflow: hidden; padding: 0 0 var(--inset) }
.main > :deep(.composer) { padding: 0 14px }
.th { padding: 14px 18px; border-bottom: 1px solid var(--line); background: linear-gradient(180deg, var(--agent-soft), transparent); display: grid; gap: 6px }
.r1 { display: flex; gap: 12px; align-items: center; flex-wrap: wrap }
.r1 h1 { font-size: 21px; flex: 1; min-width: 240px }
.state { font-size: 11.5px; color: var(--muted); display: inline-flex; gap: 6px; align-items: center }
.scroll { overflow-y: auto; padding: 16px 18px; display: grid; gap: 16px; align-content: start }
.options { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 12px }
.option { border: 1px solid var(--line); border-radius: var(--radius); padding: 12px 14px; display: grid; gap: 5px; align-content: start; justify-items: start }
.option.was { border-color: var(--accept); background: var(--accept-soft) }
.option ul { margin: 0; padding-left: 16px }
.answered { color: var(--accept); font-weight: 500 }
.empty { display: grid; place-items: center }
.frames { display: grid; gap: 6px; margin-bottom: 8px }
.frame { margin: 0 0 6px; display: grid; gap: 4px; font-size: 12.5px }
.frame img { width: 100%; border-radius: 8px; border: 1px solid var(--line); background: #1d1f2b }
.dl { list-style: none; margin: 0 0 8px; padding: 0; display: grid; gap: 5px }
.dl li { display: grid; grid-template-columns: 8px 1fr; gap: 8px; align-items: baseline; font-size: 13px }
@media (max-width: 1200px) { .conv { grid-template-columns: 220px minmax(0, 1fr) } .rail { display: none } }
</style>
