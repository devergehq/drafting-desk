/** Whether this takes typed words. */
function takesText(e: EventTarget | null): e is HTMLElement {
  if (!(e instanceof HTMLElement)) return false
  if (e instanceof HTMLInputElement) return !['checkbox', 'radio', 'button', 'submit'].includes(e.type)
  return e instanceof HTMLTextAreaElement || e.isContentEditable
}
const gone = (e: HTMLElement) => !e.isConnected || e.matches(':disabled')
/** Keys that nobody types a word with. */
const LEAVES = /^(Escape|Tab|Arrow.+)$/

/** How long the page says why a key did nothing. */
const NOTE_MS = 5000

/**
 * The one rule for keys that act on a page (J, K, C, B, Q): a letter somebody is writing is
 * never one of them. That holds while a text box has the focus, and also when the page takes
 * the box away under their hands, for whatever reason: the keys then stay off until the reader
 * leaves the lost box, with a click, or with Escape, Tab or an arrow. While a dialog lies over
 * the page, its keys are off too.
 *
 * A key that does nothing never looks like one that worked: its action returns why, and the page
 * shows that (`note`) for a few seconds, or until a key works or the reader clicks.
 */
export function useShortcuts(keys: Record<string, (e: KeyboardEvent) => string | null>) {
  const note = ref<string | null>(null)
  let timer: ReturnType<typeof setTimeout> | undefined
  const say = (text: string | null) => {
    clearTimeout(timer)
    note.value = text
    if (text) timer = setTimeout(() => { note.value = null }, NOTE_MS)
  }

  /** The text box the reader is in, or was in when it went away. */
  let box: HTMLElement | null = null
  const into = (e: FocusEvent) => {
    if (takesText(e.target)) box = e.target
    else if (box && !gone(box)) box = null
  }
  // Left, or taken away? That shows only after the event.
  const out = () => setTimeout(() => {
    if (box && !gone(box) && document.activeElement !== box) box = null
  })
  const pressed = (e: Event) => {
    if (e.target !== box) box = null
    say(null)
  }
  const onKey = (e: KeyboardEvent) => {
    const k = e.key.toLowerCase()
    if (box && gone(box)) {
      if (LEAVES.test(e.key)) {
        box = null
        say(null)
      }
      // With no box to delete in, WebKit goes back a page.
      else if (e.key === 'Backspace') e.preventDefault()
      else if (k in keys && !e.metaKey && !e.ctrlKey && !e.altKey) say('Shortcuts are off. Press Escape to turn them on.')
      return
    }
    const t = e.target
    if (takesText(t)) {
      // Escape: they are done here, so the page may take the box away. Until they type on.
      box = e.key === 'Escape' ? null : t
      return
    }
    if (t instanceof HTMLSelectElement || e.metaKey || e.ctrlKey || e.altKey) return
    if (!(k in keys) || document.querySelector('[aria-modal="true"]')) return
    e.preventDefault()
    const why = keys[k]!(e)
    // Held down, a key repeats: what the first press did stands.
    if (!e.repeat) say(why)
  }
  onMounted(() => {
    if (takesText(document.activeElement)) box = document.activeElement
    document.addEventListener('focusin', into, true)
    document.addEventListener('focusout', out, true)
    document.addEventListener('pointerdown', pressed, true)
    window.addEventListener('keydown', onKey)
  })
  onUnmounted(() => {
    clearTimeout(timer)
    document.removeEventListener('focusin', into, true)
    document.removeEventListener('focusout', out, true)
    document.removeEventListener('pointerdown', pressed, true)
    window.removeEventListener('keydown', onKey)
  })
  return note
}
