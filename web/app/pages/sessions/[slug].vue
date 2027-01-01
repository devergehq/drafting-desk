<script setup lang="ts">
import { firstSection, sectionLabel } from '~/utils/board'
import type { Scope } from '~/utils/board'
import { clampWidth, escapesFocus, PANEL_MIN, PINNED_WIDTH, widthReadout } from '~/utils/focus'
import { plainText } from '~/utils/markdown'
import { breadcrumb } from '~/utils/project'
import type { ProjectSummary } from '~/utils/types'
import type { SectionKey } from '~/utils/types'

// One session: Board, Conversation and Workbook. Which one, and which section or open
// point, lives in the query string so a link opens the same screen.
const route = useRoute()
const router = useRouter()
const slug = computed(() => String(route.params.slug))
type View = 'board' | 'conversation' | 'workbook'
const view = computed<View>(() => (['conversation', 'workbook'].includes(String(route.query.view)) ? String(route.query.view) : 'board') as View)
const sectionQ = computed(() => route.query.section ? String(route.query.section) as SectionKey : null)
const pointQ = computed(() => route.query.point ? String(route.query.point) : null)

function go(q: Record<string, string | undefined>) {
  router.push({ query: Object.fromEntries(Object.entries(q).filter(([, v]) => v)) })
}
const s = makeSession(slug, {
  openSection: key => go({ view: 'workbook', section: key }),
  openPoint: ref => go({ view: 'conversation', point: ref }),
  openBoard: () => go({}),
  // The trail lives in the agent panel; Conversation has none, so go to the Board.
  openTrail: () => { if (view.value === 'conversation') go({}) },
  openItem: (key, ref) => {
    // The Decisions page selects the item it is asked for.
    go({ view: 'workbook', section: key, item: key === 'decisions' ? ref : undefined })
    bringIntoView(key, ref)
  },
})

/** Scroll to an item once its page has drawn it, and mark it for a moment. */
function bringIntoView(key: SectionKey, ref: string) {
  const started = Date.now()
  const look = () => {
    // On the item's page only: the Board's tiles carry the same data-ref.
    const el = document.querySelector<HTMLElement>(`[data-page="${CSS.escape(key)}"] [data-ref="${CSS.escape(ref)}"]`)
    // A card that is closed opens first.
    el?.dispatchEvent(new CustomEvent('open-card'))
    if (el) {
      el.scrollIntoView({ block: 'center', behavior: 'smooth' })
      el.classList.add('flash')
      setTimeout(() => el.classList.remove('flash'), 1800)
    }
    else if (Date.now() - started < 3000) setTimeout(look, 80)
  }
  nextTick(look)
}
provide(SESSION, s)
provide(CHANGES, s)

// Project mode: the project's title for the breadcrumb, read once; its slug alone otherwise.
const projects = ref<ProjectSummary[]>([])
watch(() => s.pkg.value?.session.project, async (p) => {
  if (p && !projects.value.some(x => x.slug === p)) projects.value = await useDesk().projects()
})
const crumb = computed(() => breadcrumb(s.pkg.value?.session, projects.value))

const error = ref<string | null>(null)
async function load() {
  try {
    await s.reload()
    error.value = null
  }
  catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}
// The agent fills the desk while you watch, so it is re-read every few seconds.
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  load()
  timer = setInterval(() => { if (!s.busy.value) load() }, 3000)
})
onUnmounted(() => clearInterval(timer))

const section = computed<SectionKey>(() => {
  const d = s.desk.value
  if (!d) return 'problem'
  const wanted = sectionQ.value
  return wanted && d.sections.some(x => x.key === wanted && !x.hidden) ? wanted : firstSection(d)
})
const scope = computed<Scope>(() => view.value === 'workbook' ? { kind: 'section', key: section.value } : { kind: 'board' })
const tie = computed(() => {
  const d = s.desk.value
  if (!d || scope.value.kind !== 'section') return 'Board · the whole record'
  const open = d.points.filter(p => p.section === section.value && (p.state === 'open' || p.state === 'answered')).map(p => p.label)
  return `${sectionLabel(d, section.value)}${open.length ? ` · open point ${open.join(', ')}` : ''}`
})
const placeholder = computed(() => {
  if (view.value !== 'workbook') return 'Ask about the whole record…'
  return s.focus.value && s.desk.value ? `Ask about ${sectionLabel(s.desk.value, section.value)}…` : 'Ask about this page…'
})

// Focus applies to the Board and the Workbook alike; Conversation has no panel to grow.
const focused = computed(() => s.focus.value && view.value !== 'conversation')
function onKey(e: KeyboardEvent) {
  const overlay = !!document.querySelector('[data-test="review-panel"], [data-test="diagram-overlay"]')
  if (s.focus.value && escapesFocus(e.key, overlay)) s.focus.value = false
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))

