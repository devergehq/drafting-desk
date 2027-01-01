<script setup lang="ts">
import type { Sent } from '~/components/EditsList.vue'
import { agreedText, answeredText, asksEdit, editChangedText, notByKey, refList, refusedFor, waitingEdits } from '~/utils/changes'
import type { Change } from '~/utils/changes'
import { isWaiting } from '~/utils/desk'
import { plainText } from '~/utils/markdown'
import { inboxLink, isOpenQuestion, KIND_LABEL, leftOpen, safeUrl, whoText } from '~/utils/project'
import { answeredBy, areaOrder, areaState, openIn, openWords, waitingByArea, checksFor, PASSES, reviewItems, sectionFor, sendBackBody, waitingOn } from '~/utils/projectView'
import type { Pass, ReviewItem } from '~/utils/projectView'
import type { LinearSource } from '~/utils/linear'
import type { Had } from '~/utils/once'
import { contentOf, sameAsShown } from '~/utils/shown'
import type { Read } from '~/utils/shown'
import type { LinearMirror, Package } from '~/utils/types'
import { pageOf } from '~/utils/sheets'
import { sinceShort } from '~/utils/whatChanged'

// One area, reviewed in passes: each item read against its spec text, its ruling and its
// questions on one screen, then confirmed, sent back to the area's agent, or asked about.
const route = useRoute()
const slug = computed(() => String(route.params.slug))
const areaKey = computed(() => String(route.params.area))
const { view: v, error, load } = useProject(slug)
const desk = useDesk()
const { developer, signed, noSignOff, signInHow } = desk

const area = computed(() => v.value?.areas.find(a => a.area === areaKey.value) ?? null)
const pkg = ref<Package | null>(null)
async function loadPkg() {
  const want = area.value?.slug
  if (!want) return
  try {
    const p = await desk.pkg(want)
    // A slow answer for the area you just left must not land under this one.
    if (area.value?.slug === want) {
      knowNow(want, p, undefined, r => r.key ?? r.ref)
      pkg.value = p
    }
  }
  catch (e) { if (area.value?.slug === want) status.value = { ok: false, text: e instanceof Error ? e.message : String(e) } }
}
// The Linear mirror changes when an agent imports or refreshes it, not while you read, so it
// loads with the area and then once a minute.
const mirror = ref<LinearMirror | null>(null)
async function loadMirror() {
  const want = areaKey.value
  const m = await desk.linear(slug.value, want)
  if (areaKey.value === want && m) mirror.value = m
}
let mirrorTimer: ReturnType<typeof setInterval> | undefined
watch([slug, areaKey], () => { mirror.value = null; loadMirror() }, { immediate: true })
onMounted(() => { mirrorTimer = setInterval(loadMirror, 60000) })
onUnmounted(() => clearInterval(mirrorTimer))
/** Links sit on sheets and decisions: a requirement's are those of the items that answer it. */
const linearSources = computed<LinearSource[]>(() => {
  const it = current.value
  if (!it || !pkg.value) return []
  return it.kind === 'requirement' ? answeredBy(pkg.value, it.ref) : [{ ref: it.ref, label: it.label, title: it.title }]
})
// Switching areas clears the last one's items first, so nothing is confirmed against the wrong session.
watch(() => area.value?.slug, (now, before) => { if (now !== before) pkg.value = null; loadPkg() }, { immediate: true })
// The agent may rewrite while you read: keep the area fresh, as the project view is.
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => { timer = setInterval(loadPkg, 8000) })
onUnmounted(() => clearInterval(timer))

/** Closed, the area refuses every answer: nothing is offered here, and its session still shows it all. */
const closed = computed(() => area.value?.left_open != null)
const items = computed<ReviewItem[]>(() => pkg.value && v.value && pkg.value.session.slug === area.value?.slug && !closed.value ? reviewItems(pkg.value, v.value) : [])
const byPass = computed(() => {
  const m = new Map<Pass, ReviewItem[]>(PASSES.map(p => [p.key, []]))
  for (const it of items.value) m.get(it.pass)!.push(it)
  return m
})
/** The pass to show while no item is: one with nothing in it, say. */
const passAsked = ref(route.query.pass as Pass | undefined)
const reading = useReading((query) => {
  passAsked.value = query.pass as Pass | undefined
  writingOn.value = following.value = null
})
// The item asked for, or the one already on the screen, whatever pass it is in by now: an agent's
// change adds to the list and never swaps the item being read.
// While they write about it, it stays even if it has left the list: the words are about that item,
// and a box that goes away would let the rest of them act as keys.
const writingOn = shallowRef<ReviewItem | null>(null)
/** Where to go once a confirmed item leaves the list. */
const following = ref<string | null>(null)
const shown = computed(() => {
  const find = (ref: string | null | undefined) => ref ? items.value.find(i => i.ref === ref) : undefined
  const on = writingOn.value
  if (on) return find(on.ref) ?? on
  return find(reading.chosen.value) ?? find(following.value) ?? null
})
const pass = computed<Pass>(() => {
  if (shown.value) return shown.value.pass
  const q = passAsked.value
  if (q && byPass.value.has(q)) return q
  return PASSES.find(p => byPass.value.get(p.key)!.length)?.key ?? 'as_written'
})
const list = computed(() => byPass.value.get(pass.value) ?? [])
const current = computed<ReviewItem | null>(() => shown.value ?? list.value[0] ?? null)
/** What changed on an item since they last acted on it. */
const whatOn = (ref: string) => pkg.value?.what_changed?.[ref]
/** An item as it is signed here: with the panel above it, if that shows all that changed. */
const asShown = (i: ReviewItem) => ({ ref: i.ref, hash: i.hash, label: i.label, panel: i.ref === current.value?.ref && !!whatOn(i.ref)?.whole })
const loaded = computed(() => !!v.value && !!pkg.value && pkg.value.session.slug === area.value?.slug)
reading.follow(() => current.value && { ref: current.value.ref, text: current.value.hash },
  // Closed, it shows no item: the address keeps the one they were on, for when it is open again.
  () => loaded.value && !closed.value ? { pass: pass.value, item: current.value?.ref } : null)
const passInfo = computed(() => PASSES.find(p => p.key === pass.value)!)

