import { heardDraft, readDrafts, writeDraft } from '~/utils/drafts'

const storage = () => {
  try { return window.localStorage }
  catch { return null }
}

function make() {
  const words = reactive<Record<string, string>>(readDrafts(storage(), Date.now()))
  // A second tab shows the same words, and has none left once the first has sent them.
  window.addEventListener('storage', (e) => {
    const d = heardDraft(e.key, e.newValue)
    if (!d) return
    if (d.text) words[d.key] = d.text
    else delete words[d.key]
  })
  return {
    get: (key: string): string => words[key] ?? '',
    set(key: string, text: string) {
      if (text) words[key] = text
      else delete words[key]
      writeDraft(storage(), key, text, Date.now())
    },
    /** Whether there is anything to send under this key. */
    has: (key: string): boolean => !!words[key]?.trim(),
    /** The keys that begin with this and hold words. */
    under: (start: string): string[] => Object.keys(words).filter(k => k.startsWith(start) && words[k]!.trim()).sort(),
  }
}

let shared: ReturnType<typeof make> | null = null
/** Words typed and not sent, one store for every form: see utils/drafts.ts. */
export const useDrafts = () => shared ??= make()

/** One form's words, for `v-model`. */
export function useDraft(key: () => string) {
  const drafts = useDrafts()
  return computed({ get: () => drafts.get(key()), set: (v: string) => drafts.set(key(), v) })
}
