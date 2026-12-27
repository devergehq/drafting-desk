<script setup lang="ts">
import { panelLabel, stateTone } from '~/utils/activity'
import { asksYou, pointsFor, sectionLabel, threadFor } from '~/utils/board'
import type { Scope } from '~/utils/board'
import { railOrder } from '~/utils/focus'
import { inFlight, trails } from '~/utils/trail'
import type { Opened } from '~/utils/trail'
import { plainText } from '~/utils/markdown'

// Docked on the right of the Board and the Workbook: what it is tied to, what the agent said
// there, the questions waiting on you, and the composer. In Focus the same panel takes the
// width: the thread and composer on the left, the questions as a rail beside them, opening
// in place. It is one component in both modes, so the thread keeps its scroll, its
// "N new" count and its "new since you looked" marker when the mode changes.
const props = defineProps<{ scope: Scope, tie: string, placeholder: string }>()
const s = useSession()
const focus = computed(() => s.focus.value)
const thread = computed(() => s.desk.value ? threadFor(s.desk.value.messages, props.scope) : [])
// Questions still to answer. One he has answered is a trail in flight now, not a question.
const points = computed(() => s.desk.value ? pointsFor(s.desk.value, props.scope).filter(p => asksYou(p) || props.scope.kind === 'point') : [])
// In focus the rail lists every question: this page's first, then the rest.
const rail = computed(() => s.desk.value ? railOrder({ ...s.desk.value, points: s.desk.value.points.filter(asksYou) }, props.scope.kind === 'section' ? props.scope.key : null) : { here: [], elsewhere: [] })
const section = computed(() => props.scope.kind === 'section' ? props.scope.key : 'board')
const list = ref<HTMLElement | null>(null)
const expanded = computed({ get: () => s.asked.value, set: (v: string | null) => { s.asked.value = v } })

// Which page this is. Not the text after "Tied to": that also changes when a question on the page is
// settled, and the reader's open question and place in the thread would go with it.
const page = computed(() => `${s.slug.value}:${section.value}`)
// Follows new messages only at the bottom or after your own; never moved by a quiet poll.
const { unseen, jump, atBottom } = useStickyScroll(list, () => thread.value, { scope: () => page.value })
watch(page, () => { if (!focus.value) expanded.value = null })
// What you have read, for next visit's marker.
watch([atBottom, () => thread.value.length], () => {
  if (atBottom.value && thread.value.length) s.seen(Math.max(...thread.value.map(m => m.id)))
}, { immediate: true })

function ask(point: string) {
  if (props.scope.kind === 'board' && !focus.value) s.openPoint(point)
  else expanded.value = expanded.value === point ? null : point
}

// Every choice in flight, pinned above the thread so it never scrolls away.
const flying = computed(() => s.desk.value && s.pkg.value ? inFlight(trails(s.desk.value, s.pkg.value)) : [])
// What is open in each card: kept while the choice is in flight, also while the cards are folded.
const opened = new Map<string, Opened>()
function openedIn(ref: string): Opened {
  if (!opened.has(ref)) opened.set(ref, reactive({ shown: false, toggled: null }))
  return opened.get(ref)!
}
watch(() => flying.value.map(t => t.point.ref), (now) => { for (const ref of opened.keys()) if (!now.includes(ref)) opened.delete(ref) })
const flight = ref<HTMLElement | null>(null)
// When the list is capped, say so: a fade on the edge and "+N more ↓" for the trails below it.
const below = ref(0)
// The visible edge is the scroll box's own bottom, inside its border; a card counts as
// below it only if it ends past that line.
function hidden(e: HTMLElement): HTMLElement[] {
  const edge = e.getBoundingClientRect().top + e.clientTop + e.clientHeight + 2
  return [...e.querySelectorAll<HTMLElement>('[data-trail]')].filter(t => t.getBoundingClientRect().bottom > edge)
}
function measureFlight() {
  below.value = flight.value ? hidden(flight.value).length : 0
}
function moreDown() {
  const e = flight.value
  if (e) hidden(e)[0]?.scrollIntoView({ block: 'end', behavior: 'smooth' })
}
let flightObserver: ResizeObserver | undefined
watch(flight, (e, was) => {
  was?.removeEventListener('scroll', measureFlight)
  flightObserver?.disconnect()
  if (!e) { below.value = 0; return }
  e.addEventListener('scroll', measureFlight, { passive: true })
  flightObserver = new ResizeObserver(measureFlight)
  flightObserver.observe(e)
  for (const c of e.children) flightObserver.observe(c)
  nextTick(measureFlight)
})
// While a question is open, the choices in flight fold to one line and give the thread their height.
// Folded, the cards are out of the page and not only hidden: nothing in them counts as shown, and a
// Confirm that comes back is a new one. Words that were not sent keep them open, also once the box is
// emptied: it would go from under the cursor.
const asking = computed(() => !!expanded.value && (focus.value ? [...rail.value.here, ...rail.value.elsewhere] : points.value).some(p => p.ref === expanded.value))
const unsent = computed(() => flying.value.some(t => t.decision && useDrafts().has(s.draftKey(`not-why:${t.decision.ref}`))))
// They fold too where a low window has no room to show one of them (`short`, below).
const short = ref(false)
const tight = computed(() => asking.value || short.value)
const foldable = computed(() => tight.value && !unsent.value)
const flightOpen = ref(false)
watch([tight, unsent], ([a, u]) => { flightOpen.value = a && (u || flightOpen.value) }, { immediate: true })
const flightFolded = computed(() => foldable.value && !flightOpen.value)
/** The reader unfolded the list, and opened no question since. */
let unfoldedFlight = false
watch(asking, (a) => { if (a) unfoldedFlight = false })
function foldFlight() {
  flightOpen.value = !flightOpen.value
  unfoldedFlight = flightOpen.value
}
/** Whether something in the choices in flight is there to be read. */
const reading = () => flying.value.length > 0 && !flightFolded.value
  && (unfoldedFlight || flying.value.length === 1 || [...opened.values()].some(o => o.shown || o.toggled))
