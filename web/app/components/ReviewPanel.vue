<script setup lang="ts">
import { canConfirm } from '~/utils/desk'
import { causeText, groupReview, reliance, reviewItems, sameChange } from '~/utils/review'
import type { ReviewItem } from '~/utils/review'
import type { AmendedCause, ReconfirmCause } from '~/utils/types'

// Review and confirm: every item waiting on the developer, in an overlay over the page, with
// where it lives, why it is back if it was confirmed before, and a confirm per item. The
// list freezes when it opens: polling must not swap in content the developer has not read
// before they press Confirm. Every confirm sends the hash of the row shown.
const s = useSession()
const open = ref(false)
const shown = ref<ReviewItem[]>([])
const done = ref<Set<string>>(new Set())
const waiting = computed(() => s.pkg.value ? reviewItems(s.pkg.value) : [])
const unanswered = computed(() => shown.value.filter(w => !done.value.has(w.ref)))
// A change to something confirmed is answered on its own row, never with the others.
const left = computed(() => unanswered.value.filter(w => !w.change))
const asked = computed(() => unanswered.value.length - left.value.length)
const says = (w: ReviewItem) => JSON.stringify([w.hash, w.change])
// One requirement change that sent several items back is shown once, with them under it.
const blocks = computed(() => groupReview(shown.value))
const isAmended = (c: ReconfirmCause): c is AmendedCause => c.kind === 'amended'

// `bare`: no trigger button of its own; another page opens it, e.g. at one item.
withDefaults(defineProps<{ bare?: boolean }>(), { bare: false })

/** Rows that changed after the list was opened, and why the last press confirmed nothing. */
const renewed = ref(new Set<string>())
const refused = ref<string | null>(null)
/** Nothing was confirmed. What changed since the list was opened is shown as it is now. */
function again() {
  refused.value = s.notice.value
  const now = new Map(waiting.value.map(w => [w.ref, w]))
  renewed.value = new Set(shown.value.filter(w => now.has(w.ref) && says(now.get(w.ref)!) !== says(w)).map(w => w.ref))
  if (renewed.value.size) shown.value = shown.value.map(w => now.get(w.ref) ?? w)
}

/** Open, and if asked, bring one item into view and mark it for a moment. */
function show(at?: string) {
  shown.value = [...waiting.value]
  done.value = new Set()
  renewed.value = new Set()
  refused.value = null
  open.value = true
  if (at) {
    nextTick(() => {
      const el = document.querySelector<HTMLElement>(`[data-review-item="${CSS.escape(at)}"]`)
      if (!el) return
      el.scrollIntoView({ block: 'center' })
      el.classList.add('flash')
      setTimeout(() => el.classList.remove('flash'), 1800)
    })
  }
}
function close() {
  open.value = false
}
defineExpose({ show })

/** A row can be confirmed alone once every requirement it answers is confirmed. */
function blockedBy(w: ReviewItem): string {
  const p = s.pkg.value
  if (!p || w.kind === 'Requirement') return ''
  const c = canConfirm(p, { status: w.status, links: w.links })
  const still = c.waitingOn.filter(r => !done.value.has(r))
  return still.length ? `Confirm ${still.join(', ')} first` : ''
}
async function confirmOne(w: ReviewItem) {
  if (!await s.confirm([{ ref: w.ref, hash: w.hash }])) return again()
  refused.value = null
  if (s.pkg.value && !reviewItems(s.pkg.value).some(x => x.ref === w.ref)) done.value = new Set([...done.value, w.ref])
}
/** Answer the change on one row. One that stays, to be confirmed again, is shown as it is now. */
const answering = (w: ReviewItem) => async (send: () => Promise<boolean>) => {
  if (!await send()) { again(); return false }
  refused.value = null
  const now = s.pkg.value && reviewItems(s.pkg.value).find(x => x.ref === w.ref)
  if (now) shown.value = shown.value.map(x => x.ref === w.ref ? now : x)
  else done.value = new Set([...done.value, w.ref])
  return true
}
async function confirmAll() {
  if (!await s.confirm(left.value.map(w => ({ ref: w.ref, hash: w.hash })))) return again()
  refused.value = null
  if (s.pkg.value && reviewItems(s.pkg.value).length === 0) close()
  else if (s.pkg.value) {
    const still = new Set(reviewItems(s.pkg.value).map(x => x.ref))
    done.value = new Set(shown.value.filter(w => !still.has(w.ref)).map(w => w.ref))
  }
}
function go(section: ReviewItem['section'], ref: string) {
  close()
  s.openItem(section, ref)
}
function onKey(e: KeyboardEvent) {
  if (open.value && e.key === 'Escape') close()
}
onMounted(() => window.addEventListener('keydown', onKey))
onUnmounted(() => window.removeEventListener('keydown', onKey))
</script>

