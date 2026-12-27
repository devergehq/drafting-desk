// Closing a session out (0.6.0): what is still unfinished, the words on the Close button,
// the agent's suggestion, the closed banner's line, and the home page's search. Closing is
// the developer's; the agent can only suggest it. Pure, so the unit tests can hold it.

import { asksYou } from './board'
import { reviewItems, shortDate } from './review'
import type { Closed, Desk, Message, Outcome, Package, SectionKey, SessionSummary } from './types'

export const SUGGEST_CLOSE = 'suggest_close'

export interface Unfinished {
  ref: string
  /** What it says, as the desk has it. */
  hash: string
  text: string
  why: 'unconfirmed' | 'needs reconfirm' | 'to be withdrawn' | 'to be changed' | 'open point' | 'gap'
  /** The page it lives on, for its link. */
  section: SectionKey
  /** An open point opens in Conversation rather than on a page. */
  point: boolean
}

/** What is still unfinished: unconfirmed items, items to reconfirm, unanswered points, gaps. */
export function unfinished(d: Desk, p: Package): Unfinished[] {
  // Closing is not a yes to a decision: only its words count here, not the notes beside it.
  const words = new Map(p.decisions.map(x => [x.ref, x.content_hash]))
  const waiting: Unfinished[] = reviewItems(p).map(i => ({
    ref: i.ref, hash: words.get(i.ref) ?? i.hash, text: i.text, section: i.section, point: false,
    why: i.change?.edit ? 'to be changed' as const : i.change && !i.change.by ? 'to be withdrawn' as const : i.status === 'needs_reconfirm' ? 'needs reconfirm' as const : 'unconfirmed' as const,
  }))
  const points: Unfinished[] = d.points.filter(asksYou)
    .map(q => ({ ref: q.ref, hash: q.content_hash, text: `${q.label}: ${q.title}`, why: 'open point' as const, section: q.section, point: true }))
  const gaps: Unfinished[] = p.coverage.gaps.map((ref) => {
    const r = p.requirements.find(x => x.ref === ref)
    return { ref, hash: r?.content_hash ?? '', text: r?.text ?? ref, why: 'gap' as const, section: 'requirements' as const, point: false }
  })
  return [...waiting, ...points, ...gaps]
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`

/** "Close as Shipped", or with what is left: "Close with 2 unconfirmed, 1 open point". */
export function closeLabel(items: Unfinished[], outcome: Outcome): string {
  if (!items.length) return `Close as ${outcomeWord(outcome)}`
  const unconfirmed = items.filter(i => i.why === 'unconfirmed' || i.why === 'needs reconfirm').length
  const asked = items.filter(i => i.why === 'to be withdrawn').length
  const edited = items.filter(i => i.why === 'to be changed').length
  const points = items.filter(i => i.why === 'open point').length
  const gaps = items.filter(i => i.why === 'gap').length
  const parts = [
    unconfirmed ? `${unconfirmed} unconfirmed` : '',
    asked ? `${asked} to be withdrawn` : '',
    edited ? `${edited} to be changed` : '',
    points ? plural(points, 'open point') : '',
    gaps ? plural(gaps, 'gap') : '',
  ].filter(Boolean)
  return `Close with ${parts.join(', ')}`
}

export function outcomeWord(o: Outcome): string {
  return o === 'shipped' ? 'Shipped' : 'Dropped'
}

/** "Closed · Shipped · 29 Nov · PR #18 merged". */
export function closedLine(c: Closed): string {
  return ['Closed', outcomeWord(c.outcome), shortDate(c.at), c.note].filter(Boolean).join(' · ')
}

/**
 * The agent's latest suggestion to close, while it still stands: the session is open and
 * nobody has closed or reopened it since the agent suggested it.
 */
export function suggestion(d: Desk, closed: Closed | null): { outcome: Outcome, reason: string, message: Message } | null {
  if (closed) return null
  const m = [...d.messages].reverse().find(x => x.author === 'agent' && x.intent === SUGGEST_CLOSE)
  if (!m || (m.option !== 'shipped' && m.option !== 'dropped')) return null
  const last = d.closes.at(-1)
  if (last && last.at >= m.created_at) return null
  return { outcome: m.option, reason: m.body, message: m }
}

/** Whether a session matches the home page's search: title, ticket, slug or close note. */
export function matches(s: SessionSummary, q: string): boolean {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return true
  const hay = [s.title, s.source_ref ?? '', s.slug, s.closed?.note ?? ''].join(' ').toLowerCase()
  return words.every(w => hay.includes(w))
}

/** The home page's two tabs, each filtered by the search. Closed: most recently closed first. */
export function homeTabs(all: SessionSummary[], q: string): { active: SessionSummary[], closed: SessionSummary[] } {
  const hits = all.filter(s => matches(s, q))
  return {
    active: hits.filter(s => !s.closed),
    closed: hits.filter(s => s.closed).sort((a, b) => b.closed!.at.localeCompare(a.closed!.at)),
  }
}
