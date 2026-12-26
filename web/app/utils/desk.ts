// Pure helpers the pages use. Kept free of Vue so the unit tests can hold them.

import { asksHere } from './changes'
import type { Coverage, Decision, Link, Package, Requirement, Sheet, Status, Waiting } from './types'

export const STATUS_LABEL: Record<Status, string> = {
  proposed: 'Proposed',
  confirmed: 'Confirmed',
  needs_reconfirm: 'Needs reconfirm',
  superseded: 'Superseded',
  withdrawn: 'Withdrawn',
}

export function isLive(s: Status): boolean {
  return s !== 'superseded' && s !== 'withdrawn'
}

export function isWaiting(s: Status): boolean {
  return s === 'proposed' || s === 'needs_reconfirm'
}

/** Whether it waits for the developer: to confirm it, or to say whether it goes or changes. */
export function needsYou(x: { status: Status, waiting?: Waiting | null }): boolean {
  return isWaiting(x.status) || asksHere(x)
}

/** "7 / 9", plus the fraction for a bar. */
export function coverageText(c: Coverage): { label: string, fraction: number, complete: boolean } {
  const fraction = c.total === 0 ? 0 : c.covered / c.total
  return { label: `${c.covered} / ${c.total}`, fraction, complete: c.total > 0 && c.covered === c.total }
}

/** One word for where a session stands, in the order a developer needs to act on it. */
export function sessionState(s: { state: string, coverage: Coverage, needs_you?: number }): { label: string, tone: 'gap' | 'proposed' | 'confirmed' | 'info' } {
  const c = s.coverage
  if (c.gaps.length > 0) return { label: `${c.gaps.length} gap${c.gaps.length === 1 ? '' : 's'}`, tone: 'gap' }
  // The same count, and the same words, as the Board's "need you" chip.
  const n = s.needs_you ?? c.proposed + c.needs_reconfirm
  if (n > 0) return { label: `${n} need${n === 1 ? 's' : ''} you`, tone: 'proposed' }
  // "Exported" said nothing a person needed (0.6.0): with nothing pending, it is done
  // whichever way, and closing is what says a session is over.
  if (s.state === 'exported') return { label: 'Package written', tone: 'info' }
  if (c.total === 0) return { label: 'Empty', tone: 'proposed' }
  return { label: 'Ready to export', tone: 'confirmed' }
}

export type Column = { ref: string, title: string, kind: 'sheet' | 'decision', links: Link[], status: Status }
export type Cell = '' | 'satisfies' | 'illustrates'
export type MatrixRow = { requirement: Requirement, cells: Cell[], gap: boolean }

/** The traceability matrix: live requirements against live sheets and decisions. */
export function traceMatrix(p: Package): { columns: Column[], rows: MatrixRow[] } {
  const columns: Column[] = [
    ...p.sheets.filter(s => isLive(s.status)).map((s: Sheet) => ({ ref: s.ref, title: s.title, kind: 'sheet' as const, links: s.links, status: s.status })),
    ...p.decisions.filter(d => isLive(d.status)).map((d: Decision) => ({ ref: d.ref, title: d.title, kind: 'decision' as const, links: d.links, status: d.status })),
  ]
  const rows = p.requirements
    .filter(r => isLive(r.status))
    .map(r => ({
      requirement: r,
      gap: p.coverage.gaps.includes(r.ref),
      cells: columns.map((c) => {
        const l = c.links.find(x => !x.area && x.requirement === r.ref)
        return (l ? l.role : '') as Cell
      }),
    }))
  return { columns, rows }
}

/** What changed after it was first written down. */
export function deviations(p: Package): string[] {
  const out: string[] = []
  for (const r of p.requirements) {
    for (const a of r.amendments) out.push(`${r.ref} amended: "${a.previous_text}" → "${a.new_text}" (${a.reason})`)
    if (r.withdrawn_reason) out.push(`${r.ref} withdrawn (${r.withdrawn_reason})`)
  }
  for (const x of [...p.sheets, ...p.decisions]) {
    if (x.superseded_by) out.push(`${x.ref} superseded by ${x.superseded_by}`)
    if (x.withdrawn_reason) out.push(`${x.ref} withdrawn (${x.withdrawn_reason})`)
  }
  return out
}

/**
 * Whether an item can be confirmed now. A sheet or decision waits for the requirements
 * it answers, matching the store's own rule, so the button never offers what the server
 * would refuse.
 */
export function canConfirm(p: Package, item: { status: Status, links?: Link[] }): { ok: boolean, waitingOn: string[] } {
  if (!isWaiting(item.status)) return { ok: false, waitingOn: [] }
  // A cross-area link (project mode) is pinned and never gates confirming.
  const waitingOn = (item.links ?? [])
    .filter(l => !l.area)
    .map(l => p.requirements.find(r => r.ref === l.requirement))
    .filter((r): r is Requirement => !!r && isLive(r.status) && r.status !== 'confirmed')
    .map(r => r.ref)
  return { ok: waitingOn.length === 0, waitingOn }
}

/** Read and clear `#auth=<token>` from the address bar. */
export function takeAuthToken(loc: { hash: string }): string | null {
  const m = /^#auth=([0-9a-f]{16,})$/.exec(loc.hash)
  return m ? m[1]! : null
}

/** Mermaid source with anything that could run script or reconfigure the renderer removed. */
export function safeMermaid(src: string): string {
  return src
    .split('\n')
    .filter(line => !/^\s*%%\{/.test(line))
    .filter(line => !/^\s*click\s/i.test(line))
    .join('\n')
}