const waiting = computed(() => flying.value.filter(t => t.stage === 'waiting').length)
watch(() => [flightFolded.value, ...flying.value.map(t => `${t.point.ref}:${t.stage}`)].join(','), () => nextTick(() => {
  if (flight.value) for (const c of flight.value.children) flightObserver?.observe(c)
  measureFlight()
}))
onUnmounted(() => flightObserver?.disconnect())
watch(() => s.trailAt.value, (ref) => {
  if (!ref) return
  if (flightFolded.value) flightOpen.value = true
  nextTick(() => {
    const el = flight.value?.querySelector<HTMLElement>(`[data-trail="${CSS.escape(ref)}"]`)
    if (!el) return
    el.scrollIntoView({ block: 'nearest' })
    el.classList.add('flash')
    setTimeout(() => el.classList.remove('flash'), 1800)
  })
})

// While you write, the docked questions strip folds to one line and gives the thread its height.
const writing = computed(() => useDrafts().has(s.draftKey('panel')))
const unfolded = ref(false)
watch(writing, (w) => { if (!w) unfolded.value = false })
const folded = computed(() => !focus.value && writing.value && !unfolded.value && points.value.length > 0)

// Who gives way in a low window, in this order: the lists, which scroll or fold to one line; the
// message, which scrolls inside its box; the thread, down to two lines. If that is not enough, the
// panel scrolls, and stands at its end: the header is out of view then, and never Send (DEV-1940).
/** In px. `card`: the heading of the choices in flight and one of them. `line`: that list folded.
 *  `opened`: that list where the reader opened it without room for it. */
