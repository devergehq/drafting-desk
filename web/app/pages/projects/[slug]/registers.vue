<script setup lang="ts">
import { plainText } from '~/utils/markdown'
import { whatRests } from '~/utils/projectView'
import { areaLine, checkLists, checkSummary, inboxLink, inboxName, isOpenQuestion, KIND_LABEL, keyParts, leftOpen, questionsByOwner, REGISTER_TABS, registerTab, safeUrl, SPEC_STATUS_TONE, whoText } from '~/utils/project'
import type { RegisterTab } from '~/utils/project'
import type { ProjectView } from '~/utils/types'

// The project's registers: every key, rule, ruling and question, and the check, with the
// inbox across areas and the area tiles as they were before the project view (0.7.1).
// Read-only: review and confirm in an area's review, answer on Blockers.
const route = useRoute()
const router = useRouter()
const slug = computed(() => String(route.params.slug))
const { project, developerName } = useDesk()
const view = ref<ProjectView | null>(null)
const error = ref<string | null>(null)

async function load() {
  try {
    view.value = await project(slug.value)
    error.value = null
  }
  catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
// The area agents fill it while you watch, as on the home page.
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  load()
  timer = setInterval(load, 4000)
})
onUnmounted(() => clearInterval(timer))

const tab = computed<RegisterTab>(() => registerTab(route.query.tab))
function setTab(t: RegisterTab) { router.replace({ query: { ...route.query, tab: t === 'requirements' ? undefined : t } }) }

