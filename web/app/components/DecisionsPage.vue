<script setup lang="ts">
import { confirmPlan, decisionGroups, decisionHistory, listedItems, settles, stepRef, TABS, tabCounts } from '~/utils/decisions'
import type { Listed, Tab } from '~/utils/decisions'
import { changeOn, notByKey } from '~/utils/changes'
import { STATUS_LABEL } from '~/utils/desk'
import { plainText } from '~/utils/markdown'
import { isCrossArea, KIND_LABEL } from '~/utils/project'
import { causeText, reliance } from '~/utils/review'
import { shownHash } from '~/utils/shown'
import { inFlight, stageWords, trails } from '~/utils/trail'
import type { Trail } from '~/utils/trail'
import type { AmendedCause, ReconfirmCause } from '~/utils/types'

// Decisions as a list and a detail. On the left, a filtered list grouped by why each item
// needs you; on the right, the selected one: why it is back first, then its options, then
// Confirm, then what happened to it. J and K move through the list and C confirms.
const s = useSession()
const { noSignOff } = useSignIn()
const tab = ref<Tab>('needs')
const counts = computed(() => s.pkg.value ? tabCounts(s.pkg.value) : { needs: 0, confirmed: 0, superseded: 0, all: 0 })
const list = computed(() => s.pkg.value ? decisionGroups(s.pkg.value, s.desk.value, tab.value) : [])
const refs = computed(() => list.value.flatMap(g => g.rows.map(r => r.ref)))

// The selected item is also in the address, so "open D-13" from anywhere lands on it.
const all = computed(() => s.pkg.value ? listedItems(s.pkg.value) : [])
const reading = useReading()
const current = computed<Listed | null>(() => {
  // An agent's new item joins the list; it never takes the place of the one being read.
  const want = refs.value.find(r => r === reading.chosen.value) ?? refs.value[0]
  return all.value.find(l => l.item.ref === want) ?? null
})
/** What changed on it since they last acted on it. */
const what = computed(() => current.value ? s.pkg.value?.what_changed?.[current.value.item.ref] : undefined)
// Project mode: a rule or pattern's badge and fields, and the links that stay in this area.
const special = computed(() => current.value?.kind === 'decision' && (current.value.item.kind === 'rule' || current.value.item.kind === 'pattern') ? current.value.item : null)
const localLinks = computed(() => current.value?.item.links.filter(l => !isCrossArea(l)) ?? [])

// An item asked for by name that this tab hides: show it under All.
watch(reading.chosen, (w) => {
  if (w && !refs.value.includes(w) && all.value.some(l => l.item.ref === w)) tab.value = 'all'
}, { immediate: true, flush: 'sync' })
// The first time there is nothing waiting, open on All rather than an empty list.
watch(counts, (c, was) => { if (!was && c.needs === 0 && c.all) tab.value = 'all' }, { immediate: true })

function select(ref: string | null) {
  if (!ref) return
  reading.choose(ref)
  nextTick(() => document.querySelector(`[data-decision-row="${CSS.escape(ref)}"]`)?.scrollIntoView({ block: 'nearest' }))
}
function pickTab(t: Tab) {
  tab.value = t
  reading.choose(refs.value[0] ?? null)
}

// Choices in flight, the same trails as the agent panel's: one click to the write-up, or to
// the trail while the agent is still writing.
const flying = computed(() => s.desk.value && s.pkg.value ? inFlight(trails(s.desk.value, s.pkg.value)) : [])
function openFlight(t: Trail) {
  if (t.decision && t.stage === 'waiting') select(t.decision.ref)
  else s.openTrail(t.point.ref)
}

const plan = computed(() => s.pkg.value && current.value ? confirmPlan(s.pkg.value, current.value) : null)
reading.follow(() => current.value && { ref: current.value.item.ref, text: (plan.value?.items ?? []).map(i => i.hash).join(' ') || shownHash(current.value.item) },
  () => s.pkg.value ? { item: current.value?.item.ref } : null)
const events = computed(() => s.pkg.value && current.value ? decisionHistory(current.value, s.pkg.value, s.desk.value) : [])
const point = computed(() => current.value?.kind === 'decision' ? settles(s.desk.value, current.value.item.ref, s.pkg.value ?? undefined) : undefined)
const others = computed(() => current.value?.kind === 'decision' ? current.value.item.other_choice ?? [] : [])
const kindWord = computed(() => current.value?.kind === 'sheet' ? 'Sheet' : 'Decision')
const isAmended = (c: ReconfirmCause): c is AmendedCause => c.kind === 'amended'