<template>
  <div v-if="!bare && s.developer.value && waiting.length" class="review">
    <button class="btn" data-test="review-all" :disabled="s.busy.value" @click="show">Review and confirm {{ waiting.length }}</button>
  </div>
  <SignOffWhy v-else-if="!bare && s.canWrite.value && waiting.length" />
  <Teleport to="body">
    <div v-if="open" class="scrim" data-test="review-scrim" @click.self="close">
      <section class="sheet panel" role="dialog" aria-modal="true" aria-labelledby="review-title" data-test="review-panel">
        <header>
          <div>
            <h2 id="review-title">Review and confirm</h2>
            <p class="muted">Requirements first, then the sheets and decisions that answer them. Anything that changes later comes back here.</p>
          </div>
          <button class="btn quiet" aria-label="Close" data-test="review-close" @click="close">✕</button>
        </header>
        <ol class="rows">
          <template v-for="b in blocks" :key="b.kind === 'group' ? `g-${b.requirement}` : b.item.ref">
            <li v-if="b.kind === 'group'" class="group" :data-review-group="b.requirement">
              <ol class="inner">
                <ReviewRow v-if="b.head" :item="b.head" :done="done.has(b.head.ref)" :changed="renewed.has(b.head.ref)" :blocked="blockedBy(b.head)" :around="answering(b.head)" @confirm="confirmOne(b.head)" @go="go(b.head.section, b.head.ref)">
                  <CauseDiff :cause="b.change" />
                </ReviewRow>
                <li v-else class="ghead" data-test="review-group-head">
                  <p><span class="mono ref">{{ b.requirement }}</span> was amended since you confirmed what relies on it · <button class="link" :data-review-cause="b.requirement" @click="go('requirements', b.requirement)">open {{ b.requirement }}</button></p>
                  <CauseDiff :cause="b.change" />
                </li>
              </ol>
              <p class="relies" data-test="review-relies">{{ b.dependents.length }} item{{ b.dependents.length === 1 ? '' : 's' }} rel{{ b.dependents.length === 1 ? 'ies' : 'y' }} on {{ b.requirement }}</p>
              <ol class="deps">
                <ReviewRow
                  v-for="d in b.dependents" :key="d.item.ref" :item="d.item" :done="done.has(d.item.ref)" :changed="renewed.has(d.item.ref)" :blocked="blockedBy(d.item)" :around="answering(d.item)"
                  @confirm="confirmOne(d.item)" @go="go(d.item.section, d.item.ref)"
                >
                  <p class="reliance" :data-review-reliance="d.item.ref">{{ reliance(d.cause, d.item.kind) }}</p>
                  <CauseDiff v-if="!sameChange(d.cause, b.change)" :cause="d.cause" />
                  <template v-for="(c, i) in d.others" :key="i">
                    <div v-if="isAmended(c)" class="also">
                      <p class="reliance">Also: {{ reliance(c, d.item.kind) }}</p>
                      <CauseDiff :cause="c" />
                    </div>
                    <p v-else class="also">Also: {{ causeText(c, d.item) }}</p>
                  </template>
                </ReviewRow>
              </ol>
            </li>
            <ReviewRow v-else :item="b.item" :done="done.has(b.item.ref)" :changed="renewed.has(b.item.ref)" :blocked="blockedBy(b.item)" :around="answering(b.item)" @confirm="confirmOne(b.item)" @go="go(b.item.section, b.item.ref)">
              <template v-if="b.item.status === 'needs_reconfirm'" #default>
                <template v-for="(c, i) in b.item.changed" :key="i">
                  <div v-if="isAmended(c)">
                    <p v-if="c.role" class="reliance" :data-review-reliance="b.item.ref">{{ reliance(c, b.item.kind) }}</p>
                    <CauseDiff :cause="c" />
                  </div>
                  <p v-else>
                    {{ causeText(c, b.item) }}<template v-if="c.kind === 'linked'"> · <button class="link" :data-review-cause="c.requirement" @click="go('requirements', c.requirement)">open {{ c.requirement }}</button></template>
                  </p>
                </template>
              </template>
            </ReviewRow>
          </template>
        </ol>
        <footer>
          <p v-if="refused" class="refused" role="alert" data-test="review-refused">{{ refused }}</p>
          <p v-if="asked" class="asked" data-test="review-asked">{{ asked }} would change something you confirmed: answer {{ asked === 1 ? 'it' : 'each' }} above.</p>
          <button v-if="left.length || !asked" class="btn accept" data-test="confirm-all" v-signs:review-all="{ items: readOf(s.slug.value, left) }" :disabled="!left.length" :data-busy="s.busy.value || null" @click="confirmAll">✓ Confirm all {{ left.length }}</button>
          <button class="btn quiet" @click="close">Not yet</button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.refused { margin: 0; flex-basis: 100%; color: var(--open); font-size: 12.5px }
.review { display: flex; gap: 10px }
.scrim { position: fixed; inset: 0; background: rgb(23 24 27 / 40%); display: grid; place-items: start center; padding: 6vh 16px; z-index: 50; overflow: auto }
.sheet { width: min(900px, 100%); max-height: 86vh; display: grid; grid-template-rows: auto minmax(0, 1fr) auto; box-shadow: 0 18px 48px rgb(0 0 0 / 22%) }
header { display: flex; justify-content: space-between; gap: 12px; padding: 14px 16px; border-bottom: 1px solid var(--line) }
header h2 { margin: 0 0 4px }
header p { margin: 0; font-size: 13px }
.rows { list-style: none; margin: 0; padding: 0; overflow: auto }
.rows p { margin: 0 }
.group { border-bottom: 1px solid var(--line-strong) }
.inner, .deps { list-style: none; margin: 0; padding: 0 }
.ghead { display: grid; gap: 6px; padding: 10px 16px; border-bottom: 1px solid var(--line); background: var(--open-soft) }
.ref { color: var(--agent) }
.relies { padding: 8px 16px 2px; font: 500 11px var(--mono); letter-spacing: .06em; text-transform: uppercase; color: var(--muted) }
.deps { margin-left: 22px; border-left: 2px solid var(--line-strong) }
.deps :deep(.why) { background: var(--panel-2) }
.reliance { font-size: 13px }
.also { display: grid; gap: 4px; border-top: 1px dashed var(--line-strong); padding-top: 6px }
.link { font: inherit; font-size: 12.5px; color: var(--agent); background: none; border: 0; padding: 0; cursor: pointer }
.link:hover { text-decoration: underline }
footer { display: flex; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--line) }
.asked { margin: 0; align-self: center; font-size: 13px; color: var(--open) }
</style>
