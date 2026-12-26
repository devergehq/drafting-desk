// Pure helpers for the Board, the Workbook and the Conversation. No Vue, so the unit
// tests can hold them.

import { asksEdit, asksHere, asksOut } from './changes'
import { needsYou } from './desk'
import { reviewItems, sheetSection } from './review'
import type { CriterionState, Desk, Entry, Message, Package, Point, SectionKey, SectionView, Tag } from './types'

export type Tone = 'ok' | 'open' | 'gap' | 'muted' | 'agent'

export function isWaitingPoint(p: Point): boolean {
  return p.state === 'open' || p.state === 'answered'
}

/** Whether it waits for the developer: for an answer, or for a yes or no to withdrawing it. */
export function asksYou(p: Point): boolean {
  return p.state === 'open' || !!p.withdrawal
}

export function liveEntries(d: Desk, key: SectionKey, kind?: Entry['kind']): Entry[] {
  return d.entries.filter(e => e.section === key && !e.withdrawn_reason && (!kind || e.kind === kind))
}

export function tagTone(tag: Tag): Tone {
  if (tag === 'agreed') return 'ok'
  if (tag === 'open') return 'open'
  if (tag === 'gap') return 'gap'
  return 'muted'
}

export const CRITERION_LABEL: Record<CriterionState, string> = { covered: 'Covered', open: 'Open', gap: 'Gap' }

export function criterionTone(s: CriterionState): Tone {
  return s === 'covered' ? 'ok' : s === 'open' ? 'open' : 'gap'
}

export function visibleSections(d: Desk): SectionView[] {
  return d.sections.filter(s => !s.hidden)
}

export function sectionLabel(d: Desk, key: string): string {
  if (key === 'board') return 'Board'
  return d.sections.find(s => s.key === key)?.label ?? key
}

/** `waiting` marks a line for an item still to confirm; those come first, after any
 *  `summary` line ("3 criteria: …"), which stays on top. `said` marks the agent's own
 *  one-line summary of the section, which leads the tile when there is one. */
export type TileLine = { text: string, tone: Tone, ref?: string, waiting?: boolean, summary?: boolean, said?: boolean }
/** `more` counts the lines past the cap, which the tile links to rather than shows. */
export type Tile = { key: SectionKey, label: string, group: 'top' | 'shape', badges: { text: string, tone: Tone }[], lines: TileLine[], more: number }

/** How many lines a Board tile shows before "and N more". Keeps a row of tiles one height. */
export const TILE_LINES = 6

/** Summary lines, then unconfirmed lines, then the rest, each group in its own order; then the cap. */
export function capLines(lines: TileLine[], cap = TILE_LINES): { lines: TileLine[], more: number } {
  const rest = lines.filter(l => !l.summary)
  const sorted = [...lines.filter(l => l.summary), ...rest.filter(l => l.waiting), ...rest.filter(l => !l.waiting)]
  return { lines: sorted.slice(0, cap), more: Math.max(0, sorted.length - cap) }
}