function go(p: Pass, item = byPass.value.get(p)?.[0]?.ref) {
  writingOn.value = following.value = null
  passAsked.value = p
  reading.choose(item ?? null)
}
function step(d: 1 | -1) {
  const all = items.value
  if (!current.value || !all.length) return
  // Not found: it was confirmed and written about since. Then to the one that follows it.
  const i = all.findIndex(x => x.ref === current.value!.ref)
  const next = i < 0 && all.find(x => x.ref === following.value)
  const n = next || all[Math.max(0, Math.min(all.length - 1, i + d))]!
  go(n.pass, n.ref)
}

const status = ref<{ ok: boolean, text: string } | null>(null)
const unsaved = makeUnsaved(computed(() => area.value?.slug ?? ''), (text) => { status.value = text === null ? null : { ok: false, text } })
const busy = ref(false)
const confirmedHere = ref(0)
const wait = computed(() => pkg.value && current.value ? waitingOn(pkg.value, current.value) : [])
const checks = computed(() => current.value && v.value && pkg.value ? checksFor(current.value, v.value, pkg.value) : [])

async function refresh() {
  await Promise.all([load(), loadPkg()])
}

async function confirmItems(list: ReviewItem[]): Promise<boolean> {
  if (!area.value || !list.length) return false
  const from = area.value.slug
  const items = list.map(asShown)
  return record(list, readOf(from, items), list.length === 1 ? `${list[0]!.label} was not confirmed` : 'Not confirmed', async () => {
    const r = await desk.confirm(from, items)
    confirmedHere.value += r.confirmed.length
    return confirmedText(list.map(i => i.label), r.confirmed.length)
  })
}
/** Record what they decided about these, say so, and go on to the next one. `answers`: the
 *  question it answers, which then says itself that nothing was saved. */
async function record(list: ReviewItem[], read: Read[], not: string, send: () => Promise<string>, answers?: Change): Promise<boolean> {
  busy.value = true
  const question = answers && unsaved.of(answers)
  // Answered in the list of many edits, while the page shows another item: it stays there.
  const nextRef = answers && current.value && !list.some(i => i.ref === current.value!.ref) ? null : nextAfter(list)
  const still = reading.mark()
  following.value = nextRef?.ref ?? null
  try {
    const done = status.value = { ok: true, text: await send() }
    unsaved.clear()
    await refresh()
    // Also when the page could not be read again just now.
    status.value = done
    // Only for a reader who waited: one who has moved on since, or begun to write, stays where they are.
    if (nextRef && still() && mode.value === 'none') go(nextRef.pass, nextRef.ref)
    return true
  }
  catch (e) {
    const say = () => {
      if (question) unsaved.say(question, e)
      else status.value = { ok: false, text: failed(not, e, list.length === 1 ? list[0]!.label : '') }
    }
    unsaved.clear()
    say()
    await readAgain(e, read, refresh)
    // Reading again clears it, and the question may be gone by now.
    say()
    return false
  }
  finally {
    busy.value = false
  }
}
// A change to something confirmed is answered by itself: its question takes the place of Confirm.
async function answerChange(c: Change, agreed: boolean, note: string): Promise<boolean> {
  // In the list of many edits it need not be the item on the page.
  const it = items.value.find(i => i.ref === (c.by?.ref ?? c.old.ref)) ?? current.value
  if (!area.value || !it) return false
  const from = area.value.slug
  return record([it], readChange(from, c), 'Nothing was saved', async () =>
    saved(await desk.answerChange(from, c, agreed, note), answeredText(c, agreed)), c)
}
provide(CHANGES, { slug: computed(() => area.value?.slug ?? ''), pkg, developer, busy, answerChange, unsaved, keepKey: ref => `${wordsOf(area.value?.slug ?? '', ref)}keep` })
// Many edits of confirmed requirements at once: see components/EditsList.vue.
const editsOpen = ref(false)
const edits = computed(() => pkg.value && loaded.value && !closed.value ? waitingEdits(pkg.value) : [])
watch(() => area.value?.slug, () => { editsOpen.value = false })
async function agreeToEdits(these: Change[]): Promise<Sent> {
  const from = area.value!.slug
  const refs = these.map(c => c.old.ref)
  // As after a single answer: an item that is done makes room for the next one.
  const done = items.value.filter(i => refs.includes(i.ref))
  const nextRef = done.some(i => i.ref === current.value?.ref) ? nextAfter(done) : null
  const still = reading.mark()
  following.value = nextRef?.ref ?? null
  busy.value = true
  try {
    const r = await desk.agreeToEdits(from, these)
    unsaved.clear()
    status.value = null
    confirmedHere.value += refs.length
    // Whatever is asked here next is new, and not this one changed.
    for (const c of these) useShown().forget(readAsked(from, c).id)
    await refresh()
    if (nextRef && still() && mode.value === 'none') go(nextRef.pass, nextRef.ref)
    return { ok: true, text: () => saved(r, agreedText(refs, edits.value.filter(c => !refs.includes(c.old.ref)).length)) }
  }
  catch (e) {
    await refresh()
    // Told only while there are other words to read again: the question may be gone altogether.
    const other = refusedFor(e)
    const again = other && pkg.value?.requirements.some(r => r.ref === other && asksEdit(r))
    const on = refList(refs)
    return { ok: false, text: here => here && again ? editChangedText(other) : failed(here ? 'Nothing was saved' : `Your answer on ${on} was not saved`, e, on) }
  }
  finally {
    busy.value = false
  }
}
/** The list has nothing left to show, or was closed before the desk answered. */
function saidByEdits(what: { ok: boolean, text: string }) {
  editsOpen.value = false
  status.value = what
}
const labelOf = (ref: string) => items.value.find(i => i.ref === ref)?.label ?? ref

/** The item to show once these leave the list: the next one after the last of them. */
function nextAfter(done: ReviewItem[]): ReviewItem | null {
  const gone = new Set(done.map(d => d.ref))
  const all = items.value
  const last = Math.max(...done.map(d => all.findIndex(x => x.ref === d.ref)))
  return all.slice(last + 1).find(x => !gone.has(x.ref)) ?? all.find(x => !gone.has(x.ref)) ?? null
}

