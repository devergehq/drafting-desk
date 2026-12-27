<script setup lang="ts">
import { plainText } from '~/utils/markdown'
import { inboxLink, leftOpen } from '~/utils/project'
import { areaOrder, areaState, blockers, forYou, openIn, openWords, whatRests, waitingByArea, isAgentConflict, currentStage, duration, itemTotals, journey, nextAction, PASS_LABEL, PASSES, passCounts, readingMinutes } from '~/utils/projectView'
import type { PassCounts } from '~/utils/projectView'
import { linearTotals, readAt } from '~/utils/linear'
import type { LinearMirror, ProjectArea } from '~/utils/types'

// Project home: where the project stands on the way to a confirmed design document,
// the one thing to do next and why, every area in the order to review it, and what is
// left, by the kind of reading it needs.
const route = useRoute()
const slug = computed(() => String(route.params.slug))
const { view: v, files, error } = useProject(slug, { preview: true })
const { developerName, linear } = useDesk()
const mirror = ref<LinearMirror | null>(null)
onMounted(async () => { mirror.value = await linear(slug.value) })
const linked = computed(() => mirror.value ? linearTotals(mirror.value) : null)

const stages = computed(() => v.value ? journey(v.value, files.value) : [])
const now = computed(() => currentStage(stages.value))
const next = computed(() => v.value ? nextAction(v.value) : null)
const rest = computed(() => v.value && !next.value ? whatRests(v.value, developerName.value) : null)
const open = computed(() => new Map(v.value?.areas.map(a => [a.area, openWords(openIn(a, v.value!, developerName.value))])))
/** Each once: a question of the project can hold keys of several areas. */
const askedTotal = computed(() => (v.value?.inbox.filter(i => i.kind === 'point').length ?? 0) + (b.value?.mine.length ?? 0))
const allConfirmed = (a: ProjectArea) => !!a.items?.total && a.items.confirmed >= a.items.total
const order = computed(() => v.value ? areaOrder(v.value.areas, v.value.inbox) : [])
const waiting = computed(() => waitingByArea(v.value?.inbox ?? []))
const stateOf = (a: Parameters<typeof areaState>[0]) => areaState(a, waiting.value)
const counts = computed(() => v.value ? passCounts(v.value) : null)
const totals = computed(() => v.value ? itemTotals(v.value.areas) : { total: 0, confirmed: 0 })
/** In the areas that are open: a closed one cannot be confirmed, and says itself what was left. */
const left = computed(() => {
  const open = itemTotals((v.value?.areas ?? []).filter(a => a.left_open == null))
  return open.total - open.confirmed
})
const closedLeft = computed(() => (v.value?.areas ?? []).reduce((n, a) => n + (a.left_open ?? 0), 0))
const b = computed(() => v.value ? blockers(v.value.questions, developerName.value) : null)
const readyFiles = computed(() => files.value?.length ? `${files.value.filter(f => f.ready).length}/${files.value.length}` : undefined)

const plan = computed(() => {
  const c = counts.value?.all
  if (!c) return []
  const part = (label: string, hint: string, n: number, keys: (keyof PassCounts)[]) => {
    const sub = { as_written: 0, varied: 0, open: 0, rules: 0, sheets: 0, ...Object.fromEntries(keys.map(k => [k, c[k]])) } as PassCounts
    return { label, hint, n, minutes: readingMinutes(sub) }
  }
  return [
    part('Same as the spec', 'skim, confirm as a batch', c.as_written, ['as_written']),
    part('Read against a ruling or question', 'varied, open, reworded or inferred', c.varied + c.open, ['varied', 'open']),
    part('Decisions, rules, patterns, sheets', 'the design itself', c.rules + c.sheets, ['rules', 'sheets']),
  ]
})
const planMinutes = computed(() => plan.value.reduce((a, p) => a + p.minutes, 0))
const reviewLink = (area: string, pass?: string | null) => ({ path: `/projects/${encodeURIComponent(slug.value)}/areas/${encodeURIComponent(area)}`, query: pass ? { pass } : {} })
const pct = (a: number, b: number) => b ? `${Math.min(100, (100 * a) / b)}%` : '0%'
</script>

