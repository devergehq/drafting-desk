<script setup lang="ts">
import { agreeLabel, allAffectText, editsTitle, otherChanges, tickedText, waitingEdits } from '~/utils/changes'
import type { Change } from '~/utils/changes'
import { OnScreen } from '~/utils/shown'

// Many edits of confirmed requirements, answered in one place (DEV-1791). The reader ticks each
// one, which they can only once all of it was on the screen, and one press confirms the ticked
// ones. Closing it records nothing and forgets the ticks.
export interface Sent { ok: boolean, /** What to say, in the list or on the page behind it. */ text: (here: boolean) => string }
const props = defineProps<{ agree: (these: Change[]) => Promise<Sent>, label: (ref: string) => string, /** For the page to say. Not an event: those of a closed list are lost. */ said: (what: { ok: boolean, text: string }) => void }>()
const emit = defineEmits<{ close: [] }>()
const s = inject(CHANGES)!

/** The order stays while it is open: an edit that arrives joins at the end. */
const order = ref<string[]>([])
const waiting = computed(() => s.pkg.value ? waitingEdits(s.pkg.value) : [])
watch(waiting, (now) => {
  const refs = now.map(c => c.old.ref)
  order.value = [...order.value.filter(r => refs.includes(r)), ...refs.filter(r => !order.value.includes(r))]
}, { immediate: true })
const edits = computed(() => order.value.flatMap(r => waiting.value.find(c => c.old.ref === r) ?? []))
const others = computed(() => s.pkg.value ? otherChanges(s.pkg.value) : [])

/** The edit and all it says: once the agent changes it, it is another, not shown and not ticked. */
const key = (c: Change) => JSON.stringify(readChange(s.slug.value, c).map(r => [r.id, r.hash]))
const screen = new OnScreen()
const seen = ref(new Set<string>())
const ticks = ref(new Set<string>())
const ticked = computed(() => edits.value.filter(c => ticks.value.has(key(c))))
const unseen = computed(() => edits.value.filter(c => !seen.value.has(key(c))).length)

function tick(c: Change, e: Event) {
  const on = (e.target as HTMLInputElement).checked
  if (on && !seen.value.has(key(c))) return
  if (on) {
    ticks.value.add(key(c))
    // They have it before them as it is now.
    useShown().told(readChange(s.slug.value, c))
  }
  else ticks.value.delete(key(c))
  result.value = null
}

const rows = ref<HTMLElement | null>(null)
function look() {
  const box = rows.value?.getBoundingClientRect()
  if (!box || document.hidden) return
  const [top, bottom] = [Math.max(box.top, 0), Math.min(box.bottom, window.innerHeight)]
  for (const c of edits.value) {
    const k = key(c)
    if (seen.value.has(k)) continue
    const row = rows.value!.querySelector(`[data-edit-row="${c.old.ref}"]`)
    const words = row?.querySelector('[data-test="change-edit"]')
    if (!row || !words) continue
    // From its name to the last line about the edit: the tick itself need not be there yet.
    const from = row.getBoundingClientRect().top
    if (screen.look(k, words.getBoundingClientRect().bottom - from, top - from, bottom - from, performance.now())) seen.value.add(k)
  }
}
let timer: ReturnType<typeof setInterval> | undefined
const panel = ref<HTMLElement | null>(null)
let open = true
onMounted(() => {
  timer = setInterval(look, 100)
  panel.value?.focus()
})
onUnmounted(() => {
  open = false
  clearInterval(timer)
})

const result = ref<{ ok: boolean, text: string } | null>(null)
async function send() {
  const these = ticked.value
  if (!these.length) return
  result.value = null
  const r = await props.agree(these)
  if (r.ok) for (const c of these) ticks.value.delete(key(c))
  // Closed meanwhile, or nothing left to answer: the page says it.
  const here = open && edits.value.length > 0
  const what = { ok: r.ok, text: r.text(here) }
  if (here) result.value = what
  else props.said(what)
}
</script>