// Send back: a note pinned to the item, which the area's agent reads with `drafting-desk inbox`.
const mode = ref<'none' | 'back' | 'ask'>('none')
// The words belong to the item and the form, and are kept until they are sent: see useDrafts.
const drafts = useDrafts()
const wordsOf = (areaSlug: string, ref = '') => `area:${areaSlug}:${ref && `${ref}:`}`
/** The keys that hold typed words, for an area or one item of it. */
const typed = (areaSlug: string, ref = '') => drafts.under(wordsOf(areaSlug, ref)).filter(k => !k.endsWith(':read'))
const keyFor = (what: 'back' | 'ask' | 'owner' | 'keys' | 'read') => `${wordsOf(area.value?.slug ?? '', current.value?.ref ?? '-')}${what}`
const note = useDraft(() => keyFor('back'))
const askText = useDraft(() => keyFor('ask'))
const askOwner = useDraft(() => keyFor('owner'))
// Filled in with the item's own key, which is not something they wrote. What they make of it is
// kept, also when they take every key out: a space stands for that, as no words at all end them.
const ownKey = computed(() => current.value?.kind === 'requirement' && current.value.item.key ? current.value.item.key : '')
const keysKept = useDraft(() => keyFor('keys'))
const askKeys = computed({
  get: () => keysKept.value ? keysKept.value.trimStart() : ownKey.value,
  set: (v: string) => { keysKept.value = v === ownKey.value ? '' : v || ' ' },
})
const ASK = ['ask', 'owner', 'keys'] as const
/** Keys taken out are part of a question. With no question and no name there is nothing to keep,
 *  and nothing would say that the field is empty: the item's own key is back. */
function noEmptyKeys() {
  if (!askText.value.trim() && !askOwner.value.trim() && !keysKept.value.trim()) keysKept.value = ''
}
/** The form to show with an item: the one with words that were not sent. */
const unsentForm = () => drafts.has(keyFor('back')) ? 'back' : ASK.some(w => drafts.has(keyFor(w))) ? 'ask' : 'none'
/** What the item said when the words were begun, so that a change since then is not missed. */
const readAs = useDraft(() => keyFor('read'))
watch([unsentForm, () => current.value?.hash], ([form, hash]) => {
  if (form === 'none') { if (readAs.value) readAs.value = '' }
  else if (!readAs.value && hash) readAs.value = hash
}, { flush: 'sync' })
const changedSince = computed(() => !!readAs.value && !!current.value && !sameAsShown(readAs.value, current.value.hash, isWaiting(current.value.status)))
const unsentOn = (ref: string) => !!area.value && typed(area.value.slug, ref).length > 0
useUnsent(() => (mode.value === 'back' && !!note.value.trim()) || (mode.value === 'ask' && ASK.some(w => drafts.has(keyFor(w)))))
const noteEl = ref<HTMLTextAreaElement | null>(null)
const askEl = ref<HTMLTextAreaElement | null>(null)
function open(m: 'back' | 'ask') {
  writingOn.value = current.value
  mode.value = m
  nextTick(() => (m === 'back' ? noteEl : askEl).value?.focus())
}
watch(mode, (m, before) => {
  if (m === 'none') writingOn.value = null
  if (before === 'ask') noEmptyKeys()
}, { flush: 'sync' })
/** The desk already had these words. Asked only while they are the ones in the form. */
const had = ref<Had | null>(null)
const words = () => mode.value === 'back' ? note.value : askText.value
const asking = computed(() => had.value?.words === words())
watch([mode, () => current.value?.ref], () => { had.value = null }, { flush: 'sync' })
/** Ask, unless they have gone on since, and no longer see these words. */
function ask(it: Had, seen: boolean) {
  had.value = seen ? it : null
  status.value = seen ? null : { ok: true, text: saved({ again: true }, '') }
}
/** What the reader answered. Its button goes away, so the words take the focus. */
function answer(again: boolean) {
  const h = had.value
  if (!h || !asking.value) return
  desk.answered(h.press)
  ;(mode.value === 'back' ? noteEl : askEl).value?.focus()
  if (again) return void (mode.value === 'back' ? sendBack() : raise())
  had.value = null
  if (mode.value === 'back') note.value = ''
  else for (const w of ASK) drafts.set(keyFor(w), '')
  mode.value = 'none'
}
watch(() => `${area.value?.slug} ${current.value?.ref}`, () => {
  noEmptyKeys()
  mode.value = current.value ? unsentForm() : 'none'
  if (mode.value !== 'none') writingOn.value = current.value
})
/** Words about an item that is not in the list any more: it was confirmed or rewritten since. */
const FORM = { back: 'Send back', ask: 'Question', owner: 'Who answers it', keys: 'Keys it holds open', keep: 'Why keep it' } as Record<string, string>
const left = computed(() => {
  const a = area.value
  if (!a || !loaded.value) return []
  return typed(a.slug).flatMap((key) => {
    const [ref, what] = key.slice(wordsOf(a.slug).length).split(':') as [string, string]
    if (ref === current.value?.ref || items.value.some(i => i.ref === ref)) return []
    return [{ key, label: `${ref} · ${FORM[what]}`, text: drafts.get(key) }]
  })
})

async function sendBack() {
  const it = current.value
  if (!it || !area.value || !note.value.trim()) return
  busy.value = true
  const still = reading.mark()
  const key = keyFor('back')
  const sent = note.value
  try {
    const r = await desk.say(area.value.slug, sectionFor(it), it.ref, sendBackBody(it, sent))
    if (r.again) return ask({ words: sent, press: r.press }, mode.value === 'back' && keyFor('back') === key && note.value === sent)
    had.value = null
    status.value = { ok: true, text: `Sent ${it.label} back to the ${areaKey.value} agent. It stays here until rewritten.` }
    // Words typed since, here, on another item or in the other form, are not the ones that were sent.
    const same = drafts.get(key) === sent
    if (same) drafts.set(key, '')
    if (same && keyFor('back') === key) {
      if (mode.value === 'back') mode.value = 'none'
      if (mode.value === 'none' && still()) step(1)
    }
  }
  catch (e) { status.value = { ok: false, text: failed('Not sent', e) } }
  finally { busy.value = false }
}