const v = computed(() => view.value)
const owners = computed(() => v.value ? questionsByOwner(v.value.questions) : [])
const lists = computed(() => v.value ? checkLists(v.value.check) : [])
const counts = computed<Record<RegisterTab, number>>(() => ({
  requirements: v.value?.requirements.length ?? 0,
  rules: v.value?.rules.length ?? 0,
  rulings: v.value?.rulings.length ?? 0,
  questions: v.value?.questions.length ?? 0,
  check: lists.value.reduce((a, l) => a + (l.key === 'brought_in' ? 0 : l.rows.length), 0),
}))
const needsYou = computed(() => v.value?.areas.reduce((a, x) => a + x.needs_you, 0) ?? 0)
const sessionOf = (area: string) => v.value?.areas.find(a => a.area === area)?.slug
/** With nothing in the inbox, the same words as on the project's home page. */
const rest = computed(() => whatRests(v.value!, developerName.value))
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
      <ProjectTabs :slug="slug" active="registers" />

      <div class="chips" data-test="project-keys">
        <span class="chip"><b>{{ v.keys.total }}</b> spec key{{ v.keys.total === 1 ? '' : 's' }}</span>
        <span v-for="k in keyParts(v.keys)" :key="k.key" class="chip" :class="[`s-${k.key}`, { held: k.key === 'held' }]" :data-key-status="k.key">
          <span class="dot" :class="SPEC_STATUS_TONE[k.key]" /><b>{{ k.n }}</b> {{ k.label }}
        </span>
        <span class="chip" data-test="keys-covered"><b>{{ v.keys.covered }} / {{ v.keys.total }}</b> covered</span>
        <span class="chip" data-test="keys-confirmed"><b>{{ v.keys.confirmed }} / {{ v.keys.total }}</b> confirmed</span>
      </div>

      <div class="grid">
        <section class="panel inbox" data-test="project-inbox">
          <header class="ph">
            <h2>Project inbox</h2>
            <span class="tag" :class="needsYou ? 'open' : 'ok'">{{ needsYou }} need{{ needsYou === 1 ? 's' : '' }} you</span>
          </header>
          <p class="faint hint">Every open point and item waiting on you, from all areas, ranked by what it blocks.</p>
          <ol v-if="v.inbox.length">
            <li v-for="i in v.inbox" :key="`${i.session}/${i.ref}`" :data-inbox="`${i.area}/${i.ref}`">
              <NuxtLink :to="inboxLink(i)" class="irow">
                <span class="iref mono">{{ i.area }} · {{ inboxName(i) }}</span>
                <InlineText class="ititle" :text="i.title" nolinks />
                <span class="iwhy faint">{{ i.why }}<template v-if="i.blocks"> · <b class="blocks">blocks {{ i.blocks }}</b></template></span>
              </NuxtLink>
            </li>
          </ol>
          <p v-else class="faint empty" data-test="inbox-empty">{{ plainText(rest.title) }}. {{ rest.why }}</p>
        </section>

        <section class="areas" data-test="project-areas">
          <NuxtLink
            v-for="a in v.areas" :key="a.slug" :to="`/sessions/${a.slug}`" class="tile" :class="{ held: a.hold_reason }"
            :data-area="a.area" :data-held="a.hold_reason ? '' : undefined"
          >
            <header>
              <h3>{{ plainText(a.title) }}</h3>
              <span v-if="a.hold_reason" class="tag held" data-test="held">held</span>
              <span v-if="a.left_open" class="tag" data-test="left-open">{{ leftOpen(a.left_open) }}</span>
              <span v-else-if="a.needs_you && !a.hold_reason" class="tag open">{{ a.needs_you }} need{{ a.needs_you === 1 ? 's' : '' }} you</span>
            </header>
            <span class="mono faint">{{ a.area }}</span>
            <span class="line">{{ areaLine(a) }}</span>
            <CoverageBar v-if="!a.hold_reason && a.keys" :coverage="{ ...a.coverage, total: a.keys, covered: a.covered }" />
            <span class="faint small">
              <template v-if="a.hold_reason"><InlineText :text="a.hold_reason" nolinks /></template>
              <template v-else><template v-if="a.left_open == null">{{ a.open_points }} open point{{ a.open_points === 1 ? '' : 's' }} · </template>{{ a.rules }} rule{{ a.rules === 1 ? '' : 's' }} · {{ a.decisions }} decision{{ a.decisions === 1 ? '' : 's' }} · {{ a.sheets }} sheet{{ a.sheets === 1 ? '' : 's' }}</template>
            </span>
          </NuxtLink>
        </section>
      </div>

      <section class="panel registers" data-test="registers">
        <div class="bar">
          <div class="tabs" role="tablist" aria-label="Registers">
            <button v-for="[k, label] in REGISTER_TABS" :key="k" role="tab" :aria-selected="tab === k" :data-test="`register-${k}`" @click="setTab(k)">
              {{ label }} <span class="n" :class="{ hot: k === 'check' && counts.check }">({{ counts[k] }})</span>
            </button>
          </div>
        </div>

        <div v-if="tab === 'requirements'" class="scroll-x">
          <table data-test="register-requirements-table">
            <thead><tr><th>Key</th><th>Area</th><th>Requirement</th><th>Spec</th><th>Covered</th><th>Confirmed</th></tr></thead>
            <tbody>
              <tr v-for="r in v.requirements" :key="r.key" :data-key="r.key" :class="{ gap: !r.covered && r.spec_status !== 'held' }">
                <td class="mono key">{{ r.key }}<span class="faint sub">{{ r.spec_kind }}</span></td>
                <td><NuxtLink :to="{ path: `/sessions/${r.session}`, query: { view: 'workbook', section: 'requirements' } }" class="mono alink">{{ r.area }} · {{ r.ref }}</NuxtLink></td>
                <td class="txt">
                  <InlineText :text="r.text" />
                  <details v-if="r.spec_text" class="spec">
                    <summary class="faint">The spec says<template v-if="r.spec_text === r.text"> the same</template></summary>
                    <InlineText :text="r.spec_text" />
                  </details>
                  <span v-if="r.intent" class="sub">Read by intent: <InlineText :text="r.intent" /></span>
                  <span v-if="r.rulings.length || r.questions.length" class="sub mono">
                    <template v-if="r.rulings.length">ruled {{ r.rulings.join(', ') }}</template><template v-if="r.rulings.length && r.questions.length"> · </template><template v-if="r.questions.length">asked {{ r.questions.join(', ') }}</template>
                  </span>
                </td>
                <td><SpecChip :status="r.spec_status" /></td>
                <td><span class="tag" :class="r.covered ? 'ok' : r.spec_status === 'held' ? '' : 'gap'">{{ r.covered ? 'Covered' : 'Gap' }}</span></td>
                <td><StatusPill :status="r.status" /></td>
              </tr>
            </tbody>
          </table>
          <p v-if="!v.requirements.length" class="faint empty">No spec keys loaded yet.</p>
        </div>

        <div v-else-if="tab === 'rules'" class="scroll-x">
          <table data-test="register-rules-table">
            <thead><tr><th>Alias</th><th>Statement</th><th>Kind</th><th>Layer</th><th>Area</th><th>Status</th></tr></thead>
            <tbody>
              <tr v-for="r in v.rules" :key="`${r.session}/${r.ref}`" :data-rule="r.alias ?? r.ref">
                <td class="mono"><NuxtLink :to="{ path: `/sessions/${r.session}`, query: { view: 'workbook', section: 'decisions', item: r.ref } }" class="alink">{{ r.alias ?? r.ref }}</NuxtLink></td>
                <td class="txt">{{ plainText(r.title) }}</td>
                <td><span class="tag" :class="r.kind === 'design' ? '' : 'agent'">{{ KIND_LABEL[r.kind] }}</span></td>
                <td class="mono">{{ r.layer ?? '—' }}</td>
                <td class="mono">{{ r.area }} · {{ r.ref }}</td>
                <td><StatusPill :status="r.status" /></td>
              </tr>
            </tbody>
          </table>
          <p v-if="!v.rules.length" class="faint empty">No rules, patterns or aliased decisions yet.</p>
        </div>

        <div v-else-if="tab === 'rulings'" class="scroll-x">
          <table data-test="register-rulings-table">
            <thead><tr><th>Ruling</th><th>Who</th><th>Date</th><th>Quote</th><th>Keys</th></tr></thead>
            <tbody>
              <tr v-for="r in v.rulings" :key="r.ref" :data-ruling="r.ref">
                <td class="mono"><a v-if="safeUrl(r.url)" :href="safeUrl(r.url)!" target="_blank" rel="noopener noreferrer" class="alink">{{ r.ref }}</a><template v-else>{{ r.ref }}</template><span v-if="r.source" class="faint sub">{{ r.source }}</span><WrittenBy :of="v.writers?.[`ruling ${r.ref}`]" /></td>
                <td>{{ whoText(r.who, v.came_in?.[`ruling ${r.ref}`]) }}<div><BroughtIn :of="v.came_in?.[`ruling ${r.ref}`]" :url="r.url" /></div></td>
                <td class="num">{{ r.decided_on }}</td>
                <td class="txt quote">“<InlineText :text="r.quote" />”</td>
                <td class="mono">{{ r.keys.join(' ') }}</td>
              </tr>
            </tbody>
          </table>
          <p v-if="!v.rulings.length" class="faint empty">No rulings recorded.</p>
        </div>

        <div v-else-if="tab === 'questions'" class="owners">
          <section v-for="o in owners" :key="o.owner" class="owner" :data-owner="o.owner">
            <h3>{{ o.owner }} <span class="faint n">{{ o.questions.length }} question{{ o.questions.length === 1 ? '' : 's' }}<template v-if="o.open"> · {{ o.open }} open</template></span></h3>
            <div class="scroll-x">
              <table>
                <thead><tr><th>Ref</th><th>State</th><th>Question</th><th>Answer</th></tr></thead>
                <tbody>
                  <tr v-for="q in o.questions" :key="q.ref" :data-question="q.ref">
                    <td class="mono"><a v-if="safeUrl(q.url)" :href="safeUrl(q.url)!" target="_blank" rel="noopener noreferrer" class="alink">{{ q.ref }}</a><template v-else>{{ q.ref }}</template><span v-if="q.keys.length" class="faint sub">{{ q.keys.join(' ') }}</span></td>
                    <td><span class="tag" :class="isOpenQuestion(q.state) ? 'open' : q.state === 'answered' ? 'ok' : ''">{{ q.state === 'draft' ? 'not raised' : q.state }}</span></td>
                    <td class="txt"><InlineText :text="q.question" /> <WrittenBy :of="v.writers?.[`question ${q.ref}`]" /></td>
                    <td class="txt">
                      <template v-if="q.answer"><InlineText :text="q.answer" /><span class="faint sub">{{ [whoText(q.answered_by, v.came_in?.[`question ${q.ref}`]), q.answered_on, q.ruling ? `ruling ${q.ruling}` : null].filter(Boolean).join(' · ') }}</span><BroughtIn :of="v.came_in?.[`question ${q.ref}`]" :url="q.url" /></template>
                      <BroughtIn v-else-if="v.came_in?.[`question ${q.ref}`]" :of="v.came_in[`question ${q.ref}`]" :url="q.url" />
                      <i v-else class="faint">Designed to the spec meanwhile</i>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </section>
          <p v-if="!owners.length" class="faint empty">No questions recorded.</p>
        </div>

        <div v-else class="check" data-test="register-check">
          <p class="csum"><span class="tag" :class="v.check.ok ? 'ok' : 'gap'">{{ checkSummary(v.check) }}</span> <span class="faint">The same lists as <code>drafting-desk project check {{ v.project.slug }}</code>.</span></p>
          <div class="clists">
            <section v-for="l in lists" :key="l.key" class="clist" :data-check="l.key" :class="{ found: l.rows.length }">
              <h3>{{ l.label }} <span class="faint n">{{ l.rows.length }}</span></h3>
              <ul v-if="l.rows.length"><li v-for="r in l.rows" :key="r" class="mono">{{ r }}</li></ul>
              <p v-else class="faint">None</p>
            </section>
          </div>
        </div>
      </section>
      <p v-if="v.check.gaps.length" class="faint foot">Gaps by area: <template v-for="(g, i) in v.check.gaps" :key="g.key"><NuxtLink v-if="sessionOf(g.area)" :to="`/sessions/${sessionOf(g.area)}`" class="alink">{{ g.key }}</NuxtLink><template v-else>{{ g.key }}</template> ({{ g.area }})<template v-if="i < v.check.gaps.length - 1">, </template></template></p>
    </template>
  </main>
