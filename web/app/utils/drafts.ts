// Words that were typed and not sent. They are kept in the browser, so they are still there on
// another item, on another page, after a reload and in another tab. No Vue here, so the unit
// tests can hold it.

export type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem' | 'key' | 'length'>

const PREFIX = 'dd:draft:'
/** Words nobody came back to for this long are let go. */
export const KEEP_MS = 90 * 24 * 60 * 60 * 1000

/** What the browser kept, by key. A browser that keeps nothing just has none. */
export function readDrafts(store: Store | null, now: number): Record<string, string> {
  const out: Record<string, string> = {}
  try {
    const keys = Array.from({ length: store?.length ?? 0 }, (_, i) => store!.key(i)!).filter(k => k.startsWith(PREFIX))
    for (const k of keys) {
      const d = parse(store!.getItem(k))
      if (!d || now - d.at > KEEP_MS) store!.removeItem(k)
      else out[k.slice(PREFIX.length)] = d.text
    }
  }
  catch { /* No storage: the words last as long as the page. */ }
  return out
}

export function writeDraft(store: Store | null, key: string, text: string, now: number) {
  try {
    if (text) store?.setItem(PREFIX + key, JSON.stringify({ text, at: now }))
    else store?.removeItem(PREFIX + key)
  }
  catch { /* Full, or not allowed: the words last as long as the page. */ }
}

/** Another tab wrote or sent words: which, and what they are now. Null when it is about something else. */
export function heardDraft(key: string | null, value: string | null): { key: string, text: string } | null {
  if (!key?.startsWith(PREFIX)) return null
  return { key: key.slice(PREFIX.length), text: parse(value)?.text ?? '' }
}

function parse(value: string | null): { text: string, at: number } | null {
  try {
    const d = JSON.parse(value ?? 'null')
    return typeof d?.text === 'string' && typeof d?.at === 'number' ? d : null
  }
  catch { return null }
}