async function raise() {
  const asked = askText.value
  if (!asked.trim()) return
  const [key, ownerKey, keysKey] = ASK.map(keyFor) as [string, string, string]
  busy.value = true
  try {
    const keys = askKeys.value.split(/[\s,]+/).map(k => k.trim()).filter(Boolean)
    const r = await desk.raiseQuestion(slug.value, { area: areaKey.value, question: asked, owner: askOwner.value, keys })
    if (r.again) return ask({ words: asked, press: r.press }, mode.value === 'ask' && keyFor('ask') === key && askText.value === asked)
    had.value = null
    status.value = { ok: true, text: `Recorded ${r.question.ref} as a draft${r.question.owner ? ` for ${r.question.owner}` : ''}.` }
    if (drafts.get(key) === asked) {
      drafts.set(key, '')
      drafts.set(ownerKey, '')
      drafts.set(keysKey, '')
      if (keyFor('ask') === key && mode.value === 'ask') mode.value = 'none'
    }
    await load()
  }
  catch (e) { status.value = { ok: false, text: failed('Not recorded', e) } }
  finally { busy.value = false }
}

// The same-as-spec batch: shown once, untick any doubt, confirm the rest.
const batchOpen = ref(false)
const unticked = ref(new Set<string>())
const batch = computed(() => (byPass.value.get('as_written') ?? []).filter(i => !i.change))
// What the open dialog lists stays as it was opened, so nothing joins it between reading and confirming.
const offered = ref<ReviewItem[]>([])
/** Why the last press confirmed nothing, and which of the list changed. */
const batchSaid = ref<string | null>(null)
const renewed = ref(new Set<string>())
function openBatch() {
  batchSaid.value = null
  renewed.value = new Set()
  offered.value = [...batch.value]
  unticked.value = new Set()
  batchOpen.value = true
}
const ticked = computed(() => offered.value.filter(i => !unticked.value.has(i.ref)))
// Closed while one of the two lists is open: every press in it would be refused.
const CLOSED = 'This area was closed, so nothing here can be confirmed.'
watch(closed, (now) => {
  if (now && (batchOpen.value || editsOpen.value)) {
    batchOpen.value = editsOpen.value = false
    status.value = { ok: false, text: CLOSED }
  }
  else if (!now && status.value?.text === CLOSED) status.value = null
})
function toggle(ref: string) {
  const s = new Set(unticked.value)
  if (s.has(ref)) s.delete(ref)
  else s.add(ref)
  unticked.value = s
}
async function confirmBatch() {
  const these = offered.value
  const pressed = ticked.value
  const ok = await confirmItems(pressed)
  if (offered.value !== these) return
  const now = new Map(items.value.map(i => [i.ref, i]))
  // The answer can be lost and the desk have them all the same: read again, they are confirmed.
  const p = pkg.value
  const confirmed = new Set([...p?.requirements ?? [], ...p?.sheets ?? [], ...p?.decisions ?? []].filter(x => x.status === 'confirmed').map(x => `${x.ref} ${x.content_hash}`))
  const has = (i: ReviewItem) => confirmed.has(`${i.ref} ${contentOf(i.hash)}`)
  if (!ok && pressed.every(has)) status.value = { ok: true, text: pressed.length === 1 ? `Confirmed ${pressed[0]!.label}.` : `All ${pressed.length} are confirmed.` }
  const differs = ok ? [] : these.filter(i => !has(i) && now.get(i.ref)?.hash !== i.hash)
  if (!differs.length) return void (batchOpen.value = false)
  // Still open, with the words as they are now. One that is not word for word the spec any more
  // is read on its own.
  const stays = new Set(batch.value.map(i => i.ref))
  const gone = differs.filter(i => !stays.has(i.ref)).map(i => i.label)
  batchSaid.value = [status.value?.text, gone.length ? `No longer as written, so not in this list: ${gone.join(', ')}.` : ''].filter(Boolean).join(' ')
  renewed.value = new Set(differs.map(i => i.ref))
  offered.value = these.filter(i => stays.has(i.ref)).map(i => now.get(i.ref)!)
}

function confirmCurrent() {
  if (current.value && confirmable.value) confirmItems([current.value])
}
function confirmByKey(e: KeyboardEvent): string | null {
  const it = current.value
  if (!it) return null
  const not = `${it.label} is not confirmed`
  // Not while a form is open beside it: whoever is writing about an item is not done with it.
  if (mode.value !== 'none') return `${not}: a form is open. Send it or close it with Escape first.`
  if (it.change) return notByKey(it.change)
  if (confirmReason.value) return `${not}. ${confirmReason.value}`
  if (busy.value && reading.refuse(e)) return 'C did nothing, because the page is still busy with the last action.'
  if (!confirmable.value) return `${it.label} has nothing to confirm.`
  if (!reading.takes(e)) return `${not}, because the page had just changed. Read it, then press C.`
  confirmItems([it])
  return null
}
const none = (act: () => void) => () => { act(); return null }
const shortcutNote = useShortcuts({
  j: none(() => step(1)),
  k: none(() => step(-1)),
  c: confirmByKey,
  b: none(() => { if (developer.value && current.value) open('back') }),
  q: none(() => { if (signed.value) open('ask') }),
})
function onEscape(e: KeyboardEvent) {
  if (e.key !== 'Escape') return
  if (batchOpen.value) return void (batchOpen.value = false)
  if (editsOpen.value) return void (editsOpen.value = false)
  // A form with kept words opens by itself, without the focus.
  if (mode.value !== 'none' && ((e.target as HTMLElement).closest?.('.form') || (e.target === document.body && !document.querySelector('[role="dialog"]')))) mode.value = 'none'
}
onMounted(() => window.addEventListener('keydown', onEscape))
onUnmounted(() => window.removeEventListener('keydown', onEscape))

/** Whether it is the reader's to confirm. While the page is busy the button stays on, and says so when pressed. */
const confirmable = computed(() => !!current.value && items.value.some(i => i.ref === current.value!.ref) && !current.value.change && developer.value && !wait.value.length)
const confirmReason = computed(() => {
  if (!developer.value) return noSignOff.value ?? `Only you can confirm: ${signInHow.value}.`
  if (wait.value.length) return `Confirm ${wait.value.join(', ')} first: this satisfies ${wait.value.length === 1 ? 'it' : 'them'}.`
  return ''
})