function confirm() {
  if (plan.value && !s.busy.value && s.developer.value) record(plan.value)
}
const record = (p: NonNullable<typeof plan.value>) => moving(() => s.confirm(p.items))
async function moving(send: () => Promise<boolean>): Promise<boolean> {
  const at = current.value?.item.ref ?? null
  const still = reading.mark()
  const ok = await send()
  // Move on to what is next in the list, as it reads now, unless the reader has moved since.
  if (still() && at && !refs.value.includes(at)) select(refs.value[0] ?? null)
  return ok
}
function revisit() {
  const x = current.value?.item
  if (!x) return
  s.draft(`Please revisit ${x.ref} (${x.title}): `)
}

function confirmByKey(e: KeyboardEvent): string | null {
  const ref = current.value?.item.ref
  if (!ref) return null
  if (!s.developer.value) return `${ref} is not confirmed: ${noSignOff.value ?? 'only you can confirm, once you are signed in.'}`
  const change = s.pkg.value && changeOn(s.pkg.value, ref)
  if (change) return notByKey(change)
  if (!plan.value) return `${ref} has nothing to confirm.`
  if (s.busy.value && reading.refuse(e)) return 'C did nothing, because the page is still busy with the last action.'
  if (!reading.takes(e)) return `${ref} is not confirmed, because the page had just changed. Read it, then press C.`
  record(plan.value)
  return null
}
const move = (by: 1 | -1) => () => { select(stepRef(refs.value, current.value?.item.ref ?? null, by)); return null }
const shortcutNote = useShortcuts({ j: move(1), k: move(-1), c: confirmByKey })
</script>

