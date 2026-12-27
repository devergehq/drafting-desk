<script setup lang="ts">
import { homeTabs, outcomeWord } from '~/utils/close'
import { sessionState } from '~/utils/desk'
import { plainText } from '~/utils/markdown'
import { groupByProject, leftOpen, projectLine } from '~/utils/project'
import { shortDate } from '~/utils/review'
import type { ProjectSummary, SessionSummary } from '~/utils/types'

const { sessions, projects } = useDesk()
const TONE = { gap: 'gap', proposed: 'open', confirmed: 'ok', info: '' } as const
const list = ref<SessionSummary[] | null>(null)
const error = ref<string | null>(null)
const plist = ref<ProjectSummary[]>([])

async function load() {
  try {
    // A binary from before project mode answers no projects, and every session is loose.
    const [l, p] = await Promise.all([sessions(), projects()])
    list.value = l
    plist.value = p
    error.value = null
  }
  catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  load()
  timer = setInterval(load, 4000)
})
onUnmounted(() => clearInterval(timer))

// Active by default; Closed in its own tab. The search runs across both, so a match in the
// other tab is counted on it, and named when this one has none.
const route = useRoute()
const router = useRouter()
const tab = computed<'active' | 'closed'>(() => route.query.tab === 'closed' ? 'closed' : 'active')
function setTab(t: 'active' | 'closed') { router.replace({ query: { ...route.query, tab: t === 'closed' ? 'closed' : undefined } }) }
const q = ref('')
const tabs = computed(() => homeTabs(list.value ?? [], q.value))
const rows = computed(() => tabs.value[tab.value])
// Active sessions under their project, then the ones with no project, as before.
const grouped = computed(() => groupByProject(rows.value, plist.value))
const blocks = computed(() => grouped.value.groups.length
  ? [...grouped.value.groups.map(g => ({ key: g.slug, group: g, rows: g.sessions })), ...(grouped.value.loose.length ? [{ key: '', group: null, rows: grouped.value.loose }] : [])]
  : [{ key: '', group: null, rows: rows.value }])
const other = computed(() => tab.value === 'active' ? tabs.value.closed.length : tabs.value.active.length)

function when(iso: string) {
  return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
}
</script>