/** How a ruling or an answer came in, by `ruling <ref>` and `question <ref>`. */
const cameIn = (item: string) => v.value?.came_in?.[item]
const ruling = (ref: string | null | undefined) => v.value?.rulings.find(r => r.ref === ref) ?? null
const questionsOf = (it: ReviewItem) => (it.meta?.questions ?? []).map(ref => v.value?.questions.find(q => q.ref === ref)).filter(Boolean)
const strip = computed(() => v.value ? areaOrder(v.value.areas, v.value.inbox) : [])
const waiting = computed(() => waitingByArea(v.value?.inbox ?? []))
const stateOf = (a: Parameters<typeof areaState>[0]) => areaState(a, waiting.value)
/** Its questions that wait for your answer: they are answered in the session, not in this review. */
const still = computed(() => area.value && v.value ? openIn(area.value, v.value, desk.developerName.value) : null)
const asked = computed(() => still.value?.asked ?? [])
const openText = computed(() => still.value ? openWords(still.value).map(o => plainText(o.text)).join(' · ') : '')
const countLine = computed(() => {
  const a = area.value!
  return [
    a.items && `${a.items.confirmed} of ${a.items.total} confirmed`,
    closed.value ? a.left_open && leftOpen(a.left_open) : `${items.value.length} ${openText.value ? 'to confirm' : 'wait on you'}`,
    openText.value,
    confirmedHere.value && `${confirmedHere.value} confirmed this visit`,
  ].filter(Boolean).join(' · ')
})
/** The next area with something waiting on you, after this one. */
const nextArea = computed(() => strip.value.find(a => a.area !== areaKey.value && stateOf(a) === 'todo') ?? null)
</script>