<template>
  <section v-if="flying.length" class="flight panel" data-test="decisions-in-flight">
    <span class="eyebrow">In flight · {{ flying.length }}</span>
    <button v-for="t in flying" :key="t.point.ref" class="fl" :class="t.stage" :data-flight="t.point.ref" @click="openFlight(t)">
      <span class="tag open">{{ t.point.label }}</span>
      <span class="ft">{{ plainText(t.point.title) }}</span>
      <span class="mono fs">{{ t.decision && t.stage === 'waiting' ? `${t.decision.ref} · ` : '' }}{{ stageWords(t) }}</span>
    </button>
  </section>
  <div v-if="s.pkg.value" class="ld" data-test="decisions-ld">
    <section class="list panel" aria-label="Decisions">
      <div class="tabs" role="tablist">
        <button
          v-for="t in TABS" :key="t.key" role="tab" class="tab" :class="{ on: tab === t.key }" :aria-selected="tab === t.key"
          :data-tab="t.key" @click="pickTab(t.key)"
        >{{ t.label }} <span class="n mono" :class="{ hot: t.key === 'needs' && counts.needs }">{{ counts[t.key] }}</span></button>
      </div>
      <div class="rows">
        <template v-for="g in list" :key="g.key">
          <p class="gtitle mono" :class="g.tone" :data-group="g.key">{{ g.title }} · {{ g.rows.length }}</p>
          <button
            v-for="r in g.rows" :key="r.ref" class="row" :class="{ on: current?.item.ref === r.ref }" :data-ref="r.ref" :data-decision-row="r.ref"
            :aria-current="current?.item.ref === r.ref ? 'true' : undefined" @click="select(r.ref)"
          >
            <span class="mono ref">{{ r.ref }}<template v-if="r.listed.item.alias"> · {{ r.listed.item.alias }}</template></span>
            <span class="rt"><span class="title">{{ plainText(r.title) }}</span><span class="sub" :class="r.tone">{{ r.sub }}</span></span>
            <span v-if="r.waiting" class="dot open" aria-label="waits on you" />
          </button>
        </template>
        <p v-if="!list.length" class="empty faint">{{ tab === 'needs' ? 'Nothing waits on you here.' : 'Nothing here.' }}</p>
      </div>
    </section>

    <section v-if="current" v-shows="readOf(s.slug.value, [{ ref: current.item.ref, hash: shownHash(current.item) }])" class="detail panel" :data-detail="current.item.ref">
      <header class="dh">
        <h2>
          <span class="mono ref">{{ current.item.ref }}</span>
          <span v-if="current.item.alias" class="mono alias" data-test="alias">{{ current.item.alias }}</span>
          <span v-if="special" class="tag agent kind" :data-kind="special.kind">{{ KIND_LABEL[special.kind!] }}</span>
          {{ plainText(current.item.title) }}
        </h2>
        <span class="tag" :class="current.item.status === 'confirmed' ? 'ok' : current.item.status === 'needs_reconfirm' || current.item.status === 'proposed' ? 'open' : ''">{{ STATUS_LABEL[current.item.status] }}</span>
      </header>

      <!-- The requirements that changed are named below it, so a change of theirs is not told by this. -->
      <WhatChanged
        v-if="what && (what.was || what.refs.length || what.from !== current.item.ref)" :key="current.item.ref" own
        :slug="s.slug.value" :item="{ ref: current.item.ref, hash: shownHash(current.item) }" :kind="current.kind" :says="current.item" :what="what"
      />
      <div v-if="current.item.status === 'needs_reconfirm'" class="why" data-test="detail-why">
        <p class="eyebrow">Why it needs you again</p>
        <template v-for="(c, i) in current.item.changed" :key="i">
          <template v-if="isAmended(c)">
            <p>{{ c.requirement }} changed since you confirmed {{ current.item.ref }}. {{ reliance(c, kindWord) }}</p>
            <CauseDiff :cause="c" />
          </template>
          <p v-else>{{ causeText(c, { kind: kindWord, last_confirmed_at: current.item.last_confirmed_at }) }}</p>
        </template>
      </div>
      <div v-else-if="current.item.status === 'proposed' && !current.item.replaces" class="why quiet" data-test="detail-why">
        <p class="eyebrow">Why it needs you</p>
        <OtherChoice v-if="others.length" :of="others" />
        <p v-else-if="point?.answer">The agent wrote this up from your choice of {{ point.answer.option }} on point {{ point.label }}. Confirm it if it says what you meant.</p>
        <p v-else>The agent proposed this. Nothing is agreed until you confirm it.</p>
      </div>

      <dl v-if="special && (special.layer || special.mechanism || special.prevents)" class="rule" data-test="rule-fields">
        <template v-if="special.layer"><dt>Layer</dt><dd class="mono">{{ special.layer }}</dd></template>
        <template v-if="special.mechanism"><dt>Mechanism</dt><dd><InlineText :text="special.mechanism" /></dd></template>
        <template v-if="special.prevents"><dt>Prevents</dt><dd><InlineText :text="special.prevents" /></dd></template>
      </dl>
      <BlockText v-if="current.kind === 'decision' && current.item.context" class="muted" data-field="decision-context" :text="current.item.context" />
      <div v-if="current.kind === 'decision'" class="opts">
        <div class="opt chosen"><span class="eyebrow okc">Chosen</span><b>{{ current.item.chosen.label }}</b><BlockText v-if="current.item.chosen.summary" class="muted" data-field="decision-reason" :text="current.item.chosen.summary" /></div>
        <div v-for="o in current.item.rejected" :key="o.label" class="opt rejected">
          <span class="eyebrow">Rejected</span><b>{{ o.label }}</b>
          <BlockText v-if="o.summary" class="muted" data-field="decision-reason" :text="o.summary" />
          <i class="lost" data-field="rejected-reason">Lost because: <InlineText :text="o.rejected_reason ?? ''" /></i>
        </div>
      </div>
      <SheetCard v-else :sheet="current.item" bare />

      <OtherChoice v-if="current.item.replaces || current.item.status === 'needs_reconfirm'" :of="others" />
      <ItemChange :key="current.item.ref" :item="current.item.ref" :around="moving" />
      <ChangedNote v-if="s.developer.value && plan" :items="readOf(s.slug.value, plan.items)" />
      <div v-if="s.developer.value && plan" class="acts">
        <button class="btn accept" :data-busy="s.busy.value || null" data-test="detail-confirm" v-signs:decision-confirm="{ items: readOf(s.slug.value, plan.items) }" @click="confirm">✓ {{ plan.label }}</button>
        <button class="btn" data-test="revisit" @click="revisit">Ask the agent to revisit</button>
        <span class="keys mono faint">J / K next · C confirm</span>
        <ShortcutNote :text="shortcutNote" />
      </div>
      <div v-else-if="s.developer.value" class="acts">
        <button class="btn" data-test="revisit" @click="revisit">Ask the agent to revisit</button>
        <span class="keys mono faint">J / K next</span>
        <ShortcutNote :text="shortcutNote" />
      </div>
      <SignOffWhy v-else-if="s.canWrite.value && plan" />
      <ItemChips :refs="current.item.refs" :links="current.item.links" />
      <p class="mono faint small">
        Answers {{ localLinks.map(l => l.role === 'satisfies' ? l.requirement : `(${l.requirement})`).join(', ') || 'nothing yet' }}<template v-if="point"> · settles open point {{ point.label }}</template>
      </p>
      <WrittenBy v-if="current.kind === 'decision'" :of="s.pkg.value?.writers?.[current.item.ref]" />

      <div class="hist" data-test="history">
        <p class="eyebrow">History</p>
        <ol>
          <li v-for="(e, i) in events" :key="i"><span class="dot" :class="e.tone" /><span><b>{{ e.title }}</b><span v-if="e.detail" class="faint d">{{ e.detail }}</span></span></li>
        </ol>
      </div>
    </section>
    <section v-else class="detail panel empty"><p class="faint">No decisions yet. Answer an open point and the agent records the decision here for you to confirm.</p></section>
  </div>