<template>
  <TopBar />
  <main class="page">
    <section class="head">
      <span class="eyebrow">Sessions</span>
      <h1>Everything on the desk</h1>
      <p class="muted">
        Each session is one ticket or idea, drafted with Claude before any code. The agent makes every change; you decide.
        Start one from a Claude Code session with the <code>drafting-desk</code> skill.
      </p>
    </section>

    <div class="panel">
      <p v-if="error" class="state error" data-test="page-error">{{ error }}</p>
      <p v-if="list === null && !error" class="state">Loading sessions…</p>
      <div v-else-if="list?.length === 0" class="state empty">
        <h2>No sessions yet</h2>
        <p class="muted">In Claude Code, ask for a drafting session on a ticket, e.g. <code>/drafting-desk DEV-1290</code>. It appears here as the conversation records it.</p>
      </div>
      <template v-else-if="list">
        <div class="bar">
          <div class="tabs" role="tablist" aria-label="Sessions">
            <button role="tab" :aria-selected="tab === 'active'" data-test="tab-active" @click="setTab('active')">Active <span class="n">({{ tabs.active.length }})</span></button>
            <button role="tab" :aria-selected="tab === 'closed'" data-test="tab-closed" @click="setTab('closed')">Closed <span class="n">({{ tabs.closed.length }})</span></button>
          </div>
          <input v-model="q" type="search" class="search" placeholder="Search title, ticket, slug or close note" aria-label="Search sessions" data-test="session-search">
        </div>
        <div v-if="!rows.length" class="state empty" data-test="no-rows">
          <p class="muted">
            <template v-if="q">Nothing in {{ tab === 'active' ? 'Active' : 'Closed' }} matches “{{ q }}”.</template>
            <template v-else-if="tab === 'active'">Nothing open. Closed sessions are in their own tab.</template>
            <template v-else>Nothing closed yet. Close a session from its top bar once it ships or is dropped.</template>
            <button v-if="other" class="linkish" data-test="other-tab" @click="setTab(tab === 'active' ? 'closed' : 'active')">{{ other }} in {{ tab === 'active' ? 'Closed' : 'Active' }} →</button>
          </p>
        </div>
        <div v-else-if="tab === 'active'" class="scroll-x">
          <table data-test="sessions">
            <thead>
              <tr><th>Session</th><th>Started from</th><th>Coverage</th><th>Sheets</th><th>Decisions</th><th>Needs you</th><th>Where it stands</th><th>Updated</th></tr>
            </thead>
            <tbody v-for="b in blocks" :key="b.key" :data-project="b.group?.slug">
              <tr v-if="b.group" class="project" data-test="project-row">
                <td colspan="8">
                  <NuxtLink :to="`/projects/${b.group.slug}`" class="pname" data-test="project-link">{{ plainText(b.group.title) }}</NuxtLink>
                  <span class="faint pmeta" data-test="project-line">{{ projectLine(b.rows.length, b.group) }}</span>
                </td>
              </tr>
              <tr v-else-if="blocks.length > 1" class="project loose"><td colspan="8"><span class="faint pmeta">No project</span></td></tr>
              <tr v-for="s in b.rows" :key="s.slug" :data-slug="s.slug" :class="{ inproject: b.group }">
                <td><NuxtLink :to="`/sessions/${s.slug}`" class="sname">{{ plainText(s.title) }}</NuxtLink></td>
                <td class="mono src">
                  <template v-if="s.area">{{ s.area }}<span v-if="s.hold_reason" class="tag held" :title="s.hold_reason">held</span></template>
                  <template v-else>{{ s.source_kind === 'ticket' ? (s.source_ref ?? 'Ticket') : 'Idea' }}</template> · {{ s.tier }}
                </td>
                <td><CoverageBar :coverage="s.coverage" /></td>
                <td class="num">{{ s.sheets }}</td>
                <td class="num">{{ s.decisions }}</td>
                <td class="num" data-test="needs-you" :title="`${s.open_points} open point${s.open_points === 1 ? '' : 's'} to answer, ${s.needs_you - s.open_points} to confirm`">{{ s.needs_you }}</td>
                <td><span class="tag" :class="TONE[sessionState(s).tone]">{{ sessionState(s).label }}</span></td>
                <td class="num">{{ when(s.updated_at) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-else class="scroll-x">
          <table data-test="closed-sessions">
            <thead>
              <tr><th>Session</th><th>Started from</th><th>How it ended</th><th>Closed</th><th>Note</th></tr>
            </thead>
            <tbody>
              <tr v-for="s in rows" :key="s.slug" :data-slug="s.slug">
                <td><NuxtLink :to="`/sessions/${s.slug}`" class="sname">{{ plainText(s.title) }}</NuxtLink></td>
                <td class="mono src">{{ s.source_kind === 'ticket' ? (s.source_ref ?? 'Ticket') : 'Idea' }} · {{ s.tier }}</td>
                <td><span class="tag" :class="s.closed!.outcome === 'shipped' ? 'ok' : ''" data-test="outcome">{{ outcomeWord(s.closed!.outcome) }}</span> <span v-if="s.needs_you" class="tag" data-test="left-open">{{ leftOpen(s.needs_you) }}</span></td>
                <td class="num" data-test="closed-at">{{ shortDate(s.closed!.at) }}</td>
                <td class="muted note">{{ s.closed!.note }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </div>
  </main>
</template>

<style scoped>
.page { max-width: 1240px; margin: 0 auto; padding: 28px 20px 64px; display: grid; gap: 20px }
.head { display: grid; gap: 6px; max-width: 72ch }
.state { padding: 24px; margin: 0 }
.state.error { color: var(--gap) }
.empty { display: grid; gap: 8px }
.sname { font-weight: 600; text-decoration: none }
.sname:hover { color: var(--agent); text-decoration: underline }
.src { color: var(--muted) }
tr.project td { background: var(--panel-2); padding-top: 12px }
.pname { font-weight: 600; font-size: 14.5px; text-decoration: none }
.pname:hover { color: var(--agent); text-decoration: underline }
.pmeta { font-size: 12px; margin-left: 10px }
tr.project.loose .pmeta { margin-left: 0 }
tr.inproject td:first-child { padding-left: 26px }
.tag.held { background: transparent; border: 1px dashed var(--line-strong); margin-left: 6px }
.bar { display: flex; gap: 12px; align-items: center; justify-content: space-between; padding: 10px 12px; border-bottom: 1px solid var(--line); flex-wrap: wrap }
.tabs { display: flex; background: var(--panel-2); border: 1px solid var(--line); border-radius: 9px; padding: 3px; gap: 2px }
.tabs button { font: 500 13px var(--body); border: 0; background: transparent; color: var(--muted); padding: 5px 14px; border-radius: 7px; cursor: pointer }
.tabs button[aria-selected="true"] { background: var(--panel); color: var(--ink); box-shadow: 0 1px 2px rgb(0 0 0 / .08) }
.n { color: var(--faint); font-size: 12px }
.search { font: inherit; border: 1px solid var(--line-strong); border-radius: 8px; padding: 6px 10px; width: min(360px, 100%) }
.note { max-width: 44ch }
.linkish { font: inherit; color: var(--agent); background: none; border: 0; padding: 0; margin-left: 6px; cursor: pointer }
</style>