<template>
  <TopBar ticket="Review" :title="area ? plainText(area.title) : undefined" :crumb="v ? { slug, project: plainText(v.project.title), area: areaKey } : null" />
  <main class="page">
    <p v-if="error" class="state error panel" data-test="page-error">{{ error }}</p>
    <p v-if="!v && !error" class="state panel">Loading the project…</p>
    <p v-else-if="v && !area" class="state panel">No area <span class="mono">{{ areaKey }}</span> in this project. <NuxtLink :to="`/projects/${slug}`">Back to the project</NuxtLink></p>
    <template v-else-if="v && area">
      <ProjectTabs :slug="slug" active="area" />
      <section class="head">
        <div>
          <span class="eyebrow">Area review · {{ area.area }}</span>
          <h1>{{ plainText(area.title) }}</h1>
        </div>
        <p class="faint" data-test="review-count">
          {{ countLine }}
          · <NuxtLink :to="`/sessions/${area.slug}`" class="alink">open the area's session</NuxtLink>
        </p>
      </section>
      <p v-if="area.hold_reason" class="panel held">Held: <InlineText :text="area.hold_reason" nolinks /> Its keys stay open until it is released.</p>

      <div v-if="!pkg" class="state panel">Loading the area…</div>
      <KeptWords :words="left" />
      <div v-if="pkg" class="review">
        <nav class="panel passes" aria-label="Passes" data-test="passes">
          <button v-if="edits.length > 1 && developer" class="btn batchbtn" data-test="open-edits" @click="editsOpen = true">Answer the {{ edits.length }} changes in one list…</button>
          <button
            v-for="(p, i) in PASSES" :key="p.key" class="pass" :class="{ on: p.key === pass }" :data-pass="p.key"
            :aria-current="p.key === pass ? 'step' : undefined" @click="go(p.key)"
          >
            <span class="pn mono">{{ i + 1 }}</span>
            <span class="pl">{{ p.label }}</span>
            <span class="pc mono">{{ byPass.get(p.key)!.length }}</span>
          </button>
          <div class="ilist" data-test="pass-items">
            <p class="faint hint">{{ passInfo.hint }}</p>
            <button v-if="pass === 'as_written' && batch.length && developer" class="btn accept batchbtn" data-test="open-batch" @click="openBatch">Confirm the {{ batch.length }} as written…</button>
            <button
              v-for="it in list" :key="it.ref" class="irow" :class="{ on: current?.ref === it.ref }" :data-item="it.ref" @click="go(pass, it.ref)"
            >
              <span class="mono il">{{ it.label }}<template v-if="it.label !== it.ref"> · {{ it.ref }}</template></span>
              <span class="it">{{ plainText(it.title) }}</span>
              <span v-if="it.kind === 'sheet'" class="faint im">{{ pageOf(it.item).label }} page</span>
              <span class="faint im"><template v-if="it.change?.by">would replace {{ it.change.old.ref }}<template v-if="it.blocks"> · </template></template><template v-else-if="it.change">{{ it.change.edit ? 'confirmed, and the agent wants to change it' : 'the agent asks to withdraw it' }}<template v-if="it.blocks"> · </template></template><template v-else-if="whatOn(it.ref)">{{ sinceShort(it.ref, whatOn(it.ref)!) }}<template v-if="it.blocks"> · </template></template><template v-else-if="it.status === 'needs_reconfirm'">changed since you confirmed · </template><template v-if="it.blocks">{{ it.blocks }} lean on it</template></span>
              <span v-if="unsentOn(it.ref)" class="tag open unsent" data-test="unsent">Not sent</span>
            </button>
            <p v-if="!list.length" class="faint empty">Nothing in this pass.</p>
          </div>
        </nav>

        <article v-if="current" v-shows="readOf(area.slug, [current])" class="panel detail" :data-detail="current.ref">
          <header class="dh">
            <span class="mono dl">{{ current.label }}<template v-if="current.label !== current.ref"> · {{ current.ref }}</template></span>
            <span class="tags">
              <SpecChip v-if="current.kind === 'requirement' && current.item.spec_status" :status="current.item.spec_status" />
              <span v-if="current.kind === 'decision'" class="tag" :class="current.item.kind && current.item.kind !== 'design' ? 'agent' : ''">{{ KIND_LABEL[current.item.kind ?? 'design'] }}</span>
              <NuxtLink v-if="current.kind === 'sheet'" :to="{ path: `/sessions/${area.slug}`, query: { view: 'workbook', section: pageOf(current.item).key } }" class="alink" data-test="sheet-page">on the {{ pageOf(current.item).label }} page</NuxtLink>
              <span v-if="current.kind === 'sheet'" class="tag">{{ current.item.kind }}</span>
              <StatusPill :status="current.status" />
            </span>
          </header>
          <WhatChanged v-if="whatOn(current.ref)" :key="current.ref" :slug="area.slug" :item="current" :kind="current.kind" :says="current.item" :what="whatOn(current.ref)!" />

          <template v-if="current.kind === 'requirement'">
            <div v-if="current.item.spec_text != null && current.meta?.verbatim" class="block">
              <h3>The spec says, and the design keeps it word for word</h3>
              <p class="text"><InlineText :text="current.item.text" /></p>
            </div>
            <div v-else-if="current.item.spec_text != null" class="vs">
              <div class="block">
                <h3>The spec says</h3>
                <p class="text muted"><InlineText :text="current.item.spec_text" /></p>
              </div>
              <div class="block eff">
                <h3>The design reads it as</h3>
                <p class="text"><InlineText :text="current.item.text" /></p>
              </div>
            </div>
            <div v-else class="block">
              <h3>{{ current.item.origin === 'agent' ? 'Added by the agent' : 'Requirement' }}</h3>
              <p class="text"><InlineText :text="current.item.text" /></p>
            </div>
            <p v-if="current.item.intent" class="intent">Read by intent: <InlineText :text="current.item.intent" /></p>

            <div v-for="a in current.item.amendments.filter(a => a.ruling || a.reason)" :key="a.revision" class="block ruling" data-test="ruling">
              <h3>Revision {{ a.revision }}<template v-if="a.ruling">, by ruling <span class="mono">{{ a.ruling }}</span></template></h3>
              <template v-if="ruling(a.ruling)">
                <blockquote>“<InlineText :text="ruling(a.ruling)!.quote" />”</blockquote>
                <p class="faint small">{{ whoText(ruling(a.ruling)!.who, cameIn(`ruling ${a.ruling}`)) }}, {{ ruling(a.ruling)!.decided_on }}<template v-if="cameIn(`ruling ${a.ruling}`)?.by !== 'agent' && safeUrl(ruling(a.ruling)!.url)"> · <a :href="safeUrl(ruling(a.ruling)!.url)!" target="_blank" rel="noopener noreferrer" class="alink">source</a></template></p>
                <BroughtIn :of="cameIn(`ruling ${a.ruling}`)" :url="ruling(a.ruling)!.url" />
              </template>
              <p v-if="a.reason" class="small">Why: <InlineText :text="a.reason" /></p>
            </div>

            <div v-if="questionsOf(current).length" class="block">
              <h3>Questions on this key</h3>
              <ul class="qs">
                <li v-for="q in questionsOf(current)" :key="q!.ref">
                  <span class="mono">{{ q!.ref }}</span>
                  <span class="tag" :class="isOpenQuestion(q!.state) ? 'open' : q!.state === 'answered' ? 'ok' : ''">{{ q!.state === 'draft' ? 'not raised' : q!.state }}</span>
                  <span class="faint small">{{ q!.owner }}</span>
                  <InlineText class="qtext" :text="q!.question" />
                  <span v-if="q!.answer" class="small">Answer: <InlineText :text="q!.answer" /></span>
                  <BroughtIn :of="cameIn(`question ${q!.ref}`)" :url="q!.url" />
                </li>
              </ul>
            </div>

            <div class="block">
              <h3>What answers it in this area</h3>
              <ul v-if="pkg && answeredBy(pkg, current.ref).length" class="answers">
                <li v-for="x in answeredBy(pkg, current.ref)" :key="x.ref"><span class="mono">{{ x.label }}</span> {{ plainText(x.title) }} <StatusPill :status="x.status" /></li>
              </ul>
              <p v-else class="faint small">Nothing here yet. Other areas that use it show it on their own review.</p>
            </div>
          </template>

          <template v-else-if="current.kind === 'decision'">
            <h2 class="dtitle">{{ plainText(current.item.title) }}</h2>
            <dl v-if="current.item.layer || current.item.mechanism || current.item.prevents || current.item.repo" class="meta">
              <template v-if="current.item.layer"><dt>Layer</dt><dd>{{ current.item.layer }}</dd></template>
              <template v-if="current.item.mechanism"><dt>Mechanism</dt><dd><InlineText :text="current.item.mechanism" /></dd></template>
              <template v-if="current.item.prevents"><dt>Prevents</dt><dd><InlineText :text="current.item.prevents" /></dd></template>
              <template v-if="current.item.repo"><dt>Lands in</dt><dd class="mono">{{ current.item.repo }}</dd></template>
            </dl>
            <div v-if="current.item.context" class="block"><h3>Context</h3><BlockText :text="current.item.context" /></div>
            <div class="block">
              <h3>Chosen: {{ current.item.chosen.label }}</h3>
              <BlockText :text="current.item.chosen.summary" />
            </div>
            <div v-if="current.item.rejected.length" class="block">
              <h3>Rejected</h3>
              <ul class="rej"><li v-for="o in current.item.rejected" :key="o.label"><b>{{ o.label }}</b>: <InlineText :text="o.summary" /><span v-if="o.rejected_reason" class="faint"> — <InlineText :text="o.rejected_reason" /></span></li></ul>
            </div>
            <div class="block"><h3>Satisfies and leans on</h3><ItemChips :links="current.item.links" :refs="current.item.refs" /></div>
          </template>

          <template v-else>
            <h2 class="dtitle">{{ plainText(current.item.title) }}</h2>
            <MermaidFigure v-if="current.item.mermaid" :id="`rv-${current.ref}`" :source="current.item.mermaid" :title="current.item.title" />
            <SheetBody v-if="current.item.body" :text="current.item.body" />
            <div class="block"><h3>Satisfies and leans on</h3><ItemChips :links="current.item.links" :refs="current.item.refs" /></div>
          </template>

          <WrittenBy :of="pkg?.writers?.[current.ref]" />
          <LinearCard v-if="mirror" class="linear" :mirror="mirror" :area="areaKey" :sources="linearSources" :rollup="current.kind === 'requirement'" />
        </article>
        <article v-else class="panel detail empty-detail">
          <p v-if="items.length">Nothing left in this pass. <button class="btn" @click="go(items[0]!.pass, items[0]!.ref)">Go to {{ PASSES.find(p => p.key === items[0]!.pass)!.label.toLowerCase() }}</button></p>
          <p v-else-if="asked.length">Nothing to confirm in {{ area.area }}, but {{ asked.length }} question{{ asked.length === 1 ? ' waits' : 's wait' }} for your answer: <NuxtLink :to="inboxLink(asked[0]!)" class="alink" data-test="open-question">{{ plainText(asked[0]!.title) }}</NuxtLink>.</p>
          <p v-else-if="still?.mine.length">Nothing to confirm in {{ area.area }}, but {{ still.mine.length }} question{{ still.mine.length === 1 ? ' waits' : 's wait' }} for your answer: <NuxtLink :to="`/projects/${slug}/blockers`" class="alink">open blockers</NuxtLink>.</p>
          <p v-else>Nothing in {{ area.area }} waits on you.<template v-if="openText"> Still open: {{ openText }}.</template><template v-if="nextArea"> Next: <NuxtLink :to="`/projects/${slug}/areas/${nextArea.area}`" class="alink">{{ nextArea.area }}</NuxtLink>.</template></p>
          <!-- "Your call" is gone with the last item, but not what became of the answer. -->
          <p v-if="status" class="status small" :class="status.ok ? 'ok' : 'bad'" role="status">{{ status.text }}</p>
        </article>

        <aside v-if="current" class="panel call" data-test="your-call">
          <h2>Your call</h2>
          <OtherChoice v-if="current.kind === 'decision'" :of="current.item.other_choice" />
          <ItemChange :key="current.ref" :item="current.ref" />
          <button v-if="!current.change" class="btn accept wide" data-test="confirm" v-signs:confirm="{ items: readOf(area.slug, [current]) }" :disabled="!confirmable" :data-busy="busy || null" @click="confirmCurrent">Confirm {{ current.label }} <kbd>C</kbd></button>
          <ChangedNote v-if="developer && !current.change" :items="readOf(area.slug, [asShown(current)])" />
          <p v-if="confirmReason && !(current.change && developer)" class="reason small">{{ confirmReason }}</p>
          <ShortcutNote :text="shortcutNote" />
          <button class="btn wide" data-test="send-back" :disabled="!developer" @click="open('back')">Send back to the agent <kbd>B</kbd></button>
          <p v-if="mode !== 'none' && changedSince" class="reason small" role="alert" data-test="changed-since">{{ current.label }} was changed after you began to write. Read it again before you send.</p>
          <div v-if="mode === 'back'" class="form">
            <label class="small" for="sb-note">What should change? The {{ area.area }} agent reads this in its inbox and rewrites the item.</label>
            <AskAgain v-if="asking" :busy="busy" @again="answer(true)" @once="answer(false)" />
            <textarea id="sb-note" ref="noteEl" v-model="note" rows="4" data-test="send-back-note" />
            <button class="btn" :disabled="!note.trim()" :data-busy="busy || null" data-test="send-back-go" v-signs:send-back="current.ref" @click="sendBack">Send {{ current.label }} back</button>
          </div>
          <button class="btn wide" data-test="raise" :disabled="!signed" @click="open('ask')">Raise a question <kbd>Q</kbd></button>
          <div v-if="mode === 'ask'" class="form">
            <label class="small" for="q-text">Question</label>
            <AskAgain v-if="asking" :busy="busy" @again="answer(true)" @once="answer(false)" />
            <textarea id="q-text" ref="askEl" v-model="askText" rows="3" data-test="raise-text" />
            <label class="small" for="q-owner">Who answers it</label>
            <input id="q-owner" v-model="askOwner" placeholder="e.g. Nora Fields" data-test="raise-owner">
            <label class="small" for="q-keys">Keys it holds open</label>
            <input id="q-keys" v-model="askKeys" class="mono" data-test="raise-keys">
            <button class="btn" :disabled="!askText.trim()" :data-busy="busy || null" data-test="raise-go" v-signs:raise="current?.ref" @click="raise">Record the question as a draft</button>
          </div>
          <div class="checked">
            <h3>Checked for you</h3>
            <ul><li v-for="c in checks" :key="c.text" :class="c.ok ? 'ok' : 'warn'"><span aria-hidden="true">{{ c.ok ? '✓' : '!' }}</span> {{ c.text }}</li></ul>
          </div>
          <p class="faint small keys"><kbd>J</kbd> <kbd>K</kbd> next and previous</p>
          <p v-if="status" class="status small" :class="status.ok ? 'ok' : 'bad'" role="status">{{ status.text }}</p>
        </aside>
      </div>

      <LinearMirror v-if="mirror" :mirror="mirror" :area="areaKey" />

      <nav class="strip" aria-label="Areas" data-test="area-strip">
        <NuxtLink
          v-for="a in strip" :key="a.slug" :to="`/projects/${slug}/areas/${a.area}`" class="chip" :class="[stateOf(a), { here: a.area === areaKey }]"
        >
          {{ a.area }} <span class="mono">{{ a.items ? `${a.items.confirmed}/${a.items.total}` : '' }}</span><span v-if="stateOf(a) === 'done'"> ✓</span>
          <span v-if="typed(a.slug).length" class="tag open" data-test="unsent" title="You wrote something here that was not sent.">Not sent</span>
        </NuxtLink>
      </nav>

      <EditsList v-if="editsOpen" :agree="agreeToEdits" :label="labelOf" :said="saidByEdits" @close="editsOpen = false" />
      <div v-if="batchOpen" class="overlay" role="dialog" aria-modal="true" aria-labelledby="batch-h" data-test="batch" @click.self="batchOpen = false">
        <div class="panel dialog">
          <h2 id="batch-h">Confirm {{ ticked.length }} as written</h2>
          <p class="faint small">Each is word for word the spec, with no ruling and no open question on it. Untick any you want to read on its own: it stays in the list. Each confirm is still recorded against the text shown here.</p>
          <p v-if="batchSaid" class="reason small" role="alert" data-test="batch-said">{{ batchSaid }}</p>
          <ChangedNote v-else :items="readOf(area.slug, ticked)" />
          <ul class="blist">
            <li v-for="it in offered" :key="it.ref">
              <label>
                <input type="checkbox" :checked="!unticked.has(it.ref)" :data-batch-item="it.ref" @change="toggle(it.ref)">
                <span class="mono">{{ it.label }}</span>
                <span>{{ plainText(it.title) }} <span v-if="renewed.has(it.ref)" class="tag open" data-test="row-changed">Changed</span></span>
              </label>
            </li>
          </ul>
          <div class="dfoot">
            <button class="btn" @click="batchOpen = false">Cancel</button>
            <button class="btn accept" :disabled="!ticked.length" :data-busy="busy || null" data-test="batch-go" v-signs:batch="{ items: readOf(area.slug, offered) }" @click="confirmBatch">Confirm {{ ticked.length }} as written</button>
          </div>
        </div>
      </div>
    </template>
  </main>
