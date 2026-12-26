import type { Read } from '~/utils/shown'

/** How long something must have been on the screen before a press can act on it. */
export const SETTLE_MS = 500
/** A key or a mouse button going down, until it is let go. */
export interface Press { since: number, seen: number, used: boolean, refused?: boolean, at?: [number, number], second?: boolean, acted?: boolean }

/** The keys that confirm: C on the page, Enter and Space on a button. */
const KEYS = ['c', 'enter', ' ']
/** A key held down repeats within two seconds, at the slowest setting. One not heard from for
 *  longer was let go, and the page was not told. */
const SILENT_MS = 2500
/** Two clicks this close, in one place, are a double click, whatever the browser counts. */
const DOUBLE_MS = 500
const DOUBLE_PX = 10

/**
 * Which press an event belongs to. A key held down sends its event again and again, and not every
 * browser says each time that it is a repeat, so this goes by the release: until then it is one
 * press. A release goes unheard when the window loses the focus, and on a Mac for a key pressed
 * together with Cmd; neither leaves a key down here.
 *
 * A click with no press before it comes from assistive technology, such as VoiceOver, which
 * presses a button without a key or a mouse. It counts as a press of its own, begun just then:
 * refused, it would leave its user with no way to confirm.
 */
function listen() {
  const down = new Map<string, Press>()
  let mouse: Press | null = null
  // Space clicks its button when it is let go.
  let released: Press | null = null
  const fresh = (at: number): Press => ({ since: at, seen: at, used: false })
  /** The keys down at that time: counted from when their events were sent, not from when a busy
   *  page got round to them. */
  const held = (at: number) => {
    for (const [k, p] of down) if (at - p.seen > SILENT_MS) down.delete(k)
    return [...down.values()]
  }

  const onDown = (e: KeyboardEvent) => {
    const k = e.key.toLowerCase()
    if (!KEYS.includes(k)) return
    held(e.timeStamp)
    const p = down.get(k)
    if (p) p.seen = e.timeStamp
    else down.set(k, fresh(e.timeStamp))
  }
  const onUp = (e: KeyboardEvent) => {
    const k = e.key.toLowerCase()
    if (k === 'meta') return down.clear()
    released = down.get(k) ?? null
    down.delete(k)
    setTimeout(() => { released = null })
  }
  let last: Press | null = null
  const onPointer = (e: PointerEvent) => {
    const at: [number, number] = [e.clientX, e.clientY]
    const before = last?.at && Math.hypot(at[0] - last.at[0], at[1] - last.at[1]) <= DOUBLE_PX ? last : null
    const gap = before ? e.timeStamp - before.since : Infinity
    // `acted`: the click just before it, in the same place, did what the reader wanted.
    mouse = last = { ...fresh(e.timeStamp), at, second: gap < DOUBLE_MS, acted: gap < SILENT_MS && (before!.used || before!.acted) }
  }
  // Its click comes right after; a later one is not from this press.
  const onPointerUp = () => {
    const p = mouse
    setTimeout(() => { if (mouse === p) mouse = null }, 100)
  }
  const clear = () => down.clear()
  window.addEventListener('keydown', onDown, true)
  window.addEventListener('keyup', onUp, true)
  window.addEventListener('pointerdown', onPointer, true)
  window.addEventListener('pointerup', onPointerUp, true)
  window.addEventListener('pointercancel', onPointerUp, true)
  window.addEventListener('blur', clear)
  document.addEventListener('visibilitychange', clear)

  /** The press this key event or click comes from. */
  const of = (e: Event): Press => {
    if (e instanceof KeyboardEvent) return down.get(e.key.toLowerCase()) ?? fresh(e.timeStamp)
    if (e instanceof MouseEvent && e.detail > 0) return mouse ?? fresh(e.timeStamp)
    return down.get('enter') ?? released ?? fresh(e.timeStamp)
  }
  return {
    of,
    /** Whether the reader already got what this press was for: it is the rest of one that acted. */
    spent(e: Event) {
      const press = of(e)
      // The rest of a double click, and not a new click a moment later: that one is told.
      return press.used || (!!press.acted && (!!press.second || (e instanceof MouseEvent && e.detail > 1)))
    },
    /** This press came while the page was busy. It stays refused until it is let go, so that a key
     *  held down does not act as soon as the page is ready, after it was said that it did not. */
    refuse(e: Event): true {
      return of(e).refused = true
    },
    /** Whether this press may act on something that came on to the screen at `appeared`. One that
     *  may is used up. Not one that began before it had been there for half a second, nor the second
     *  half of a double click, nor any while a key that has acted is still down. */
    takes(e: Event, appeared: number): boolean {
      const press = of(e)
      if (press.used || press.refused || press.since - appeared < SETTLE_MS || press.second || (e instanceof MouseEvent && e.detail > 1)) return false
      if (held(e.timeStamp).some(p => p.used)) return false
      press.used = true
      granted = true
      tell(null)
      setTimeout(() => { granted = false })
      return true
    },
  }
}