<template>
  <TopBar ticket="Project" :title="v ? plainText(v.project.title) : undefined" />
  <main class="page">
    <p v-if="error" class="state error panel" data-test="page-error">{{ error }}</p>
    <p v-if="!error && !v" class="state panel">Loading the project…</p>
    <template v-else-if="v">
      <section class="head">
        <span class="eyebrow">Project · {{ v.project.slug }}</span>
        <h1>{{ plainText(v.project.title) }}</h1>
        <p class="muted">
          <template v-if="v.project.spec_ref">Answers <span class="mono">{{ v.project.spec_ref }}</span>. </template>
          <InlineText v-if="v.project.scope" :text="v.project.scope" />
        </p>
      </section>
      <ProjectTabs :slug="slug" active="home" :blockers="b?.mine.length" :ready="readyFiles" />

      <JourneyRail :stages="stages" :current="now" />

      <div class="grid">
        <div class="main">
          <section v-if="next" class="panel next" data-test="next-action">
            <span class="eyebrow">Next</span>
            <h2>{{ next.waiting || !next.questions.length ? 'Review' : `Answer ${next.questions.length === 1 ? 'a question' : `${next.questions.length} questions`} in` }} {{ plainText(next.area.title) }} <span class="mono faint area">{{ next.area.area }}</span></h2>
            <p class="why">{{ next.reason }}</p>
            <p class="faint">
              <template v-if="next.waiting || !next.questions.length">{{ next.waiting }} item{{ next.waiting === 1 ? '' : 's' }} wait<template v-if="next.waiting === 1">s</template> on you here<template v-if="next.pass">, starting with <b>{{ PASS_LABEL[next.pass].toLowerCase() }}</b></template>.</template>
              <template v-if="next.questions.length">{{ ' ' }}{{ next.questions.length }} question{{ next.questions.length === 1 ? ' waits' : 's wait' }} for your answer<template v-if="next.waiting">: <NuxtLink :to="inboxLink(next.questions[0]!)" class="alink" data-test="next-question">{{ plainText(next.questions[0]!.title) }}</NuxtLink></template>.</template>
              <template v-if="next.area.items">{{ ' ' }}{{ next.area.items.confirmed }} of {{ next.area.items.total }} confirmed so far.</template>
            </p>
            <NuxtLink v-if="!next.waiting && next.questions.length" :to="inboxLink(next.questions[0]!)" class="btn accept go" data-test="open-question">Open the question →</NuxtLink>
            <NuxtLink v-else :to="reviewLink(next.area.area, next.pass)" class="btn accept go" data-test="start-review">Review {{ next.area.area }} →</NuxtLink>
          </section>
          <section v-else-if="rest" class="panel next" :class="{ done: !rest.yours }" data-test="next-action">
            <span class="eyebrow">Next</span>
            <h2>{{ plainText(rest.title) }}</h2>
            <p class="why">{{ rest.why }}</p>
            <NuxtLink :to="`/projects/${slug}/${rest.to}`" class="btn go">Open {{ rest.to === 'blockers' ? 'blockers' : 'the document' }} →</NuxtLink>
          </section>

          <section class="panel map" data-test="area-map">
            <header class="ph">
              <h2>Areas, in the order to review them</h2>
              <span class="faint small">What other areas' design leans on first; held areas last.</span>
            </header>
            <div class="scroll-x">
              <table>
                <thead>
                  <tr><th>#</th><th>Area</th><th>Confirmed</th><th>To confirm, by pass</th><th class="num" title="Refs from other areas' items to this area's design">Leaned on</th><th class="num" title="Open questions of this area, and of the project on its keys">Open qs</th><th>State</th></tr>
                </thead>
                <tbody>
                  <tr v-for="(a, i) in order" :key="a.slug" :data-area="a.area" :class="stateOf(a)">
                    <td class="num faint">{{ stateOf(a) === 'todo' ? i + 1 : '' }}</td>
                    <td>
                      <NuxtLink :to="reviewLink(a.area)" class="alink">{{ plainText(a.title) }}</NuxtLink>
                      <span class="mono faint sub">{{ a.area }} · {{ a.keys }} key{{ a.keys === 1 ? '' : 's' }}</span>
                    </td>
                    <td class="conf">
                      <template v-if="a.items">
                        <span class="mono">{{ a.items.confirmed }} / {{ a.items.total }}</span>
                        <span class="bar"><span :style="{ width: pct(a.items.confirmed, a.items.total) }" /></span>
                      </template>
                      <span v-else class="faint">—</span>
                    </td>
                    <td>
                      <span class="passes">
                        <template v-for="p in PASSES" :key="p.key">
                          <span v-if="counts?.byArea.get(a.area)?.[p.key]" class="pc" :title="p.label">{{ counts.byArea.get(a.area)![p.key] }} <span class="faint">{{ p.short }}</span></span>
                        </template>
                        <span v-if="!counts?.byArea.get(a.area)" class="faint">nothing</span>
                      </span>
                    </td>
                    <td class="num">{{ a.links_in ?? '—' }}</td>
                    <td class="num" data-test="open-questions">{{ a.open_questions ?? 0 }}</td>
                    <td>
                      <div class="tags">
                      <span v-if="stateOf(a) === 'held'" class="tag held" :title="a.hold_reason ?? ''">held</span>
                      <span v-else-if="stateOf(a) === 'done'" class="tag ok">confirmed</span>
                      <span v-else-if="stateOf(a) === 'quiet' && !allConfirmed(a) && !a.answered_points" class="tag" title="Not finished, but nothing here waits on you: it is empty, or its agent is still writing">with its agent</span>
                      <span v-else-if="a === next?.area" class="tag open">next</span>
                      <span v-else-if="stateOf(a) === 'todo' && counts?.byArea.get(a.area)" class="tag">to review</span>
                      <span v-for="o in open.get(a.area)" :key="o.text" class="tag" :class="{ open: o.who === 'you' }" :data-test="`open-${o.who}`">{{ plainText(o.text) }}</span>
                      <span v-if="a.left_open" class="tag" data-test="left-open">{{ leftOpen(a.left_open) }}</span>
                      </div>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </section>
        </div>

        <aside class="side">
          <section class="panel card" data-test="plan">
            <h2>What is left</h2>
            <p class="big"><b>{{ left }}</b> of {{ totals.total }} items to confirm</p>
            <p v-if="askedTotal" class="faint small" data-test="plan-questions">and {{ forYou(askedTotal) }}</p>
            <p v-if="closedLeft" class="faint small">{{ leftOpen(closedLeft) }}</p>
            <ul class="planlist">
              <li v-for="p in plan" :key="p.label">
                <span><b>{{ p.n }}</b> {{ p.label.toLowerCase() }}<span class="faint sub">{{ p.hint }}</span></span>
                <span class="mono">≈ {{ duration(p.minutes) }}</span>
              </li>
            </ul>
            <p class="total"><span>Reading left</span><b class="mono">≈ {{ duration(planMinutes) }}</b></p>
            <p class="faint small">Estimated at 10 s an item for the same-as-spec batch, 1 min an item read against a ruling or question, 2 min a decision, rule, pattern or sheet. Areas the agents are still writing add to it.</p>
          </section>

          <section class="panel card" data-test="blockers-summary">
            <h2>Blockers</h2>
            <ul class="facts">
              <li><b>{{ b?.mine.length ?? 0 }}</b> project questions only you can answer<template v-if="b?.mine.length">, the first {{ b.mine.filter(isAgentConflict).length }} raised by the area agents</template></li>
              <li><b>{{ b?.othersTotal ?? 0 }}</b> with {{ b?.others.length ?? 0 }} other owner{{ b?.others.length === 1 ? '' : 's' }}<template v-if="b?.others[0]">, most with {{ b.others[0].owner }} ({{ b.others[0].questions.length }})</template></li>
              <li><b>{{ v.check.stale_refs.length }}</b> stale ref{{ v.check.stale_refs.length === 1 ? '' : 's' }} for the agents to repoint</li>
              <li v-if="v.areas.some(a => a.hold_reason)"><b>{{ v.areas.filter(a => a.hold_reason).length }}</b> area held outside the project</li>
            </ul>
            <p class="faint small">Open questions don't stop the export: items are designed to the spec and cite the question.</p>
            <NuxtLink :to="`/projects/${slug}/blockers`" class="btn">Open blockers →</NuxtLink>
          </section>

          <section v-if="mirror && linked?.links" class="panel card" data-test="linear-summary">
            <h2>Linear</h2>
            <p class="big"><b>{{ linked.gaps }}</b> gaps no ticket covers</p>
            <ul class="planlist">
              <li v-for="a in mirror.areas.filter(a => a.links)" :key="a.area" :data-linear-area="a.area">
                <NuxtLink :to="{ ...reviewLink(a.area), hash: '#linear' }" class="alink">{{ a.area }}</NuxtLink>
                <span class="mono">{{ a.gaps }} <span class="faint">of {{ a.links }} links</span></span>
              </li>
            </ul>
            <p class="faint small">Ticket states read {{ readAt(linked.fetched_at) }}.</p>
          </section>

          <section class="panel card" data-test="readiness-summary">
            <h2>Document</h2>
            <p v-if="files === null" class="faint">Reading the document…</p>
            <p v-else-if="!files.length" class="faint">This desk can't preview the document yet.</p>
            <template v-else>
              <p class="big"><b>{{ files.filter(f => f.ready).length }}</b> of {{ files.length }} files ready</p>
              <p class="faint small">A file is ready when every item it shows is confirmed and no question of its area is open. Export stays on the CLI.</p>
            </template>
            <NuxtLink :to="`/projects/${slug}/document`" class="btn">Open the document →</NuxtLink>
          </section>
        </aside>
      </div>
    </template>
  </main>