const LEAST = { thread: 96, twoLines: 40, card: 90, line: 27, opened: 140, questions: 60, text: 28 }
const panel = ref<HTMLElement | null>(null)
const header = ref<HTMLElement | null>(null)
const fold = ref<HTMLElement | null>(null)
const questions = ref<HTMLElement | null>(null)
const flightBox = ref<HTMLElement | null>(null)
const composer = ref<{ $el: HTMLElement } | null>(null)
/** The composer without its text. */
const frame = ref(0)
/** The composer with all of its text, up to eight rows. */
const composerWants = ref(0)
const room = ref<number | null>(null)
const threadLeast = ref(LEAST.thread)
const questionsLeast = ref(0)
let stood = ''
let lastNotice = 0
/** Where the reader has scrolled the panel, or null at its end. */
let place: number | null = null
/** The sizes at the last look: a scroll with others is the browser's own, not the reader's. */
let sizes = ''
const sizesOf = (p: HTMLElement) => `${p.clientHeight} ${p.scrollHeight}`
const keepPlace = (p: HTMLElement) => { place = p.scrollTop < p.scrollHeight - p.clientHeight - 1 ? p.scrollTop : null }
function onScroll() {
  if (panel.value && sizesOf(panel.value) === sizes) keepPlace(panel.value)
}
function measureRoom() {
  const [p, h, c] = [panel.value, header.value, composer.value?.$el]
  if (!p || !h || !c) return
  const style = getComputedStyle(p)
  const rows = style.gridTemplateRows.split(' ').length
  const free = Math.floor(p.clientHeight - parseFloat(style.paddingBottom) - (rows - 1) * parseFloat(style.rowGap) - h.offsetHeight - (fold.value?.offsetHeight ?? 0))
  // In a wide Focus the questions have a column of their own.
  const q = rows > 4 ? questions.value : null
  const wanted = q ? Math.min(q.scrollHeight, parseFloat(getComputedStyle(q).maxHeight)) : 0
  // Folded, the line may wrap in a narrow window.
  const line = flightFolded.value && flightBox.value ? flightBox.value.offsetHeight : flying.value.length ? LEAST.line : 0
  questionsLeast.value = Math.min(wanted, LEAST.questions)
  // In Focus the thread gives way to Send only: it is what Focus is for.
  const spare = free - line - (focus.value ? 0 : questionsLeast.value)
  threadLeast.value = Math.max(LEAST.twoLines, Math.min(LEAST.thread, spare - frame.value - LEAST.text))
  room.value = free - line - questionsLeast.value - threadLeast.value
  // What the choices in flight get beside the questions, if they are not folded. From numbers that
  // folding does not change, nor what follows this a frame later, or they would take turns.
  const lists = free - LEAST.thread - composerWants.value
  const noRoom = (px: number) => Math.max(px / 2, px - wanted) < LEAST.card
  // A notice above the page takes room for a while. It does not fold what is being read.
  const notice = parseFloat(style.getPropertyValue('--said')) || 0
  const read = reading()
  if (noRoom(lists) && !noRoom(lists + notice) && !short.value && read) flightOpen.value = true
  short.value = noRoom(lists)
  // To the end when the window or the composer changed, not when the reader opened or scrolled something.
  // A notice that comes or goes leaves the reader where they are; who is at the end stays there.
  const stands = `${free + notice} ${frame.value}`
  const [moved, noticed] = [stands !== stood, notice !== lastNotice]
  stood = stands
  lastNotice = notice
  nextTick(() => {
    if (!moved && noticed && place === null && read && !c.contains(document.activeElement)) place = p.scrollTop
    if (moved || (noticed && place === null)) p.scrollTop = p.scrollHeight
    else if (noticed) p.scrollTop = place!
    sizes = sizesOf(p)
    if (moved || !noticed) keepPlace(p)
  })
}
useSizes(() => [panel.value, header.value, fold.value, questions.value, flightBox.value, composer.value?.$el], measureRoom)
watch([frame, composerWants, focus, () => flying.value.length, () => points.value.length], measureRoom, { flush: 'post' })
</script>