</template>

<style scoped>
.page { margin: 0; padding: 28px 20px 64px; display: grid; gap: 18px }
.head { display: grid; gap: 6px; max-width: 80ch }
.state { padding: 24px; margin: 0 }
.state.error { color: var(--gap) }
.chips { display: flex; flex-wrap: wrap; gap: 8px }
.chip { display: inline-flex; align-items: center; gap: 8px; background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 7px 12px; color: var(--muted) }
.chip b { font-size: 18px; color: var(--ink); font-variant-numeric: tabular-nums }
.chip.held { border-style: dashed }
.dot.held { background: transparent; border: 1px dashed var(--muted) }
.dot.agent { background: var(--agent) }
.grid { display: grid; grid-template-columns: minmax(280px, 360px) minmax(0, 1fr); gap: 14px; align-items: start }
.ph { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 12px 14px 4px }
.hint { font-size: 12px; padding: 0 14px 8px }
.inbox ol { list-style: none; margin: 0; padding: 0 8px 8px; display: grid; gap: 4px; max-height: 62vh; overflow-y: auto; overscroll-behavior: contain }
.irow { display: grid; gap: 2px; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px; text-decoration: none; color: var(--ink) }
.irow:hover { border-color: var(--agent-line); background: var(--agent-soft) }
.iref { color: var(--agent); font-size: 11px }
.ititle { font-size: 13px }
.iwhy { font-size: 12px }
.blocks { color: var(--open); font-weight: 600 }
.empty { padding: 14px }
.areas { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 10px }
.tile { display: grid; gap: 6px; align-content: start; background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 12px 14px; text-decoration: none; color: var(--ink) }
.tile:hover { border-color: var(--agent-line) }
.tile header { display: flex; justify-content: space-between; gap: 8px; align-items: flex-start }
.tile.held { border: 1.5px dashed var(--line-strong); background: transparent }
.tile.held h3 { color: var(--muted) }
.tag.held { background: transparent; border: 1px dashed var(--line-strong) }
.line { font-size: 13px }
.small { font-size: 12px }
.bar { padding: 10px 12px; border-bottom: 1px solid var(--line) }
.tabs { display: inline-flex; flex-wrap: wrap; background: var(--panel-2); border: 1px solid var(--line); border-radius: 9px; padding: 3px; gap: 2px }
.tabs button { font: 500 13px var(--body); border: 0; background: transparent; color: var(--muted); padding: 5px 14px; border-radius: 7px; cursor: pointer }
.tabs button[aria-selected="true"] { background: var(--panel); color: var(--ink); box-shadow: 0 1px 2px rgb(0 0 0 / .08) }
.n { color: var(--faint); font-size: 12px; font-weight: 400 }
.n.hot { color: var(--gap) }
.key { white-space: nowrap; color: var(--agent) }
.sub { display: block; font-size: 11.5px; color: var(--faint) }
.txt { overflow-wrap: anywhere; min-width: 24ch }
.spec { font-size: 12.5px; color: var(--muted); margin-top: 2px }
.spec summary { cursor: pointer; font-size: 11.5px }
.alink { color: var(--agent); text-decoration: none }
.alink:hover { text-decoration: underline }
.quote { color: var(--muted) }
.owners { display: grid; gap: 4px; padding-bottom: 8px }
.owner h3 { padding: 14px 14px 8px }
.check { padding: 12px 14px 16px; display: grid; gap: 12px }
.csum { display: flex; gap: 8px; align-items: center; flex-wrap: wrap }
.clists { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 10px }
.clist { border: 1px solid var(--line); border-radius: 8px; padding: 10px 12px; display: grid; gap: 6px; align-content: start }
.clist.found { border-color: var(--open); background: var(--open-soft) }
.clist ul { margin: 0; padding-left: 16px; display: grid; gap: 2px }
.foot { font-size: 12px }
@media (max-width: 900px) { .grid { grid-template-columns: minmax(0, 1fr) } }
</style>
