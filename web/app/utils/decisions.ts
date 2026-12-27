// The Decisions page as a list and a detail: which items wait on the developer and why,
// grouped by that reason, and each item's history. Pure, so the unit tests can hold it.

import { asksEdit, asksHere, asksOut, changeOn } from './changes'
import { canConfirm, isWaiting, needsYou } from './desk'
import { plainText } from './markdown'
import { shortDate, sheetSection } from './review'
import { shownHash } from './shown'
import { liveSuccessor, NOT_WHY } from './trail'
import type { Decision, Desk, Package, Point, ReconfirmCause, Sheet } from './types'

export type Tab = 'needs' | 'confirmed' | 'superseded' | 'all'
export const TABS: { key: Tab, label: string }[] = [
  { key: 'needs', label: 'Needs you' },
  { key: 'confirmed', label: 'Confirmed' },
  { key: 'superseded', label: 'Superseded' },
  { key: 'all', label: 'All' },
]

/** A decision, or a sheet drawn for no page (those live on Decisions too). */
export type Listed = { kind: 'decision', item: Decision } | { kind: 'sheet', item: Sheet }

export interface DecisionRow { ref: string, title: string, sub: string, tone: 'open' | 'ok' | 'muted', waiting: boolean, listed: Listed }
export interface DecisionGroup { key: string, title: string, tone: 'open' | 'muted', rows: DecisionRow[] }

/** Everything the Decisions page lists, in number order: decisions, then its sheets. */
export function listedItems(p: Package): Listed[] {
  return [
    ...p.decisions.map(item => ({ kind: 'decision' as const, item })),
    ...p.sheets.filter(s => sheetSection(s.section) === 'decisions').map(item => ({ kind: 'sheet' as const, item })),
  ]
}

const inTab = (t: Tab, l: Listed) =>
  t === 'all' || (t === 'needs' ? needsYou(l.item) : t === 'confirmed' ? l.item.status === 'confirmed' : !isWaiting(l.item.status) && l.item.status !== 'confirmed')

export function tabCounts(p: Package): Record<Tab, number> {
  const all = listedItems(p)
  return { needs: all.filter(l => inTab('needs', l)).length, confirmed: all.filter(l => inTab('confirmed', l)).length, superseded: all.filter(l => inTab('superseded', l)).length, all: all.length }
}

/** The open point a decision settles, if any: directly, or as the write-up that replaced
 *  the one that did (a rewrite after "That's not why" supersedes it). */
export function settles(d: Desk | null, ref: string, p?: Package): Point | undefined {
  return d?.points.find(q => q.resolved_by === ref || (!!p && !!q.resolved_by && liveSuccessor(p, q.resolved_by)?.ref === ref))
}

const times = (n: number) => n === 1 ? '' : n === 2 ? ' twice' : ` ${n} times`

/** One short line on why an item is back, for its list row. */
export function shortCause(changed: ReconfirmCause[]): string {
  const [c, ...rest] = changed
  if (!c) return 'changed since you confirmed'
  const more = rest.length ? ` +${rest.length} more` : ''
  switch (c.kind) {
    case 'amended': return `${c.requirement} changed${times(c.steps.length)} since you confirmed${more}`
    case 'linked': return `now also answers ${c.requirement} (linked ${shortDate(c.at)})${more}`
    case 'revised': return `redrawn${c.at ? ` ${shortDate(c.at)}` : ''} since you confirmed${more}`
    case 'unknown': return `changed since you confirmed${more}`
  }
}

/** "today", or "29 Nov". */
function day(iso: string, now: Date): string {
  const d = new Date(iso)
  return d.toDateString() === now.toDateString() ? 'today' : shortDate(iso)
}

function row(l: Listed, sub: string, tone: DecisionRow['tone']): DecisionRow {
  const title = l.kind === 'decision' ? l.item.title : `${l.item.title} (sheet)`
  return { ref: l.item.ref, title, sub, tone, waiting: needsYou(l.item), listed: l }
}

/** The question whose answer a decision was written from. One that chooses another option was not. */
function writtenFrom(l: Listed, d: Desk | null, p?: Package): Point | undefined {
  return l.kind === 'decision' && !l.item.other_choice?.length ? settles(d, l.item.ref, p) : undefined
}

