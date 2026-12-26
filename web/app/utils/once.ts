const PRESSES = 'dd:presses'
const WEEK_MS = 7 * 24 * 60 * 60 * 1000

/**
 * One press, one record, also when nobody heard the answer. Each press that records something
 * new has a number, and the desk records a number once. A press that failed keeps its number
 * for the same words in the same place, so sending them again can never record them twice.
 */
export class Presses {
  private kept = new Map<string, { sent: string, press: string, at: number }>()

  /** `store`: typed words last over a reload, so the number they were sent with has to as well. */
  constructor(private store: Pick<Storage, 'getItem' | 'setItem'> | null = null) {}

  /** What any tab sent and heard nothing about. The desk knows a number for a week. */
  private read() {
    try {
      const all = JSON.parse(this.store?.getItem(PRESSES) ?? 'null') as [string, { sent: string, press: string, at: number }][] | null
      if (all) this.kept = new Map(all.filter(([, k]) => Date.now() - k.at < WEEK_MS))
    }
    catch { /* Nothing readable: this page's own stand. */ }
  }

  private write() {
    try { this.store?.setItem(PRESSES, JSON.stringify([...this.kept])) }
    catch { /* Full, or not allowed: they last as long as the page. */ }
  }

  /**
   * The number to send with this. `adds`: the place takes many (messages, questions), and each
   * is remembered by itself. Otherwise the last one counts there: A, then B, then A again is
   * a new answer, and must not be taken for the first A.
   */
  number(place: string, sent: string, adds: boolean): string {
    this.read()
    const key = adds ? `${place}\n${sent}` : place
    const was = this.kept.get(key)
    if (was?.sent === sent) return was.press
    // Not `randomUUID`: a browser has it only on https and localhost.
    const press = Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, '0')).join('')
    this.kept.set(key, { sent, press, at: Date.now() })
    this.write()
    return press
  }

  /** The desk has it, and the reader knows. The same words sent after this are new ones. */
  done(press: string) {
    this.read()
    for (const [key, k] of this.kept) if (k.press === press) this.kept.delete(key)
    this.write()
  }
}

/** Words the desk already had, and the number it has them under: see AskAgain.vue. */
export interface Had { words: string, press: string }

/** What to say when these were confirmed. The desk skips those that already were, as after a
 *  press whose answer was lost: `now` counts the ones it had not. */
export function confirmedText(labels: string[], now: number): string {
  const all = labels.length
  if (all === 1) return `Confirmed ${labels[0]}.`
  if (now >= all) return `Confirmed ${all} items.`
  const before = all - now
  const which = now === 0 ? 'They already were' : before === 1 ? '1 of them already was' : `${before} of them already were`
  return `All ${all} are confirmed. ${which} before this press.`
}

/** What to say when something was saved: `text`, unless the desk had it from an earlier try. */
export function saved(r: { again?: boolean }, text: string): string {
  return r.again ? 'The desk had this already, from your first try. It is recorded once.' : text
}