</template>

<style scoped>
.flight { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; padding: 8px 12px }
.fl { display: inline-flex; gap: 8px; align-items: center; font: inherit; font-size: 13px; border: 1px solid var(--line); background: var(--panel); border-radius: 8px; padding: 4px 10px; cursor: pointer; max-width: 100% }
.fl.waiting { border-color: var(--open) }
.ft { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 220px }
.fs { font-size: 11px; color: var(--agent) }
.fl.waiting .fs { color: var(--open) }
.ld { display: grid; grid-template-columns: minmax(250px, 0.85fr) minmax(0, 1.4fr); gap: 14px; align-items: start }
.list { display: grid; grid-template-rows: auto minmax(0, 1fr); max-height: calc(100vh - var(--top) - 150px); position: sticky; top: calc(var(--top) + 14px); overflow: hidden }
/* Wraps rather than hides a tab when the list is narrow. */
.tabs { display: flex; flex-wrap: wrap; gap: 2px; padding: 6px; border-bottom: 1px solid var(--line) }
.tab { font: inherit; font-size: 12.5px; border: 0; background: none; border-radius: 7px; padding: 4px 7px; cursor: pointer; color: var(--muted); white-space: nowrap }
.tab.on { background: var(--panel-2); color: var(--ink); box-shadow: 0 1px 2px rgb(0 0 0 / .06) }
.n { font-size: 11px; color: var(--faint) }
.n.hot { color: var(--open) }
.rows { overflow-y: auto; padding: 6px; display: grid; gap: 2px; align-content: start }
.gtitle { font-size: 11px; letter-spacing: .02em; margin: 10px 6px 4px; color: var(--faint) }
.gtitle.open { color: var(--open) }
.row { display: grid; grid-template-columns: 40px 1fr 8px; gap: 8px; align-items: start; text-align: left; font: inherit; color: inherit; background: none; border: 1px solid transparent; border-radius: 8px; padding: 7px 8px; cursor: pointer }
.row:hover { background: var(--panel-2) }
.row.on { border-color: var(--agent-line); background: var(--agent-soft) }
.row .ref { color: var(--agent); font-size: 12px; padding-top: 2px }
.rt { display: grid; gap: 1px; min-width: 0 }
.title { font-weight: 500 }
.sub { font-size: 12px; color: var(--faint) }
.sub.open { color: var(--open) }
.row .dot { margin-top: 7px }
.empty { padding: 14px 8px }
.detail { padding: 16px 18px; display: grid; gap: 14px; align-content: start; min-width: 0 }
.dh { display: flex; justify-content: space-between; gap: 6px 10px; align-items: flex-start; flex-wrap: wrap }
.dh h2 { font-size: 20px }
.dh .ref { color: var(--agent); margin-right: 4px }
.why { background: var(--open-soft); border-radius: 10px; padding: 12px 14px; display: grid; gap: 8px; font-size: 13.5px }
.why.quiet { background: var(--panel-2) }
.opts { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 10px }
.opt { border: 1px solid var(--line); border-radius: 8px; padding: 10px 12px; display: grid; gap: 3px; align-content: start; font-size: 13px }
.opt.chosen { border-color: var(--accept); background: var(--accept-soft) }
.opt.rejected b { color: var(--muted) }
.okc { color: var(--accept) }
.lost { color: var(--muted) }
.acts { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; padding-bottom: 12px; border-bottom: 1px solid var(--line) }
.keys { font-size: 11px }
.small { font-size: 11px }
.hist ol { list-style: none; margin: 0; padding: 0; display: grid; gap: 10px }
.hist li { display: grid; grid-template-columns: 8px 1fr; gap: 10px; align-items: baseline; font-size: 13.5px }
.hist .d { display: block; font-size: 12px }
.dot.ink { background: var(--ink) }
.dot.agent { background: var(--agent) }
@media (max-width: 1350px) { .ld { grid-template-columns: minmax(230px, 0.8fr) minmax(0, 1.2fr) } }
.alias { color: var(--ink); background: var(--panel-2); border-radius: 4px; padding: 0 5px; margin-right: 4px }
.kind { margin-right: 4px; vertical-align: 3px }
.rule { display: grid; grid-template-columns: max-content 1fr; gap: 3px 12px; margin: 0; font-size: 13px; border-left: 3px solid var(--agent-line); padding-left: 10px }
.rule dt { font: 500 10.5px var(--mono); text-transform: uppercase; letter-spacing: .08em; color: var(--faint); padding-top: 2px }
.rule dd { margin: 0 }
</style>