/** What a row says under its title when nothing waits on it. */
function standing(l: Listed): string {
  const x = l.item
  if (x.status === 'confirmed') return x.confirmed_at ? `confirmed ${shortDate(x.confirmed_at)}` : 'confirmed'
  if (x.status === 'superseded') return `superseded by ${x.superseded_by ?? 'a later one'}`
  if (x.status === 'withdrawn') return `withdrawn: ${x.withdrawn_reason ?? ''}`
  return ''
}

/**
 * The list for one tab. Needs you is grouped by why each item waits: back because something
 * changed, written up from the developer's choices (one group per day they chose), and
 * proposed by the agent on its own. Other tabs are one group in number order.
 */
export function decisionGroups(p: Package, d: Desk | null, tab: Tab, now = new Date()): DecisionGroup[] {
  const items = listedItems(p).filter(l => inTab(tab, l))
  if (tab !== 'needs') {
    const title = TABS.find(t => t.key === tab)!.label
    return items.length ? [{ key: tab, title, tone: 'muted', rows: items.map(l => tab === 'all' && needsYou(l.item) ? needsRow(l, d, now, p) : row(l, standing(l), l.item.status === 'confirmed' ? 'ok' : 'muted')) }] : []
  }
  const out: DecisionGroup[] = []
  // One question at a time: whether it goes comes before whether its new words are right.
  const asked = items.filter(l => asksOut(l.item))
  if (asked.length) out.push({ key: 'withdraw', title: 'The agent asks to withdraw', tone: 'open', rows: asked.map(l => needsRow(l, d, now, p)) })
  const edited = items.filter(l => asksEdit(l.item))
  if (edited.length) out.push({ key: 'edit', title: 'The agent wants to change', tone: 'open', rows: edited.map(l => needsRow(l, d, now, p)) })
  const back = items.filter(l => l.item.status === 'needs_reconfirm' && !asksHere(l.item))
  const proposed = items.filter(l => l.item.status === 'proposed')
  const chosen = new Map<string, DecisionRow[]>()
  const agent: DecisionRow[] = []
  for (const l of proposed) {
    const q = writtenFrom(l, d, p)
    if (q?.answer) {
      const k = day(q.answer.at, now)
      chosen.set(k, [...(chosen.get(k) ?? []), needsRow(l, d, now, p)])
    }
    else agent.push(needsRow(l, d, now, p))
  }
  if (back.length) out.push({ key: 'back', title: 'Back because something changed', tone: 'open', rows: back.map(l => needsRow(l, d, now, p)) })
  for (const [k, rows] of chosen) out.push({ key: `chosen-${k}`, title: k === 'today' ? 'Written up from today\'s choices' : `Written up from your ${k} choices`, tone: 'muted', rows })
  if (agent.length) out.push({ key: 'agent', title: 'Proposed by the agent', tone: 'muted', rows: agent })
  return out
}

function needsRow(l: Listed, d: Desk | null, now: Date, p?: Package): DecisionRow {
  if (asksOut(l.item)) return row(l, 'confirmed, and the agent asks to withdraw it', 'open')
  if (asksEdit(l.item)) return row(l, 'confirmed, and the agent wants to change it', 'open')
  if (l.item.replaces) return row(l, `would replace ${l.item.replaces.ref}, which you confirmed`, 'open')
  if (l.item.status === 'needs_reconfirm') return row(l, shortCause(l.item.changed), 'open')
  const q = writtenFrom(l, d, p)
  if (q?.answer) return row(l, `your choice on ${q.label} · ${day(q.answer.at, now)}`, 'muted')
  const at = l.kind === 'decision' ? l.item.created_at : null
  return row(l, at ? `agent wrote it up · ${day(at, now)}` : 'the agent proposed it', 'muted')
}

/** `when` overrides the date shown, e.g. "27 and 29 Nov" for two amendments. */
export interface HistoryEvent { tone: 'ink' | 'agent' | 'ok' | 'open' | 'muted', title: string, detail: string, at: string | null, when?: string }

