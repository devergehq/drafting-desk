// A scrollable thread that the 3 s poll must not move.
//
// It follows new messages only when the reader was already at the bottom (within
// STICK_PX) or sent the message themselves. Otherwise it keeps their exact position and
// counts what arrived, for an "N new ↓" pill. A poll that changes nothing does not touch
// the scroll at all: the watch is on the thread's ids as a string, which only changes
// when a message is added or removed.
import type { Ref } from 'vue'

export const STICK_PX = 40

export interface ThreadItem { id: number, author: string }

export function useStickyScroll(el: Ref<HTMLElement | null>, items: () => ThreadItem[], opts: { scope?: () => unknown, startAtBottom?: boolean } = {}) {
  const unseen = ref(0)
  const atBottom = ref(true)

  function measure(): boolean {
    const e = el.value
    if (!e) return true
    return e.scrollHeight - e.scrollTop - e.clientHeight <= STICK_PX
  }
  function onScroll() {
    atBottom.value = measure()
    if (atBottom.value) unseen.value = 0
  }
  function toBottom() {
    nextTick(() => {
      const e = el.value
      if (!e) return
      e.scrollTop = e.scrollHeight
      atBottom.value = true
      unseen.value = 0
    })
  }

  let seen = new Set(items().map(i => i.id))
  const signature = computed(() => items().map(i => i.id).join(','))
  watch(signature, () => {
    const now = items()
    const added = now.filter(i => !seen.has(i.id))
    seen = new Set(now.map(i => i.id))
    if (!added.length) return
    // Measured before the new messages render, so it is where the reader was.
    const wasAtBottom = measure()
    if (wasAtBottom || added.some(i => i.author === 'developer')) toBottom()
    else unseen.value += added.length
  }, { flush: 'pre' })

  if (opts.scope) {
    // Another thread entirely: open it where a fresh one opens.
    watch(opts.scope, () => {
      seen = new Set(items().map(i => i.id))
      unseen.value = 0
      if (opts.startAtBottom ?? true) toBottom()
      else nextTick(() => { atBottom.value = measure() })
    })
  }

  // A lower thread, under a message above the page or a longer text in the box, hides its last
  // lines, and no scroll says so: who was at the bottom stays there.
  const resized = import.meta.client ? new ResizeObserver(() => { if (el.value && atBottom.value) el.value.scrollTop = el.value.scrollHeight }) : null
  onMounted(() => {
    el.value?.addEventListener('scroll', onScroll, { passive: true })
    if (el.value) resized?.observe(el.value)
    if (opts.startAtBottom ?? true) toBottom()
    else atBottom.value = measure()
  })
  onUnmounted(() => {
    el.value?.removeEventListener('scroll', onScroll)
    resized?.disconnect()
  })

  return { unseen, atBottom, jump: toBottom }
}