// The docked panel's width: the edge handle widens it from 380 to 570 and stops there.
// Remembered per session; a double-click puts it back.
const widthKey = computed(() => `dd:panel-width:${slug.value}`)
const width = ref(PANEL_MIN)
const dragging = ref(false)
onMounted(() => { width.value = clampWidth(Number(localStorage.getItem(widthKey.value)) || PANEL_MIN) })
function setWidth(w: number) {
  width.value = clampWidth(w)
  localStorage.setItem(widthKey.value, String(width.value))
}
function startDrag(e: PointerEvent) {
  const startX = e.clientX
  const startW = width.value
  dragging.value = true
  const el = e.currentTarget as HTMLElement
  el.setPointerCapture(e.pointerId)
  const move = (ev: PointerEvent) => setWidth(startW + (startX - ev.clientX))
  const up = () => {
    dragging.value = false
    el.removeEventListener('pointermove', move)
    el.removeEventListener('pointerup', up)
  }
  el.addEventListener('pointermove', move)
  el.addEventListener('pointerup', up)
}
// What is said above the page takes its height from the panels below, which are as high as the
// window. Otherwise it would push the box to write in out of sight, just when it is about it.
const saidEl = ref<HTMLElement | null>(null)
const said = ref(0)
let saidObserver: ResizeObserver | undefined
onMounted(() => {
  saidObserver = new ResizeObserver(() => { said.value = Math.ceil(saidEl.value?.getBoundingClientRect().height ?? 0) })
  if (saidEl.value) saidObserver.observe(saidEl.value)
})
onUnmounted(() => saidObserver?.disconnect())
const shell = computed(() => ({
  '--said': `${said.value}px`,
  ...(focused.value ? { gridTemplateColumns: `${PINNED_WIDTH}px minmax(0, 1fr)` } : { '--pw': `${width.value}px` }),
}))
</script>

<template>
  <TopBar
    :ticket="s.pkg.value?.session.source_ref" :title="plainText(s.pkg.value?.session.title)" :view="view" :slug="slug" :crumb="crumb"
    @view="v => go({ view: v, section: v === 'workbook' ? sectionQ ?? undefined : undefined, point: v === 'conversation' ? pointQ ?? undefined : undefined })"
  >
    <template #activity>
      <ActivityStrip v-if="s.desk.value" />
    </template>
    <template #actions>
      <CloseControls v-if="s.pkg.value && s.desk.value" />
    </template>
  </TopBar>
  <!-- Above the page and not in its place: a form on it may hold text nobody has sent. -->
  <div ref="saidEl" class="said">
    <p v-if="error && !s.notice.value?.endsWith(error)" class="state error" data-test="page-error">{{ error }}</p>
    <template v-if="s.pkg.value && s.desk.value">
      <ClosedBanner />
      <p v-if="s.notice.value" class="notice" role="status" data-test="notice">{{ s.notice.value }}</p>
    </template>
  </div>
  <p v-if="!error && (!s.pkg.value || !s.desk.value)" class="state">Loading the desk…</p>
  <template v-else-if="s.pkg.value && s.desk.value">
    <CloseSheet v-if="s.closing.value" />
    <main v-if="view === 'conversation'" class="body" :style="{ '--said': `${said}px` }">
      <ConversationView :point="pointQ" />
    </main>
    <!-- One shell for both views. In Focus the page folds into the pinned column and the
         agent panel, the same instance, takes the rest; it keeps its scroll and draft. -->
    <main v-else class="body" :class="[view, { focus: focused }]" :style="shell" :data-focus="focused ? 'on' : 'off'">
      <PinnedColumn v-if="focused" :view="view === 'workbook' ? 'workbook' : 'board'" :section="section" />
      <template v-else>
        <SectionNav v-if="view === 'workbook'" :current="section" />
        <BoardView v-if="view === 'board'" />
        <SectionPage v-else :key="section" :section="section" />
      </template>
      <div class="dock">
        <div
          v-if="!focused" class="edge" :class="{ dragging }" data-test="panel-edge" role="separator" aria-orientation="vertical"
          :aria-valuenow="width" title="Drag to widen · double-click resets to 380" @pointerdown.prevent="startDrag" @dblclick="setWidth(PANEL_MIN)"
        >
          <span v-if="dragging" class="readout mono" data-test="width-readout">{{ widthReadout(width) }}<br><span class="faint">Past 570 it stops. Wider? Press Focus.</span></span>
        </div>
        <AgentPanel :scope="scope" :tie="tie" :placeholder="placeholder" />
      </div>
    </main>
  </template>
</template>

<style scoped>
/* With the margins of what is in it, so that its height is all it takes. */
.said { display: flow-root }
.state { padding: 24px }
.error { color: var(--gap) }
.body { padding: 14px; display: grid; gap: 14px; align-items: start }
.body.board { grid-template-columns: minmax(0, 1fr) var(--pw, 380px) }
.body.workbook { grid-template-columns: 230px minmax(0, 1fr) var(--pw, 380px) }
/* As high as the page beside it, or the panel in it has no room to stay in while the page scrolls. */
.dock { position: relative; min-width: 0; align-self: stretch }
/* The panel's left edge: invisible at rest, a grip on hover, dark while dragging. */
.edge { position: absolute; left: -11px; top: 0; bottom: 0; width: 8px; cursor: col-resize; z-index: 5; border-radius: 4px; touch-action: none }
.edge:hover { background: linear-gradient(90deg, transparent 3px, var(--line-strong) 3px, var(--line-strong) 5px, transparent 5px) }
.edge.dragging { background: linear-gradient(90deg, transparent 3px, var(--ink) 3px, var(--ink) 5px, transparent 5px) }
/* Half way down the window, not down the page. */
.readout { display: block; width: max-content; position: sticky; top: 45vh; margin-left: 14px; background: var(--ink); color: #fff; font-size: 11px; padding: 6px 9px; border-radius: 6px; pointer-events: none }
.readout .faint { color: #c9c9d1 }
.notice { margin: 10px 14px 0; font-size: 13px; border-left: 3px solid var(--agent); padding: 6px 10px; background: var(--panel); border-radius: 6px }
@media (max-width: 1100px) {
  .body.workbook { grid-template-columns: 200px minmax(0, 1fr) }
  .body.board, .body.workbook { grid-template-columns: minmax(0, 1fr) }
}
</style>