/** One tile per visible section, listing its real items and their status. */
export function boardTiles(d: Desk, p: Package): Tile[] {
  const waitingBySection = new Map<SectionKey, number>()
  for (const i of reviewItems(p)) waitingBySection.set(i.section, (waitingBySection.get(i.section) ?? 0) + 1)
  return visibleSections(d).map((s) => {
    const lines: TileLine[] = []
    const badges: { text: string, tone: Tone }[] = []
    if (s.key === 'decisions') {
      const live = p.decisions.filter(x => x.status !== 'superseded' && x.status !== 'withdrawn')
      for (const x of live) lines.push({ text: `${x.title}: ${x.chosen.label}`, tone: needsYou(x) ? 'open' : 'ok', ref: x.ref, waiting: needsYou(x) })
      for (const x of p.sheets.filter(x => sheetSection(x.section) === 'decisions' && needsYou(x))) {
        lines.push({ text: `${x.ref}: ${x.title}`, tone: 'open', ref: x.ref, waiting: true })
      }
      if (live.length) badges.push({ text: `${live.length} made`, tone: 'ok' })
    }
    else if (s.key === 'requirements') {
      const c = d.criteria
      const n = (st: CriterionState) => c.filter(x => x.state === st).length
      if (c.length) lines.push({ text: `${c.length} criteria: ${n('covered')} covered, ${n('open')} open, ${n('gap')} gap${n('gap') === 1 ? '' : 's'}.`, tone: 'muted', summary: true })
      for (const x of c.filter(x => x.state === 'gap')) {
        const r = p.requirements.find(r => r.ref === x.ref)
        lines.push({ text: `Gap: ${r?.text ?? x.ref}`, tone: 'gap', ref: x.ref })
      }
      // Proposed requirements are counted by the "to confirm" badge; listing each would push
      // the gaps off the tile. One that came back after a change is named.
      for (const r of p.requirements.filter(r => r.status === 'needs_reconfirm' || asksHere(r))) {
        lines.push({ text: `${asksOut(r) ? 'Withdraw?' : asksEdit(r) ? 'Change?' : 'Changed:'} ${r.text}`, tone: 'open', ref: r.ref, waiting: true })
      }
      const open = c.filter(x => x.state === 'open')
      if (open.length) lines.push({ text: `Open: ${open.length}, tied to ${[...new Set(open.flatMap(x => x.where.map(w => d.points.find(q => q.ref === w.ref)?.label ?? w.ref)))].join(', ')}.`, tone: 'open' })
      if (n('gap')) badges.push({ text: `${n('gap')} gap${n('gap') === 1 ? '' : 's'}`, tone: 'gap' })
      if (n('open')) badges.push({ text: `${n('open')} open`, tone: 'open' })
    }
    else {
      for (const q of d.points.filter(x => x.section === s.key && isWaitingPoint(x))) {
        lines.push({ text: `${q.label}: ${q.title}`, tone: 'open', ref: q.ref })
      }
      for (const e of liveEntries(d, s.key)) {
        if (e.kind === 'state' && e.tag === 'agreed') continue
        lines.push({ text: e.text, tone: tagTone(e.tag), ref: e.ref })
      }
      for (const x of p.sheets.filter(x => x.section === s.key && needsYou(x))) {
        lines.push({ text: `${x.ref}: ${x.title}`, tone: 'open', ref: x.ref, waiting: true })
      }
      const openPoints = d.points.filter(x => x.section === s.key && isWaitingPoint(x)).length
      const gapRows = liveEntries(d, s.key).filter(e => e.tag === 'gap').length
      if (openPoints) badges.push({ text: `${openPoints} open point${openPoints === 1 ? '' : 's'}`, tone: 'open' })
      if (gapRows) badges.push({ text: `${gapRows} gap${gapRows === 1 ? '' : 's'}`, tone: 'gap' })
      const states = liveEntries(d, s.key, 'state')
      const agreed = states.filter(e => e.tag === 'agreed').length
      if (states.length) lines.unshift({ text: `${states.length} states: ${agreed} agreed.`, tone: 'muted', summary: true })
      const drawn = p.sheets.filter(x => x.section === s.key && x.status !== 'superseded' && x.status !== 'withdrawn').length
      if (drawn) lines.unshift({ text: `${drawn} sheet${drawn === 1 ? '' : 's'}.`, tone: 'muted', summary: true })
      const figs = d.figures.filter(f => f.section === s.key && !f.withdrawn_reason).length
      if (figs) lines.unshift({ text: `${figs} frame${figs === 1 ? '' : 's'}.`, tone: 'muted', summary: true })
      if (s.key === 'problem' && !lines.length && p.session.source_text) {
        lines.push({ text: firstSentences(p.session.source_text, 2), tone: 'muted' })
      }
    }
    // The agent's summary leads. Without one the tile reads its items, as it always has.
    if (s.summary) lines.unshift({ text: s.summary, tone: 'agent', summary: true, said: true })
    const toConfirm = waitingBySection.get(s.key) ?? 0
    if (toConfirm) badges.unshift({ text: `${toConfirm} to confirm`, tone: 'open' })
    if (!lines.length) badges.push({ text: 'empty', tone: 'muted' })
    return { key: s.key, label: s.label, group: s.group, badges, ...capLines(lines) }
  })
}

export function firstSentences(text: string, n: number): string {
  const parts = text.replace(/\s+/g, ' ').trim().split(/(?<=[.!?])\s/)
  const out = parts.slice(0, n).join(' ')
  return out.length > 280 ? `${out.slice(0, 279)}…` : out
}

/** What the agent panel or a thread is about. */
export type Scope = { kind: 'board' } | { kind: 'section', key: SectionKey } | { kind: 'point', ref: string }

/** The messages that belong to a scope, oldest first, with replies kept by their proposal. */
export function threadFor(messages: Message[], scope: Scope): Message[] {
  const base = messages.filter((m) => {
    if (m.kind === 'reply') return false
    if (scope.kind === 'board') return m.section === 'board' || m.kind === 'proposal'
    if (scope.kind === 'section') return m.section === scope.key && !m.ref?.startsWith('Q-')
    return m.ref === scope.ref
  })
  const ids = new Set(base.map(m => m.id))
  return messages.filter(m => ids.has(m.id) || (m.kind === 'reply' && m.reply_to !== null && ids.has(m.reply_to)))
}

/** Open points to show in a scope's panel. */
export function pointsFor(d: Desk, scope: Scope): Point[] {
  const waiting = d.points.filter(isWaitingPoint)
  if (scope.kind === 'board') return waiting
  if (scope.kind === 'section') return waiting.filter(p => p.section === scope.key)
  return d.points.filter(p => p.ref === scope.ref)
}

/** Cost and undo notes are written one point per line. */
export function bullets(text: string): string[] {
  return text.split('\n').map(s => s.replace(/^\s*[-•*]\s*/, '').trim()).filter(Boolean)
}

export function verdictLabel(v: Message['verdict']): string {
  return v === 'accept' ? 'Accepted' : v === 'change' ? 'Change asked for' : v === 'not_now' ? 'Not now' : ''
}

/** The Workbook's first page: the first visible section. */
export function firstSection(d: Desk): SectionKey {
  return visibleSections(d)[0]?.key ?? 'problem'
}