<template>
  <div class="over" role="dialog" aria-modal="true" aria-labelledby="edits-h" data-test="edits">
    <section ref="panel" class="panel box" tabindex="-1">
      <header>
        <div>
          <h2 id="edits-h" data-test="edits-title">{{ editsTitle(edits.length) }}</h2>
          <p class="muted">Tick each change you agree to. Every confirmed version stays in force until you press the button below.</p>
        </div>
        <button class="btn quiet" aria-label="Close" data-test="edits-close" @click="emit('close')">✕</button>
      </header>
      <ol ref="rows" class="rows" data-test="edits-rows">
        <li v-for="c in edits" :key="c.old.ref" :data-edit-row="c.old.ref" :class="{ on: ticks.has(key(c)) }">
          <p class="mono name">{{ label(c.old.ref) }}<template v-if="label(c.old.ref) !== c.old.ref"> · {{ c.old.ref }}</template></p>
          <ItemChange :item="c.old.ref" row>
            <label class="tick" :class="{ off: !seen.has(key(c)) }">
              <input type="checkbox" :checked="ticks.has(key(c))" :disabled="!seen.has(key(c))" :data-tick="c.old.ref" @change="tick(c, $event)">
              {{ seen.has(key(c)) ? `I agree to the change to ${c.old.ref}` : 'You can tick this once all of it has been on the screen.' }}
            </label>
          </ItemChange>
        </li>
        <li v-if="others.length" class="muted" data-test="edits-others">Not in this list, answer each by itself: {{ others.join(', ') }}.</li>
      </ol>
      <footer>
        <p v-if="result" class="said" :class="{ bad: !result.ok }" :role="result.ok ? 'status' : 'alert'" data-test="edits-said">{{ result.text }}</p>
        <p class="muted" data-test="edits-count">{{ tickedText(ticked.length, edits.length - ticked.length - unseen, unseen) }}</p>
        <p v-if="allAffectText(ticked)" class="warn" data-test="edits-affect">{{ allAffectText(ticked) }}</p>
        <button class="btn accept" data-test="edits-go" :disabled="!ticked.length" :data-busy="s.busy.value || null" v-signs:edits="{ on: 'edits', items: ticked.flatMap(c => readChange(s.slug.value, c)) }" @click="send">{{ agreeLabel(ticked.length) }}</button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.over { position: fixed; inset: 0; background: rgb(23 24 27 / 40%); display: grid; place-items: center; z-index: 50; padding: 20px }
.box { width: min(900px, 100%); height: calc(100vh - 40px); display: grid; grid-template-rows: auto minmax(0, 1fr) auto; box-shadow: 0 18px 48px rgb(0 0 0 / 22%); outline: none }
header { display: flex; justify-content: space-between; align-items: start; gap: 12px; padding: 14px 16px; border-bottom: 1px solid var(--line) }
header h2 { margin: 0 0 4px }
.rows { list-style: none; margin: 0; padding: 0; overflow: auto }
.rows li { display: grid; gap: 6px; padding: 12px 16px; border-bottom: 1px solid var(--line) }
/* No fill: it would hide the marks on the changed words. */
.rows li.on { box-shadow: inset 4px 0 var(--accept) }
.name { color: var(--agent) }
.tick { display: flex; gap: 8px; align-items: center; font-weight: 600; cursor: pointer }
.tick.off { font-weight: 400; color: var(--muted); cursor: default }
.tick input { width: 17px; height: 17px; margin: 0; accent-color: var(--accept) }
footer { display: grid; gap: 6px; justify-items: start; padding: 12px 16px; border-top: 1px solid var(--line-strong) }
.warn { color: var(--open) }
.said { padding: 6px 8px; border-radius: 6px; color: var(--accept); background: var(--accept-soft) }
.said.bad { color: var(--gap); background: var(--gap-soft) }
</style>