</template>

<style scoped>
.page { margin: 0; padding: 28px 20px 64px; display: grid; gap: 16px }
.head { display: grid; gap: 6px; max-width: 80ch }
.state { padding: 24px; margin: 0 }
.state.error { color: var(--gap) }
.grid { display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: 14px; align-items: start }
.main, .side { display: grid; gap: 14px; min-width: 0 }
.next { padding: 16px 18px; display: grid; gap: 6px; border: 2px solid var(--open) }
.next.done { border-color: var(--accept) }
.next h2 { font-size: 22px; margin: 0 }
.next .area { font-size: 14px; font-weight: 400 }
.why { margin: 0; max-width: 75ch }
.next p { margin: 0 }
.go { justify-self: start; margin-top: 6px; text-decoration: none }
.ph { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; padding: 12px 14px 6px; flex-wrap: wrap }
.ph h2, .card h2 { font-size: 15px; margin: 0 }
.small { font-size: 12px }
table { width: 100%; border-collapse: collapse; font-size: 13.5px }
th, td { text-align: left; padding: 8px 10px; border-top: 1px solid var(--line); vertical-align: middle }
th { font-weight: 500; color: var(--faint); font-size: 12px }
.num { text-align: right; font-variant-numeric: tabular-nums }
.tags { display: flex; flex-wrap: wrap; gap: 4px 5px }
/* A long name breaks inside its tag rather than widening the table past its panel. */
.tags .tag { white-space: normal; overflow-wrap: anywhere }
tr.held td { color: var(--muted) }
tr.done td { opacity: .75 }
.sub { display: block; font-size: 11.5px }
.alink { color: var(--ink); font-weight: 500; text-decoration: none }
.alink:hover { color: var(--agent); text-decoration: underline }
.conf { min-width: 110px }
.conf .mono { font-size: 12px }
.bar { display: block; height: 5px; border-radius: 3px; background: var(--panel-2); overflow: hidden; margin-top: 3px }
.bar span { display: block; height: 100%; background: var(--accept) }
.passes { display: flex; flex-wrap: wrap; gap: 4px 10px; font-size: 12.5px }
.pc { white-space: nowrap; font-variant-numeric: tabular-nums }
.tag.held { background: transparent; border: 1px dashed var(--line-strong) }
.card { padding: 14px 16px; display: grid; gap: 8px }
.card .btn { justify-self: start; text-decoration: none }
.big { margin: 0; font-size: 14px }
.big b { font-size: 24px; font-variant-numeric: tabular-nums }
.planlist, .facts { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; font-size: 13.5px }
.planlist li { display: flex; justify-content: space-between; gap: 8px; align-items: baseline }
.facts b { font-variant-numeric: tabular-nums }
.total { display: flex; justify-content: space-between; margin: 0; padding-top: 8px; border-top: 1px solid var(--line) }
@media (max-width: 1000px) { .grid { grid-template-columns: minmax(0, 1fr) } }
</style>
