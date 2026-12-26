import { LIMIT_MS } from '~/utils/call'
import { UseReporter } from '~/utils/use'

/** Every place on the page that may hold text nobody has sent yet. */
const sources = shallowReactive(new Set<() => boolean>())

/** Say when this component holds text that has not been sent. */
export function useUnsent(holds: () => boolean) {
  onMounted(() => sources.add(holds))
  onUnmounted(() => sources.delete(holds))
}

/** Report typing and clicking on any page. Once, from the app shell. */
export function usePageUse() {
  const unsent = computed(() => [...sources].some(holds => holds()))
  const reporter = new UseReporter((unsent) => {
    // Kept alive past the page, for the report made as it closes. A lost one does no harm.
    fetch('/use', { method: 'POST', keepalive: true, signal: AbortSignal.timeout(LIMIT_MS), headers: { 'content-type': 'application/json' }, body: JSON.stringify({ unsent }) }).catch(() => {})
  })
  // Only a person's own events count. Read in a moment: a key is heard before its letter
  // is in the field.
  const used = (e: Event) => { if (e.isTrusted) setTimeout(() => reporter.used(unsent.value)) }
  watch(unsent, (now, before) => { if (before && !now) reporter.cleared() })
  const gone = () => { if (unsent.value) reporter.cleared() }
  const EVENTS = ['keydown', 'input', 'click'] as const
  onMounted(() => {
    for (const e of EVENTS) document.addEventListener(e, used, true)
    window.addEventListener('pagehide', gone)
  })
  onUnmounted(() => {
    for (const e of EVENTS) document.removeEventListener(e, used, true)
    window.removeEventListener('pagehide', gone)
  })
}
