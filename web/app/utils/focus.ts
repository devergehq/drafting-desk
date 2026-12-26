// Focus mode and the agent panel's width: pure rules the shell, the panel and the unit
// tests share. No Vue.

import { isWaitingPoint, liveEntries } from './board'
import type { Tone } from './board'
import type { Desk, Message, Point, SectionKey } from './types'

/** The docked panel's width, and how far the edge handle widens it. Past the max it stops:
 *  a drag never turns into Focus, which is a deliberate click. */
export const PANEL_MIN = 380
export const PANEL_MAX = 570
/** Focus: the pinned column on the left, and the questions rail beside the thread. */
export const PINNED_WIDTH = 330
export const RAIL_WIDTH = 360
/** The composer grows a row at a time to this many rows, then scrolls. */
export const COMPOSER_ROWS = 8

export function clampWidth(w: number): number {
  if (!Number.isFinite(w)) return PANEL_MIN
  return Math.round(Math.min(PANEL_MAX, Math.max(PANEL_MIN, w)))
}

/** "570 px · 1.5× · max", for the readout while dragging. */
export function widthReadout(w: number): string {
  const c = clampWidth(w)
  const ratio = Math.round((c / PANEL_MIN) * 10) / 10
  return `${c} px · ${ratio}×${c === PANEL_MAX ? ' · max' : c === PANEL_MIN ? ' · docked' : ''}`
}

/** The questions rail in focus: on a page, the questions it links to come first (its own,
 *  and those its rows wait on), then the rest under "elsewhere". On the Board, all of them. */
export function railOrder(d: Desk, section: SectionKey | null): { here: Point[], elsewhere: Point[] } {
  const waiting = d.points.filter(isWaitingPoint)
  if (!section) return { here: waiting, elsewhere: [] }
  const linked = new Set(liveEntries(d, section).map(e => e.point).filter(Boolean))
  const isHere = (p: Point) => p.section === section || linked.has(p.ref)
  return { here: waiting.filter(isHere), elsewhere: waiting.filter(p => !isHere(p)) }
}

export interface PeekRow { key: string, label: string, text: string, sub: string, tone: Tone, point: string | null }

/** The page peek in the Workbook's pinned column: only what is open on the page. Rows tagged
 *  open or gap, then open points no row names. Sheets and agreed rows stay on the page. */
export function pagePeek(d: Desk, key: SectionKey): PeekRow[] {
  const points = d.points.filter(p => p.section === key && isWaitingPoint(p))
  const rows: PeekRow[] = []
  liveEntries(d, key).forEach((e) => {
    if (e.tag !== 'open' && e.tag !== 'gap') return
    const q = e.point ? d.points.find(p => p.ref === e.point) : undefined
    const sub = q ? `Open point ${q.label} · ${q.state === 'answered' ? 'answered' : 'open'}` : e.tag === 'gap' ? 'Gap' : e.detail || 'Open'
    rows.push({ key: e.ref, label: e.ref.replace('E-', '').padStart(2, '0'), text: e.text, sub, tone: e.tag === 'gap' ? 'gap' : 'open', point: q && isWaitingPoint(q) ? q.ref : null })
  })
  const named = new Set(rows.map(r => r.point).filter(Boolean))
  for (const q of points) {
    if (named.has(q.ref)) continue
    rows.push({ key: q.ref, label: q.label, text: q.title, sub: `Open point ${q.label} · ${q.state === 'answered' ? 'answered' : 'open'}`, tone: 'open', point: q.ref })
  }
  return rows
}

/** The counts under the page title: rows agreed, open and gaps. */
export function pageTally(d: Desk, key: SectionKey): { text: string, tone: Tone }[] {
  const rows = liveEntries(d, key)
  const n = (t: string) => rows.filter(e => e.tag === t).length
  const open = n('open') + d.points.filter(p => p.section === key && isWaitingPoint(p) && !rows.some(e => e.point === p.ref)).length
  return [
    { text: `${n('agreed')} agreed`, tone: 'ok' as Tone },
    { text: `${open} open`, tone: 'open' as Tone },
    { text: `${n('gap')} gap${n('gap') === 1 ? '' : 's'}`, tone: 'gap' as Tone },
  ].filter(x => !x.text.startsWith('0 '))
}

/** Where "new since you looked" goes: before the first message newer than the last visit,
 *  with how many there are. None on a first visit or when everything is old. */
export function sinceMarker(messages: Message[], since: number | null): { before: number, count: number } | null {
  if (since === null) return null
  const fresh = messages.filter(m => m.kind !== 'reply' && m.id > since)
  if (!fresh.length || fresh.length === messages.filter(m => m.kind !== 'reply').length) return null
  return { before: fresh[0]!.id, count: fresh.length }
}

/** Whether a key press should leave focus: Escape, with no overlay of its own open. */
export function escapesFocus(key: string, overlayOpen: boolean): boolean {
  return key === 'Escape' && !overlayOpen
}