</template>

<style scoped>
.page { margin: 0; padding: 20px 20px 64px; display: grid; gap: 14px }
.state { padding: 24px; margin: 0 }
.state.error { color: var(--gap) }
.head { display: flex; justify-content: space-between; align-items: end; gap: 12px; flex-wrap: wrap }
.head h1 { margin: 2px 0 0; font-size: 24px }
.head p { margin: 0 }
.held { padding: 10px 14px; border-style: dashed; margin: 0 }
.review { display: grid; grid-template-columns: 300px minmax(0, 1fr) 300px; gap: 12px; align-items: start }
.passes { display: grid; padding: 8px; gap: 2px; position: sticky; top: 12px; max-height: calc(100vh - 24px); overflow: auto }
.pass { display: grid; grid-template-columns: 22px 1fr auto; gap: 6px; align-items: center; text-align: left; font: 500 13px var(--body); background: transparent; border: 1px solid transparent; border-radius: 8px; padding: 7px 8px; cursor: pointer; color: var(--muted) }
.pass:hover { color: var(--ink) }
.pass.on { color: var(--ink); background: var(--panel-2); border-color: var(--line) }
.pn, .pc { font-size: 11px; color: var(--faint) }
.ilist { display: grid; gap: 4px; margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--line) }
.hint { font-size: 12px; margin: 0 4px 4px }
.batchbtn { justify-content: center }
.irow { display: grid; gap: 2px; text-align: left; background: transparent; border: 1px solid var(--line); border-radius: 8px; padding: 7px 9px; cursor: pointer; color: var(--ink); font: 13px var(--body) }
.irow:hover { border-color: var(--agent-line) }
/* As wide as its words, in a column. */
.unsent { justify-self: start }
.irow.on { border-color: var(--agent); background: var(--agent-soft) }
.il { font-size: 11px; color: var(--agent) }
.it { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; font-size: 12.5px }
.im { font-size: 11px }
.empty { font-size: 12px; padding: 6px }
.detail { padding: 16px 18px; display: grid; gap: 14px; min-height: 300px; align-content: start }
.empty-detail { place-content: center; text-align: center }
.dh { display: flex; justify-content: space-between; gap: 8px; align-items: center; flex-wrap: wrap }
.dl { color: var(--agent); font-size: 14px }
.tags { display: inline-flex; gap: 6px; align-items: center }
.dtitle { margin: 0; font-size: 19px }
.block { display: grid; gap: 4px }
.block h3 { margin: 0; font-size: 12px; font-weight: 500; color: var(--faint); text-transform: uppercase; letter-spacing: .05em; font-family: var(--mono) }
.text { margin: 0; font-size: 16px; line-height: 1.5 }
.vs { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; align-items: start }
.eff { border-left: 3px solid var(--agent); padding-left: 12px }
.intent { margin: 0; font-size: 13px; color: var(--muted) }
.ruling { background: var(--panel-2); border-radius: 8px; padding: 10px 12px }
blockquote { margin: 0; font-size: 14.5px }
.small { font-size: 12.5px; margin: 0 }
.qs, .answers, .rej { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px }
.qs li { display: flex; flex-wrap: wrap; gap: 6px; align-items: baseline }
.qtext { flex-basis: 100%; font-size: 13.5px }
.answers li { font-size: 13.5px; display: grid; grid-template-columns: max-content minmax(0, 1fr) auto; gap: 8px; align-items: baseline }
.meta { display: grid; grid-template-columns: max-content 1fr; gap: 4px 12px; margin: 0; font-size: 13.5px }
.meta dt { color: var(--faint) }
.meta dd { margin: 0 }
.linear { border-top: 1px dashed var(--line); padding-top: 10px }
.call { padding: 14px; display: grid; gap: 8px; position: sticky; top: 12px }
.call h2 { margin: 0; font-size: 15px }
.wide { justify-content: space-between; width: 100% }
kbd { font: 500 10.5px var(--mono); border: 1px solid currentColor; border-radius: 4px; padding: 0 4px; opacity: .7 }
.reason { color: var(--muted) }
.form { display: grid; gap: 5px; background: var(--panel-2); border-radius: 8px; padding: 10px }
.form textarea, .form input { font: 13px var(--body); border: 1px solid var(--line-strong); border-radius: 6px; padding: 6px 8px; background: var(--panel); color: var(--ink); width: 100% }
.form .mono { font-family: var(--mono) }
.checked { border-top: 1px solid var(--line); padding-top: 8px }
.checked h3 { margin: 0 0 6px; font-size: 12px; color: var(--faint); font-weight: 500 }
.checked ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; font-size: 12.5px }
.checked .ok span { color: var(--accept) }
.checked .warn { color: var(--open) }
.keys { margin: 0 }
.status { padding: 6px 8px; border-radius: 6px }
.status.ok { background: var(--accept-soft); color: var(--accept) }
.status.bad { background: var(--gap-soft); color: var(--gap) }
.strip { display: flex; flex-wrap: wrap; gap: 6px }
.chip { font-size: 12.5px; padding: 5px 10px; border: 1px solid var(--line); border-radius: 999px; text-decoration: none; color: var(--muted); background: var(--panel) }
.chip.here { border-color: var(--ink); color: var(--ink) }
.chip.done { color: var(--accept) }
.chip.held { border-style: dashed }
.alink { color: var(--agent); text-decoration: none }
.alink:hover { text-decoration: underline }
.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / .35); display: grid; place-items: center; z-index: 50; padding: 20px }
.dialog { width: min(820px, 100%); max-height: calc(100vh - 40px); display: grid; grid-template-rows: auto auto 1fr auto; gap: 8px; padding: 18px }
.dialog h2 { margin: 0 }
.blist { list-style: none; margin: 0; padding: 0; overflow: auto; display: grid; gap: 2px; border: 1px solid var(--line); border-radius: 8px }
.blist label { display: grid; grid-template-columns: auto max-content 1fr; gap: 10px; align-items: baseline; padding: 7px 10px; font-size: 13px; cursor: pointer }
.blist li + li { border-top: 1px solid var(--line) }
.dfoot { display: flex; justify-content: flex-end; gap: 8px }
@media (max-width: 1100px) { .review { grid-template-columns: 260px minmax(0, 1fr) } .call { grid-column: 1 / -1; position: static } }
@media (max-width: 760px) { .review { grid-template-columns: minmax(0, 1fr) } .passes { position: static; max-height: none } .vs { grid-template-columns: minmax(0, 1fr) } }
</style>
