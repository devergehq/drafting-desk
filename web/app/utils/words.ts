// Words the dashboard shows where the agent may or may not have chosen them: the section
// nav counts, a message's label, the code refs under a diagram and the frame beside an open
// point. Each reads well without the agent's words, which today's agents don't yet give.
// Pure, so the unit tests can hold it.

import { isWaitingPoint, liveEntries } from './board'
import type { Tone } from './board'
import { isLive } from './desk'
import { toConfirmIn } from './review'
import type { Desk, Entry, Figure, Message, Package, SectionKey } from './types'

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`

/** A ticket key in plan notes, e.g. DEV-4353. */
const TICKET = /\b([A-Z][A-Z0-9]{1,9}-\d+)\b/

/**
 * What a section's nav row says: the most pressing thing on that page, in words. Waiting on
 * you first, then what is missing, then what blocks the plan, then what is there.
 * `all` holds every phrase, for the row's tooltip.
 */
export function navStat(d: Desk, p: Package, key: SectionKey): { text: string, tone: Tone, all: string[] } {
  const said: { text: string, tone: Tone }[] = []
  const confirm = toConfirmIn(p, key)
  if (confirm) said.push({ text: `${confirm} to confirm`, tone: 'open' })
  const open = d.points.filter(x => x.section === key && isWaitingPoint(x)).length
  if (open) said.push({ text: plural(open, 'open point'), tone: 'open' })
  const gaps = key === 'requirements'
    ? d.criteria.filter(c => c.state === 'gap').length
    : liveEntries(d, key).filter(e => e.tag === 'gap').length
  if (gaps) said.push({ text: plural(gaps, 'gap'), tone: 'gap' })
  if (key === 'plan') {
    for (const e of liveEntries(d, key)) {
      if (e.tag !== 'open' && e.tag !== 'gap') continue
      const t = TICKET.exec(`${e.text} ${e.detail}`)
      if (t && t[1] !== p.session.source_ref) { said.push({ text: `waits on ${t[1]}`, tone: 'open' }); break }
    }
  }
  said.push(contents(d, p, key))
  const first = said[0]!
  return { text: first.text, tone: first.tone, all: said.map(x => x.text).filter(t => t !== 'empty') }
}

/** What a page holds, when nothing on it waits. */
function contents(d: Desk, p: Package, key: SectionKey): { text: string, tone: Tone } {
  if (key === 'requirements') {
    const n = d.criteria.length
    return n ? { text: `${n} covered`, tone: 'ok' } : { text: 'empty', tone: 'muted' }
  }
  if (key === 'decisions') {
    const n = p.decisions.filter(x => x.status === 'confirmed').length
    return n ? { text: `${n} confirmed`, tone: 'ok' } : { text: 'none yet', tone: 'muted' }
  }
  const frames = d.figures.filter(f => f.section === key && !f.withdrawn_reason).length
  const sheets = p.sheets.filter(s => s.section === key && isLive(s.status)).length
  const states = liveEntries(d, key, 'state')
  const notes = liveEntries(d, key, 'note').length
  if (states.length && states.every(e => e.tag === 'agreed')) return { text: `${states.length} agreed`, tone: 'ok' }
  if (frames) return { text: plural(frames, 'frame'), tone: 'muted' }
  if (sheets) return { text: plural(sheets, 'sheet'), tone: 'muted' }
  if (notes) return { text: plural(notes, 'note'), tone: 'muted' }
  if (key === 'problem' && p.session.source_text) return { text: 'from the ticket', tone: 'muted' }
  return { text: 'empty', tone: 'muted' }
}

/**
 * Why an agent message is there. The agent's own label when it gave one; otherwise one
 * worked out from what the message is about. Empty when nothing useful can be said.
 */
export function messageLabel(m: Message, all: Message[], d: Desk): string {
  if (m.label) return m.label
  if (m.author !== 'agent' || m.kind !== 'say') return ''
  if (m.ref?.startsWith('D-')) return 'write-up'
  if (m.ref?.startsWith('Q-')) {
    const q = d.points.find(x => x.ref === m.ref)
    if (q?.answer && m.created_at >= q.answer.at) return 'after your answer'
  }
  // Answering the developer: the message before it in its thread is theirs.
  const i = all.findIndex(x => x.id === m.id)
  const prev = i > 0 ? all[i - 1] : undefined
  if (prev && prev.author === 'developer' && prev.kind === 'say' && prev.section === m.section && prev.ref === m.ref) return 'reply'
  return ''
}

/** `path:line` or `path:start-end`, with a file extension. Mirrors the store's `is_code_ref`. */
export function isCodeRef(s: string): boolean {
  return /^[^\s:]*[^\s/:]\.[^\s/:.][^\s/:]*:\d+(-\d+)?$/.test(s.trim())
}

const REF_IN_TEXT = /(?:^|[\s(`])([\w./-]*\w\.\w+:\d+(?:-\d+)?)(?=$|[\s),.;`])/g

export interface CodeRef { at: string, note: string, ref: string | null, point: string | null, from: 'agent' | 'sheet' }

/**
 * The code refs to list under a page's diagram. The agent's (`drafting-desk ref add`, or any
 * note that reads as path:line); failing those, the ones written into the page's sheets.
 */
export function codeRefs(d: Desk, p: Package, key: SectionKey): CodeRef[] {
  const own = liveEntries(d, key, 'note').filter(e => isCodeRef(e.text))
    .map(e => ({ at: e.text.trim(), note: e.detail, ref: e.ref, point: e.point, from: 'agent' as const }))
  if (own.length) return own
  const found: CodeRef[] = []
  for (const s of p.sheets.filter(x => x.section === key && isLive(x.status))) {
    for (const m of s.body.matchAll(REF_IN_TEXT)) {
      if (!found.some(f => f.at === m[1])) found.push({ at: m[1]!, note: `in ${s.ref}`, ref: null, point: null, from: 'sheet' })
    }
  }
  return found
}

/** The notes on a page that are not code refs: those are listed on their own. */
export function plainNotes(entries: Entry[]): Entry[] {
  return entries.filter(e => !isCodeRef(e.text))
}

/**
 * The frames to show beside an open point. The ones the agent tied to it; failing those, the
 * frames on the point's own page, named as such so they don't pass for the point's own.
 */
export function pointFigures(d: Desk, point: { ref: string, section: SectionKey }): { figures: Figure[], linked: boolean } {
  const live = d.figures.filter(f => !f.withdrawn_reason)
  const linked = live.filter(f => f.point === point.ref)
  if (linked.length) return { figures: linked, linked: true }
  return { figures: live.filter(f => f.section === point.section).slice(0, 2), linked: false }
}

/**
 * Whether the agent has his message: read through `inbox`, or, for an answer, picked up
 * because a write-up now resolves the point (whichever way it was read).
 */
export function readState(m: Message, d: Desk): 'read by the agent' | 'picked up by the agent' | 'not read yet' {
  if (m.read) return 'read by the agent'
  if (m.kind === 'choice' && d.points.find(q => q.ref === m.ref)?.resolved_by) return 'picked up by the agent'
  return 'not read yet'
}

/** An open point's short label ("1a"), for anywhere a person reads it; the ref if unknown. */
export function pointLabel(ref: string | null, d: Desk): string {
  return d.points.find(q => q.ref === ref)?.label ?? ref ?? ''
}
