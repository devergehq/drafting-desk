/** No answer from the desk itself. */
export class NoAnswer extends Error {
  /** `stopped`: the Millryte app answered for a desk that is not running. */
  constructor(message: string, readonly kind: 'stopped' | 'unreachable') { super(message) }
}

/**
 * How long the desk has to answer. It waits 5 seconds itself when another program writes to
 * the store. Without a limit the page could wait for ever, with its buttons off: Safari never
 * ends a request that was sent just as the desk stopped.
 */
export const LIMIT_MS = 10_000

/** Ask the desk's API. What it refuses with is the error's message, in its own words. */
export async function call<T>(path: string, init?: RequestInit, limit = LIMIT_MS): Promise<T> {
  let res: Response
  let text: string
  const over = AbortSignal.timeout(limit)
  try {
    res = await fetch(path, {
      ...init,
      signal: over,
      credentials: 'same-origin',
      headers: { 'content-type': 'application/json', ...(init?.headers ?? {}) },
    })
    text = await res.text()
  }
  catch (e) {
    // Each browser has its own words for the limit.
    if (over.aborted) throw new NoAnswer(`The desk did not answer within ${limit / 1000} seconds`, 'unreachable')
    throw new NoAnswer(`The desk did not answer: ${e instanceof Error ? e.message : String(e)}`, 'unreachable')
  }
  let body: { error?: string } | null = null
  try { body = JSON.parse(text) }
  catch { /* not from the desk's API */ }
  if (res.ok) return (body ?? {}) as T
  if (body?.error) throw new Error(body.error)
  // The app's answer for a desk that is not running is plain text that says so. The desk's
  // own 503, while the app updates, is JSON. Any other is from a proxy that found no desk.
  if (res.status === 503 && text.includes('not running')) throw new NoAnswer('Drafting Desk is not running. Start it from the Millryte menu.', 'stopped')
  const said = `${res.status} ${res.statusText}`
  if ([502, 503, 504].includes(res.status)) throw new NoAnswer(`The desk did not answer: ${said}`, 'unreachable')
  throw new Error(said)
}

/** What to say when a write failed: that it was not done, unless nobody knows. `on`: the item, where
 *  the reader may have gone on to another one. */
export function failed(not: string, e: unknown, on = ''): string {
  if (e instanceof NoAnswer && e.kind === 'unreachable') return on ? `Your answer on ${on}: ${e.message}` : e.message
  return `${not}: ${e instanceof Error ? e.message : String(e)}`
}
