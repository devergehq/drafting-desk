import { wordDiff } from './diff'
import type { DiffPart } from './diff'
import { SENT_BACK } from './projectView'
import type { Decision, DecisionOption, Requirement, Said, Sheet, WhatChanged } from './types'

// What changed on an item, as the panel at the top of it shows it. The store works out what it is
// compared with and why it changed (crates/store/src/since.rs); this only lays the two beside
// each other. Pure, for the unit tests.

/** Below this share of its words kept, marks between the words are harder to read than both texts. */
const KEPT = 0.5
/** Unchanged words longer than this are cut, and this many characters stay beside a change. */
const LONG = 220
const NEAR = 80
/** Above this many characters on both sides, looking for every word would hold up the page. */
const MOST = 20_000

export interface Spot {
  name: string
  /** One text with the changes marked, or the two beside each other. */
  how: 'inline' | 'beside'
  parts: DiffPart[]
}

/** What an item says now, in the form in which the store keeps what it said before. */
export function saysNow(kind: 'requirement' | 'sheet' | 'decision', i: Requirement | Sheet | Decision): Said {
  if (kind === 'requirement') {
    const r = i as Requirement
    return { kind, text: r.text, intent: r.intent ?? '' }
  }
  if (kind === 'sheet') {
    const s = i as Sheet
    return { kind, title: s.title, body: s.body, mermaid: s.mermaid }
  }
  const d = i as Decision
  return { kind: 'decision', title: d.title, context: d.context, chosen: d.chosen, rejected: d.rejected }
}

/** The lines that both begin and end with are the same, and need no comparing. */
function compare(before: string, after: string): DiffPart[] {
  const a = before.split(/(?<=\n)/)
  const b = after.split(/(?<=\n)/)
  let top = 0
  while (top < a.length && top < b.length && a[top] === b[top]) top++
  let end = 0
  while (end < a.length - top && end < b.length - top && a[a.length - 1 - end] === b[b.length - 1 - end]) end++
  const [was, now] = [a.slice(top, a.length - end).join(''), b.slice(top, b.length - end).join('')]
  const middle: DiffPart[] = was.length + now.length > MOST
    ? [{ op: 'del' as const, text: was }, { op: 'add' as const, text: now }].filter(p => p.text)
    : wordDiff(was, now)
  const out: DiffPart[] = []
  for (const p of [{ op: 'same' as const, text: a.slice(0, top).join('') }, ...middle, { op: 'same' as const, text: a.slice(a.length - end).join('') }]) {
    const last = out[out.length - 1]
    if (!p.text) continue
    if (last?.op === p.op) last.text += p.text
    else out.push({ ...p })
  }
  return out
}

/** How much of the longer text stayed. */
function kept(parts: DiffPart[]): number {
  const size = (op: DiffPart['op']) => parts.filter(p => p.op === op).reduce((n, p) => n + p.text.replace(/\s/g, '').length, 0)
  const same = size('same')
  return same / Math.max(same + size('del'), same + size('add'), 1)
}

/** Unchanged words far from any change are left out, and a `…` stands for them. */
export function shorten(parts: DiffPart[]): DiffPart[] {
  return parts.map((p, i) => {
    if (p.op !== 'same' || p.text.length <= LONG) return p
    const head = i === 0 ? '' : p.text.slice(0, NEAR)
    const tail = i === parts.length - 1 ? '' : p.text.slice(-NEAR)
    return { op: 'same', text: `${head} … ${tail}` }
  })
}

function spot(name: string, before: string, after: string): Spot[] {
  if (before === after) return []
  const parts = compare(before, after)
  // A text that is only added, or only gone, has nothing to stand beside it.
  const both = before.trim() && after.trim()
  return both && kept(parts) < KEPT ? [{ name, how: 'beside', parts }] : [{ name, how: 'inline', parts: shorten(parts) }]
}

const option = (o: DecisionOption) => [o.label, o.summary, o.rejected_reason && `Rejected because: ${o.rejected_reason}`].filter(Boolean).join('\n')

/** Each text of the item that is another one now. */
export function spots(was: Said, now: Said): Spot[] {
  if (was.kind === 'requirement' && now.kind === 'requirement')
    return [...spot('The words', was.text, now.text), ...spot('Read by intent', was.intent, now.intent)]
  if (was.kind === 'sheet' && now.kind === 'sheet')
    return [...spot('Title', was.title, now.title), ...spot('The text', was.body, now.body)]
  if (was.kind === 'decision' && now.kind === 'decision') {
    return [
      ...spot('Title', was.title, now.title),
      ...spot('Chosen', was.chosen.label, now.chosen.label),
      ...spot('What it says about it', was.chosen.summary, now.chosen.summary),
      ...spot('Rejected', was.rejected.map(option).join('\n\n'), now.rejected.map(option).join('\n\n')),
      ...spot('Context', was.context, now.context),
    ]
  }
  return []
}

/** Both drawings, if the sheet has another one now. */
export function drawings(was: Said | null, now: Said): { was: string, now: string } | null {
  if (was?.kind !== 'sheet' || now.kind !== 'sheet' || was.mermaid.trim() === now.mermaid.trim()) return null
  return { was: was.mermaid, now: now.mermaid }
}

/** "1 Jan, 10:18", from a stored UTC time. */
function when(iso: string): string {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
}

const acted = (w: WhatChanged) => w.since.kind === 'wrote' ? (w.since.words.startsWith(SENT_BACK) ? 'sent it back' : 'wrote about it') : 'confirmed it'

/** What it is compared with, as the panel's first line. */
export function sinceLine(ref: string, w: WhatChanged): string {
  const at = w.since.kind === 'never' ? '' : when(w.since.at)
  if (w.from === ref) return at ? `Changed since you ${acted(w)} on ${at}` : 'Changed since it was first written'
  const between = w.steps.filter(s => s.replaced && s.replaced !== w.from).map(s => s.replaced)
  const by = between.length ? `, by way of ${between.join(' and ')}` : ''
  return at ? `Takes the place of ${w.from}${by}. You ${acted(w)} on ${at}` : `Takes the place of ${w.from}${by}, which you had not confirmed`
}

/** The same in a few words, for a list. */
export function sinceShort(ref: string, w: WhatChanged): string {
  if (w.from !== ref) return `in place of ${w.from}`
  return w.since.kind === 'never' ? 'changed since it was first written' : `changed since you ${acted(w)}`
}

/** Why, each reason once and in order. Empty: none was recorded for any of its own changes. */
export const reasons = (w: WhatChanged): string[] => [...new Set(w.steps.map(s => s.reason.trim()).filter(Boolean))]

/** What they wrote, without the line that the page puts above it. */
export function theirWords(w: WhatChanged): string {
  if (w.since.kind !== 'wrote') return ''
  const { words } = w.since
  return (words.startsWith(SENT_BACK) ? words.slice(words.indexOf('\n\n') + 2) : words).trim()
}

/** The requirements that the panel shows as changed. */
export const named = (w: WhatChanged): string[] => w.causes.flatMap(c => 'requirement' in c ? [c.requirement] : [])
