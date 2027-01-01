/** An item, a question or a list that the reader is shown: what it is called on the page, and what it says, as a hash or text.
 *  `changed`: how to say that it changed, where "… was changed" would read oddly.
 *  `panel`: the page shows at the top of it what changed, all of it. */
export interface Read { id: string, label: string, hash: string, changed?: string, panel?: boolean }

/** What a press for this item is for: its words, and the notes that stand beside a decision. The
 *  server compares it with what counts now. */
export const shownHash = (i: { content_hash: string, noted_hash?: string }): string => i.noted_hash ?? i.content_hash
/** Its words alone: a hash with notes is the words, a `+`, and the notes. */
export const contentOf = (hash: string): string => hash.split('+')[0]!
/** Whether that is still what counts. The notes go with the yes to a decision, and nobody changed
 *  it by that: they count only while it `waits`. */
export const sameAsShown = (seen: string, now: string, waits = true): boolean =>
  waits ? seen === now : contentOf(seen) === contentOf(now)

/** What the desk says of an item: what it rests on, and whether it waits for a yes. */
type Known = Read & { rests?: string[], waits?: boolean }

/**
 * A press counts only for what the reader was shown, and what has not changed since (DEV-1711).
 * The page asks the desk again every few seconds, and an agent may have rewritten the item in
 * front of the reader. This remembers the words of each item from the moment it is on the screen,
 * confirmed or not, with a button or without (`v-shows`), so that the place that writes can refuse
 * the first press after a change, whatever control or key it came from. An item's words include
 * those of the requirements it rests on: a decision is agreed to for what it answers.
 */
export class Shown {
  /** What it says now, as far as the page has heard, and what it rests on. */
  private latest = new Map<string, Known>()
  /** What the reader was last shown. */
  private last = new Map<string, string>()
  private on = new Map<object, Read[]>()
  /** Changed since the reader last looked, and not told yet. `here`: in front of them. `away`:
   *  while they were somewhere else on the page. It stays when they move on and come back. */
  constructor(private state = new Map<string, 'here' | 'away'>()) {}

  /** The desk was read again. */
  know(items: Known[]) {
    for (const i of items) this.latest.set(i.id, i)
  }

  /** These, and what they rest on. */
  private whole(items: Read[]): Read[] {
    const all = new Map(items.map(i => [i.id, i]))
    for (const i of items) for (const id of this.latest.get(i.id)?.rests ?? []) {
      const r = this.latest.get(id)
      if (r && !all.has(id)) all.set(id, r)
    }
    return [...all.values()]
  }

  private same = (id: string, seen: string, now: string) => sameAsShown(seen, now, this.latest.get(id)?.waits)
  private stale = (i: Read) => !this.same(i.id, i.hash, this.latest.get(i.id)?.hash ?? i.hash)
  private shows = (id: string) => [...this.on.values()].some(items => items.some(i => i.id === id))

  /** This part of the screen shows these. */
  show(part: object, shown: Read[]) {
    const items = this.whole(shown)
    for (const i of items) {
      // A list that stays as it was opened still shows the old words.
      if (this.stale(i)) continue
      const before = this.last.get(i.id)
      if (before !== undefined && !this.same(i.id, before, i.hash) && !this.state.has(i.id)) this.state.set(i.id, this.shows(i.id) ? 'here' : 'away')
      this.last.set(i.id, i.hash)
    }
    this.on.set(part, items)
  }

  hide(part: object) {
    this.on.delete(part)
  }

  /** Those that changed since the reader last looked: a press for them does not count yet. The
   *  line that says so may be off the screen, so it takes a press to be sure they were told. */
  changed(items: Read[]): Read[] {
    return this.whole(items).filter(i => this.state.has(i.id) || this.stale(i))
  }

  /** What to tell them. */
  text(changed: Read[], then: Then): string {
    const away = changed.every(i => this.state.get(i.id) === 'away' && !this.stale(i))
    return away ? sinceText(changed, then) : changedText(changed, then)
  }

  /** The reader was told: the next press counts for what is there now. */
  told(items: Read[]) {
    for (const i of items) {
      this.state.delete(i.id)
      this.last.set(i.id, this.latest.get(i.id)?.hash ?? this.last.get(i.id) ?? i.hash)
    }
  }

  /** All that changed on it was on the screen, with the requirements `also` that it names. Then
   *  they know, if it changed while they were elsewhere. What changed in front of them still takes
   *  a press: they may have been about to press for the words before. */
  sawChange(item: Read, also: string[]) {
    const known = this.whole([item]).filter(i => i.id === item.id || also.includes(i.id))
    this.told(known.filter(i => this.state.get(i.id) === 'away' && !this.stale(i)))
  }

  /** A new look at it: nothing before this counts. */
  forget(id: string) {
    this.state.delete(id)
    this.last.delete(id)
  }
}

/** What a reader does with it after reading it again. */
export type Then = 'confirm' | 'choose' | 'answer' | 'send' | 'close' | 'tick it'

export function changedText(items: Read[], then: Then): string {
  if (items.length === 1) return `${items[0]!.changed ?? `${items[0]!.label} was changed`} while you were looking at it. Read it again, then ${then}.`
  return `${items.length} of these were changed while you were looking at them. Read them again, then ${then}.`
}
export function sinceText(items: Read[], then: Then): string {
  if (items.length === 1) return `${items[0]!.changed ?? `${items[0]!.label} was changed`} since you last looked at it. ${items[0]!.panel ? 'See all of what changed, at the top of it' : 'Read it again'}, then ${then}.`
  return `${items.length} of these were changed since you last looked at them. Read them again, then ${then}.`
}

/** How long it must have been on the screen, as for a press (SETTLE_MS). */
const LOOK_MS = 500
/** Longer than this between two looks, and nobody knows what was on the screen meanwhile: the tab
 *  was hidden, or the page stood still. */
const GAP_MS = 300
/** Shorter than a line of text: a part counts only when it is seen whole. */
const STRIP_PX = 14

/**
 * Which rows of a list were on the screen, all of each, long enough to be read (DEV-1791). What
 * was not shown cannot be ticked. A row may be taller than the screen, so each part of it counts
 * by itself, and the row when every part has. That it was read, no page can know.
 */
export class OnScreen {
  private done = new Set<string>()
  private rows = new Map<string, { height: number, last: number, since: (number | null | 'seen')[] }>()

  /** All of it was shown. `key` names the row and what it says: other words are another row. */
  has = (key: string) => this.done.has(key)

  /** At this time the row's pixels `from`…`to` are on the screen. Returns whether all of it was
   *  shown by now. */
  look(key: string, tall: number, from: number, to: number, at: number): boolean {
    if (this.done.has(key)) return true
    const height = Math.round(tall)
    if (height <= 0) return false
    const n = Math.ceil(height / STRIP_PX)
    let row = this.rows.get(key)
    // Laid out anew: what was where is no longer known.
    if (row?.height !== height) this.rows.set(key, row = { height, last: at, since: Array(n).fill(null) })
    const broken = at - row.last > GAP_MS
    row.last = at
    row.since = row.since.map((since, i) => {
      if (since === 'seen') return since
      // Half a pixel is lost to rounding.
      if ((i * height) / n < from - 1 || ((i + 1) * height) / n > to + 1) return null
      if (since === null || broken) return at
      return at - since >= LOOK_MS ? 'seen' : since
    })
    if (row.since.some(x => x !== 'seen')) return false
    this.rows.delete(key)
    this.done.add(key)
    return true
  }
}