<template>
  <aside ref="panel" @scroll.passive="onScroll" class="agent-panel panel" :style="{ '--thread': `${threadLeast}px`, '--opened': `${LEAST.opened}px`, '--questions': `${questionsLeast}px` }" :class="{ focus }" data-test="agent-panel" :data-mode="focus ? 'focus' : 'docked'">
    <header ref="header" class="ah">
      <div class="r1">
        <h2>Agent</h2>
        <template v-if="focus">
          <span class="eyebrow">Tied to</span><span class="tie mono" data-test="tied-to">{{ tie }}</span><span class="faint mono pinnedw">pinned</span>
        </template>
        <span class="grow" />
        <button v-if="!focus" class="btn quiet mode" data-test="focus" title="Fold the page, give the thread the width · Esc returns" @click="s.focus.value = true">
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7" /></svg> Focus
        </button>
        <span class="state mono" data-test="agent-state"><span class="dot" :class="stateTone(s.desk.value?.activity.state ?? 'not_listening')" /> {{ panelLabel(s.desk.value?.activity.state ?? 'not_listening') }}</span>
        <button v-if="focus" class="btn quiet mode" data-test="exit-focus" title="Back to the full page · Esc" @click="s.focus.value = false">
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M4 14h6v6M20 10h-6V4M14 10l7-7M10 14l-7 7" /></svg> Exit focus
        </button>
      </div>
      <div v-if="!focus" class="r2"><span class="eyebrow">Tied to</span><span class="tie mono" data-test="tied-to">{{ tie }}</span></div>
    </header>
    <div v-if="flying.length" ref="flightBox" class="flightbox" :class="{ capped: below > 0, short: short && !flightFolded, folded: flightFolded }">
      <section ref="flight" class="flight" data-test="in-flight">
        <button v-if="foldable" class="eyebrow agentc ffold" data-test="in-flight-fold" :aria-expanded="!flightFolded" @click="foldFlight">In flight · {{ flying.length }}<template v-if="flightFolded && waiting"> · {{ waiting }} waiting on you</template> · {{ flightFolded ? 'show' : 'fold' }}</button>
        <p v-else class="eyebrow agentc">In flight · {{ flying.length }}</p>
        <template v-if="!flightFolded">
          <TrailCard v-for="t in flying" :key="t.point.ref" :trail="t" :open="flying.length === 1" :opened="openedIn(t.point.ref)" />
        </template>
      </section>
      <button v-if="below > 0" class="more mono" data-test="in-flight-more" @click="moreDown">+{{ below }} more ↓</button>
    </div>
    <div ref="list" class="scroll" data-test="agent-thread">
      <MessageList :messages="thread" :show-tie="scope.kind === 'board'" :since="s.since.value" />
      <p v-if="!thread.length" class="muted empty">Nothing here yet. The agent posts here as it works on this {{ scope.kind === 'board' ? 'record' : 'page' }}.</p>
      <NewPill :count="unseen" @jump="jump" />
    </div>

    <!-- Focus: every question in a rail beside the thread, opening in place. -->
    <div v-if="focus" ref="questions" class="rail" data-test="rail">
      <p class="eyebrow">{{ rail.here.length + rail.elsewhere.length }} {{ s.closed.value ? 'left open at close' : 'questions' }}<template v-if="scope.kind === 'section' && rail.here.length"> · {{ rail.here.length }} this page links to, first</template></p>
      <template v-for="(group, gi) in [rail.here, rail.elsewhere]" :key="gi">
        <p v-if="gi === 1 && group.length" class="eyebrow" data-test="rail-elsewhere">Elsewhere · {{ group.length }}</p>
        <template v-for="p in group" :key="p.ref">
          <button class="prow" :class="{ on: expanded === p.ref }" :data-open-point="p.ref" :aria-expanded="expanded === p.ref" @click="ask(p.ref)">
            <span class="tag" :class="s.closed.value ? '' : p.state === 'answered' ? 'agent' : 'open'">{{ p.kind === 'scope' ? 'Scope' : p.label }}</span>
            <span class="pt">{{ plainText(p.title) }}</span>
            <span class="mono faint">{{ s.desk.value ? sectionLabel(s.desk.value, p.section) : '' }} {{ expanded === p.ref ? '▾' : '▸' }}</span>
          </button>
          <PointCard v-if="expanded === p.ref" :point="p" />
        </template>
      </template>
      <p v-if="!rail.here.length && !rail.elsewhere.length" class="faint small">{{ s.closed.value ? 'Nothing was left open.' : 'No questions for you.' }}</p>
    </div>

    <!-- Docked: the questions strip above the composer, folded to one line while you write. -->
    <button v-else-if="folded" ref="fold" class="fold mono" data-test="asks-folded" @click="unfolded = true">
      <template v-if="s.closed.value">{{ points.length }} left open at close · show</template>
      <template v-else>{{ points.length }} question{{ points.length === 1 ? '' : 's' }} for you · folded while you write · show</template>
    </button>
    <div v-else-if="points.length" ref="questions" class="asks" data-test="asks">
      <p class="eyebrow" data-test="asks-heading">{{ s.closed.value ? `Left open at close · ${points.length}` : `${points.length} question${points.length === 1 ? '' : 's'} for you` }}</p>
      <template v-for="p in points" :key="p.ref">
        <button class="prow" :class="{ on: expanded === p.ref }" :data-open-point="p.ref" :aria-expanded="scope.kind === 'board' ? undefined : expanded === p.ref" @click="ask(p.ref)">
          <span class="tag" :class="s.closed.value ? '' : p.state === 'answered' ? 'agent' : 'open'">{{ p.kind === 'scope' ? 'Scope' : p.label }}</span>
          <span class="pt">{{ plainText(p.title) }}</span>
          <span class="mono faint">{{ scope.kind === 'board' && s.desk.value ? `${sectionLabel(s.desk.value, p.section)} →` : expanded === p.ref ? '▾' : '▸' }}</span>
        </button>
        <PointCard v-if="expanded === p.ref" :point="p" />
      </template>
    </div>
    <Composer ref="composer" class="comp" @frame="frame = $event" @wants="composerWants = $event" :room="room" :section="section" :ref-id="scope.kind === 'point' ? scope.ref : null" :placeholder="`${placeholder} (Shift-Enter for a new line)`" takes-drafts draft-key="panel" />
  </aside>
</template>