/** What happened to a decision, oldest first: the choice, the write-up, the confirm, what changed. */
export function decisionHistory(l: Listed, p: Package, d: Desk | null): HistoryEvent[] {
  const out: HistoryEvent[] = []
  const x = l.item
  if (l.kind === 'decision') {
    const q = settles(d, x.ref, p)
    if (q?.answer) out.push({ tone: 'ink', title: `Your choice: ${q.answer.option}`, detail: `on point ${q.label}`, at: q.answer.at })
    const replaced = l.item.replaces ? null : l.item.supersedes
    out.push({ tone: 'agent', title: 'Agent\'s write-up', detail: l.item.replaces ? `to replace ${l.item.replaces.ref}` : replaced ? `replacing ${replaced}` : '', at: l.item.created_at })
  }
  for (const m of d?.messages ?? []) {
    if (m.author === 'developer' && m.intent === NOT_WHY && m.ref === x.ref) out.push({ tone: 'ink', title: 'You sent it back: that\'s not why', detail: `"${m.body}"`, at: m.created_at })
  }
  if (x.last_confirmed_at) out.push({ tone: 'ok', title: 'You confirmed', detail: '', at: x.last_confirmed_at })
  for (const c of x.changed) {
    if (c.kind === 'amended') {
      const dates = [...new Set(c.steps.map(s => shortDate(s.at)))]
      out.push({ tone: 'open', title: `${c.requirement} amended${times(c.steps.length)}`, detail: 'sent back to you', at: c.at, when: dates.join(' and ') })
    }
    else if (c.kind === 'linked') out.push({ tone: 'open', title: `Linked to ${c.requirement}`, detail: 'sent back to you', at: c.at })
    else if (c.kind === 'revised') out.push({ tone: 'open', title: `The agent revised it (r${c.revision})`, detail: 'sent back to you', at: c.at })
  }
  if (x.superseded_by) {
    const by = p.decisions.find(y => y.ref === x.superseded_by)
    out.push({ tone: 'muted', title: `Superseded by ${x.superseded_by}`, detail: plainText(by?.title), at: by?.created_at ?? null })
  }
  if (x.withdrawn_reason) out.push({ tone: 'muted', title: 'Withdrawn', detail: x.withdrawn_reason, at: null })
  return out
    .map((e, i) => ({ e, i }))
    .sort((a, b) => (a.e.at && b.e.at ? a.e.at.localeCompare(b.e.at) : 0) || a.i - b.i)
    .map(({ e }) => ({ ...e, detail: [e.when ?? (e.at ? shortDate(e.at) : ''), e.detail].filter(Boolean).join(' · ') }))
}

/**
 * What the detail's Confirm does. An item that waits on requirements still to confirm
 * confirms them first, in the same request: "Confirm R-11, then D-13". Each carries the
 * hash on screen, so anything the agent changed meanwhile is refused, not confirmed unseen.
 */
export function confirmPlan(p: Package, l: Listed): { label: string, items: { ref: string, hash: string }[] } | null {
  // A change to something confirmed is answered by itself: see ItemChange.vue.
  if (!isWaiting(l.item.status) || changeOn(p, l.item.ref)) return null
  const { waitingOn } = canConfirm(p, l.item)
  const reqs = waitingOn.map(r => p.requirements.find(x => x.ref === r)!).filter(r => isWaiting(r.status))
  if (reqs.length !== waitingOn.length) return null
  const items = [...reqs.map(r => ({ ref: r.ref, hash: r.content_hash })), { ref: l.item.ref, hash: shownHash(l.item) }]
  const label = reqs.length ? `Confirm ${reqs.map(r => r.ref).join(', ')}, then ${l.item.ref}` : `Confirm ${l.item.ref}`
  return { label, items }
}

/** The ref after `ref` in the flat list (J), or before it (K). Stays put at the ends. */
export function stepRef(refs: string[], ref: string | null, by: 1 | -1): string | null {
  if (!refs.length) return null
  const i = ref ? refs.indexOf(ref) : -1
  if (i < 0) return refs[0]!
  return refs[Math.min(refs.length - 1, Math.max(0, i + by))]!
}