// One for the whole page: a key that has acted on one button acts on no other.
let shared: ReturnType<typeof listen> | null = null
export const usePresses = () => shared ??= listen()

let granted = false
/** Every call that signs something, or that cannot be taken back, asks this first: it goes out
 *  only from a press that `takes` let through, and one press sends one. So a button that was
 *  given no `v-signs` does nothing at all, and is found the first time anybody tries it. */
export function spendPress() {
  if (!granted) {
    const e = new Error('Nothing was saved. This button has a fault: it does not check its press (v-signs).')
    console.error(e)
    throw e
  }
  granted = false
}

/** What a control signs: in words, or the items with what they say, which are followed for changes. */
type Signs = string | number | null | undefined | { on?: string, items: Read[] }

const signing = new WeakMap<Element, { what: string, appeared: number, timer?: ReturnType<typeof setTimeout> }>()
/** `v-signs:name="what"`, on every button that signs, confirms, answers, sends, closes or drops.
 *  `what` names what the press would act on, as shown; when that changes it is a new button. For
 *  its first half second, and while the page is busy with the last action (`:data-busy`), it says
 *  it is not ready yet, and keeps the focus. Never `:disabled` for that: the browser then drops
 *  the press, and nobody tells the reader. */
export const signs = {
  beforeUnmount(el: HTMLElement) {
    useShown().hide(el)
    over(el)
  },
  // Known before it is in the page, so that no press can come in between.
  created(el: HTMLElement, b: { arg?: string, value: Signs }) {
    el.dataset.signs = b.arg ?? ''
    signsNow(el, b.value)
  },
  mounted(el: HTMLElement) {
    appear(el, signing.get(el)!.what)
  },
  updated(el: HTMLElement, b: { value: Signs }) {
    signsNow(el, b.value)
  },
}
function signsNow(el: HTMLElement, value: Signs) {
  const items = typeof value === 'object' && value ? value.items : []
  useShown().show(el, items)
  const what = typeof value === 'object' && value ? JSON.stringify([value.on ?? '', items]) : String(value)
  if (signing.get(el)?.what !== what) appear(el, what)
  else ready(el)
}
function ready(el: HTMLElement) {
  const off = 'busy' in el.dataset || performance.now() - signing.get(el)!.appeared < SETTLE_MS
  // Only when it changes: a screen reader may say it again each time.
  if (off !== el.hasAttribute('aria-disabled')) {
    if (off) el.setAttribute('aria-disabled', 'true')
    else el.removeAttribute('aria-disabled')
  }
  if (!('busy' in el.dataset)) over(el)
}
function appear(el: HTMLElement, what: string) {
  clearTimeout(signing.get(el)?.timer)
  signing.set(el, { what, appeared: performance.now(), timer: setTimeout(() => ready(el), SETTLE_MS + 20) })
  ready(el)
}
/** Why the last press did nothing, for a few seconds: a button never ignores one in silence. */
export const refusedPress = ref<string | null>(null)
let telling: ReturnType<typeof setTimeout> | undefined
/** The busy button that was pressed. Once it is ready the line about it goes, but not before it can be read. */
let waitedFor: Element | null = null
const READABLE_MS = 2000
function over(el: Element) {
  if (waitedFor !== el) return
  waitedFor = null
  clearTimeout(telling)
  telling = setTimeout(() => { refusedPress.value = null }, READABLE_MS - Math.min(READABLE_MS, performance.now() - told))
}
let told = 0
function tell(text: string | null) {
  clearTimeout(telling)
  refusedPress.value = text
  told = performance.now()
  if (!text) waitedFor = null
  if (text) telling = setTimeout(() => { refusedPress.value = null }, 5000)
}

/** Before any other listener: a press that does not count reaches neither the button nor its form. */
export function guardPresses() {
  const presses = usePresses()
  window.addEventListener('click', (e) => {
    const el = e.target instanceof Element ? e.target.closest('[data-signs]') : null
    const it = el && signing.get(el)
    if (!it) return
    const busy = 'busy' in (el as HTMLElement).dataset && presses.refuse(e)
    if (!busy && presses.takes(e, it.appeared)) return
    if (!presses.spent(e)) {
      waitedFor = busy ? el : null
      // Never to press again: what is under the button by then may be something nobody has read.
      // Nor that nothing was saved: the press before this one may just have been.
      tell(busy ? 'That press did nothing, because the page is still busy with the last action.' : 'That press did nothing, because the page had just changed. Read what it shows now.')
    }
    e.preventDefault()
    e.stopImmediatePropagation()
  }, true)
}