<style scoped>
/* The thread keeps room for a message. The lists above and below it scroll in what is left. */
.agent-panel { display: grid; grid-template-areas: "h" "f" "t" "a" "c"; grid-template-rows: auto auto minmax(var(--thread), 1fr) auto auto; grid-template-columns: minmax(0, 1fr); gap: 10px; padding: 0 var(--inset) var(--inset); height: calc(100vh - var(--top) - var(--said, 0px) - 28px); position: sticky; top: calc(var(--top) + 14px); overflow: hidden auto }
.ah { grid-area: h; margin: 0 calc(-1 * var(--inset)); padding: 12px 14px; background: linear-gradient(180deg, var(--agent-soft), transparent); border-bottom: 1px solid var(--line); display: grid; gap: 6px }
.scroll { grid-area: t; overflow-y: auto; display: grid; gap: 14px; align-content: start; padding: 4px 2px }
.asks, .fold { grid-area: a }
/* In a low window the box gets less than its list wants. The list then scrolls inside it, and never lies over the questions. */
.flightbox { grid-area: f; position: relative; min-height: 0; display: grid; grid-template-rows: minmax(0, 1fr); grid-template-columns: minmax(0, 1fr) }
/* Opened where there is no room for it: one card shows, and the panel scrolls. */
.flightbox.short { min-height: var(--opened) }
.flightbox.folded { min-height: auto; grid-template-rows: auto }
/* Capped: the last visible card fades into the edge, and a pill says how many are below. */
.flightbox.capped::after { content: ''; position: absolute; left: 0; right: 0; bottom: 1px; height: 48px; background: linear-gradient(transparent, var(--panel)); pointer-events: none }
.more { position: absolute; left: 50%; bottom: 8px; transform: translateX(-50%); z-index: 1; font-size: 11px; color: var(--agent); background: var(--panel); border: 1px solid var(--agent-line); border-radius: 999px; padding: 3px 10px; cursor: pointer; box-shadow: 0 1px 3px rgb(0 0 0 / .08) }
.flight { display: grid; gap: 8px; max-height: 52vh; overflow-y: auto; padding: 2px 2px 8px; border-bottom: 1px solid var(--line) }
.agentc { color: var(--agent) }
.ffold { border: 0; background: none; padding: 0; text-align: left; cursor: pointer }
.ffold:hover { text-decoration: underline }
.comp { grid-area: c }
.r1 { display: flex; gap: 8px; align-items: center }
.grow { flex: 1 }
.mode { font-size: 12px; padding: 3px 8px; display: inline-flex; gap: 5px; align-items: center; border: 1px solid var(--line) }
.pinnedw { font-size: 11px }
.state { font-size: 11.5px; color: var(--muted); display: inline-flex; gap: 6px; align-items: center }
.r2 { display: flex; gap: 8px; align-items: center }
.tie { font-size: 11.5px; color: var(--agent); background: var(--agent-soft); padding: 2px 8px; border-radius: 6px }
.asks { display: grid; gap: 6px; min-height: var(--questions); max-height: 45vh; overflow-y: auto; border-top: 1px solid var(--line); padding-top: 8px }
/* Its words have to fit in one row, also with letters that are a little wider: the thread pays for a second one. */
.fold { font-size: 11px; letter-spacing: .01em; text-transform: uppercase; color: var(--open); background: none; border: 0; border-top: 1px solid var(--line); padding: 8px 0 0; text-align: left; cursor: pointer }
.prow { display: grid; grid-template-columns: auto 1fr auto; gap: 10px; align-items: center; text-align: left; font: inherit; border: 1px solid var(--line); background: var(--panel); border-radius: 8px; padding: 6px 10px; cursor: pointer }
.prow:hover, .prow.on { border-color: var(--open) }
.pt { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap }
.empty { font-size: 12.5px }
.small { font-size: 12.5px }

/* Focus: thread and composer on the left, the questions rail on the right. */
.agent-panel.focus { grid-template-areas: "h h" "f r" "t r" "c r"; grid-template-columns: minmax(0, 1fr) 360px; grid-template-rows: auto auto minmax(var(--thread), 1fr) auto; column-gap: 0 }
.focus .scroll, .focus .comp, .focus .flightbox { margin-right: 14px }
.rail { grid-area: r; min-height: var(--questions); display: grid; gap: 6px; align-content: start; overflow-y: auto; border-left: 1px solid var(--line); padding: 4px 0 0 14px; margin-bottom: calc(-1 * var(--inset)) }
.rail .pt { white-space: normal }
@media (max-width: 1100px) { .agent-panel.focus { grid-template-areas: "h" "f" "t" "r" "c"; grid-template-columns: minmax(0, 1fr); grid-template-rows: auto auto minmax(var(--thread), 1fr) auto auto } .rail { border-left: 0; padding-left: 0; max-height: 35vh } }
</style>
