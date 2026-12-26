// The Linear mirror (0.9.0): an area's links to tickets, grouped by what the link says, with
// the state each ticket had when it was last read. Pure, so the unit tests can hold it.

import type { LinearLink, LinearMirror, LinearRole } from './types'

/** Every role, what needs doing first. */
export const LINEAR_ROLES: { role: LinearRole, label: string, hint: string }[] = [
  { role: 'needs-ticket', label: 'Needs a ticket', hint: 'Designed, and no ticket covers it.' },
  { role: 'conflicts-with', label: 'Conflicts with', hint: 'A ticket or PR does it differently. Work in progress first.' },
  { role: 'blocked-by', label: 'Blocked by', hint: "Can't ship until this lands." },
  { role: 'implemented-by', label: 'Implemented by', hint: 'The ticket builds it.' },
  { role: 'answers-question', label: 'Answers a question', hint: 'The design takes a position on it.' },
  { role: 'records-decision', label: 'Records a decision', hint: 'The design follows it.' },
  { role: 'supersedes-option', label: 'Replaces an option', hint: 'The design replaces an option it listed.' },
]

export interface LinearGroup { role: LinearRole, label: string, hint: string, links: LinearLink[] }

/** The links by role, empty roles left out. Conflicts put tickets in progress first. */
export function linearGroups(links: LinearLink[]): LinearGroup[] {
  const started = (l: LinearLink) => (l.ticket?.state_type === 'started' ? 0 : 1)
  return LINEAR_ROLES
    .map((r) => {
      const mine = links.filter(l => l.role === r.role)
      return { ...r, links: r.role === 'conflicts-with' ? [...mine].sort((a, b) => started(a) - started(b)) : mine }
    })
    .filter(g => g.links.length)
}

/** An item whose links a card shows: the item itself, or one that answers the requirement. */
export interface LinearSource { ref: string, label: string, title: string }
/** One line on a card: what is linked, and what each item's agent noted about it. */
export interface LinearRow { link: LinearLink, notes: { via: LinearSource[], note: string, blocks: string | null }[] }
export interface LinearRowGroup { role: LinearRole, label: string, rows: LinearRow[] }

/**
 * The links of these live items by role, gaps first, each ticket once per role however many
 * items link it. A link with no ticket is its own line, unless two items say the same thing.
 * Links recorded on an item since superseded count for what replaced it.
 */
export function linearRows(links: LinearLink[], sources: LinearSource[]): LinearRowGroup[] {
  const bySource = new Map(sources.map(s => [s.ref, s]))
  return linearGroups(links.filter(l => l.current && bySource.has(l.current))).map((g) => {
    const rows = new Map<string, LinearRow>()
    for (const link of g.links) {
      const via = bySource.get(link.current!)!
      const key = link.linear ?? `none:${link.note}:${link.blocks ?? ''}`
      const row = rows.get(key) ?? { link, notes: [] }
      rows.set(key, row)
      const same = row.notes.find(n => n.note === link.note && n.blocks === link.blocks)
      if (!same) row.notes.push({ via: [via], note: link.note, blocks: link.blocks })
      else if (!same.via.includes(via)) same.via.push(via)
    }
    return { role: g.role, label: g.label, rows: [...rows.values()] }
  })
}

/** Whether something builds it, or is marked as needed: without either, the gap is unseen. */
export function hasTicketOrGap(groups: LinearRowGroup[]): boolean {
  return groups.some(g => g.role === 'implemented-by' || g.role === 'needs-ticket')
}

/** The tag tone for a ticket, by Linear's own state grouping. */
export function ticketTone(stateType: string): string {
  return ({ completed: 'ok', started: 'agent', canceled: 'gap' } as Record<string, string>)[stateType] ?? ''
}

/** Whether a link names an issue in Linear, so that a missing state means "not read yet". */
export function isIssue(linear: string | null): boolean {
  return !!linear && /^[A-Z0-9]+-\d+(#|$)/.test(linear)
}

/** "22 Dec, 10:41 pm", in the reader's own time. */
export function readAt(iso: string | null): string {
  if (!iso) return 'never'
  return new Date(iso).toLocaleString('en-AU', { day: 'numeric', month: 'short', hour: 'numeric', minute: '2-digit' })
}

export function linearTotals(m: Pick<LinearMirror, 'areas'>): { links: number, gaps: number, fetched_at: string | null } {
  const read = m.areas.map(a => a.fetched_at).filter((x): x is string => !!x).sort()
  return {
    links: m.areas.reduce((n, a) => n + a.links, 0),
    gaps: m.areas.reduce((n, a) => n + a.gaps, 0),
    fetched_at: read[0] ?? null,
  }
}
