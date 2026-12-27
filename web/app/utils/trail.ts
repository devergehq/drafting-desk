// The Choose → Confirm trail: one per open point the developer answered, with three stops
// (your choice, the agent's write-up, your confirm), each with its owner and time. It is
// worked out from what the store already has: the choice message, the decision that
// resolves the point (following any that supersede it), its confirmation, and any "That's
// not why" sent about it. Pure, so the unit tests can hold it.

import { plainText } from './markdown'
import type { Activity, Decision, Desk, Message, Package, Point } from './types'

export type Owner = 'yours' | 'agents' | 'waiting' | 'done' | 'todo'
export type Stage = 'writing' | 'rewriting' | 'waiting' | 'done'

export interface Stop { key: 'choice' | 'writeup' | 'confirm', title: string, detail: string, owner: Owner }

/** What is open in a trail's card: the write-up, and the form of "That's not why" (null: not touched). */
export interface Opened { shown: boolean, toggled: boolean | null }

export interface Trail {
  point: Point
  /** The live write-up: the decision resolving the point, or the one that superseded it. */
  decision: Decision | null
  stage: Stage
  stops: Stop[]
  /** When the choice was made, for ordering. */
  chosenAt: string
  /** "D-27" while the agent is writing: the ref the store will give it next. */
  writing: string | null
  /** The developer's "That's not why" note, while the agent rewrites. */
  sentBack: Message | null
  /** Whether the agent says it is working on this one now. */
  onIt: boolean
}

export const NOT_WHY = 'not_why'

/** "1:42 pm" today, else "28 Nov, 1:42 pm". */
export function clock(iso: string | null | undefined, now = new Date()): string {
  if (!iso) return ''
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const t = d.toLocaleTimeString('en-GB', { hour: 'numeric', minute: '2-digit' })
  return d.toDateString() === now.toDateString() ? t : `${d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })}, ${t}`
}

/** Follow superseded_by from a decision to the one that stands now. */
export function liveSuccessor(p: Package, ref: string | null): Decision | null {
  let d = ref ? p.decisions.find(x => x.ref === ref) ?? null : null
  const seen = new Set<string>()
  while (d?.superseded_by && !seen.has(d.ref)) {
    seen.add(d.ref)
    d = p.decisions.find(x => x.ref === d!.superseded_by) ?? d
  }
  return d
}

const num = (ref: string) => Number(ref.split('-')[1]) || 0

/** Every trail in the session, in the order the choices were made. None for a point that the agent
 *  asks to withdraw: nobody is writing that one up. */
export function trails(d: Desk, p: Package, now = new Date()): Trail[] {
  const answered = d.points.filter(q => q.answer && !q.withdrawal && q.state !== 'withdrawn' && (q.state === 'answered' || q.state === 'resolved'))
    .sort((a, b) => a.answer!.at.localeCompare(b.answer!.at))
  let next = Math.max(0, ...p.decisions.map(x => num(x.ref))) + 1
  const on = (d.activity as Activity | undefined)?.on ?? null
  return answered.map((q) => {
    const decision = q.state === 'resolved' ? liveSuccessor(p, q.resolved_by) : null
    const sentBack = decision
      ? [...d.messages].reverse().find(m => m.author === 'developer' && m.intent === NOT_WHY && m.ref === decision.ref) ?? null
      : null
    const stage: Stage = !decision
      ? 'writing'
      : sentBack ? 'rewriting'
        : decision.status === 'confirmed' ? 'done'
          : 'waiting'
    const writing = stage === 'writing' ? `D-${next++}` : null
    const opt = q.options.find(o => o.label === q.answer!.option)
    const stops: Stop[] = [
      { key: 'choice', title: `Your choice: ${q.answer!.option}`, detail: [clock(q.answer!.at, now), opt ? `"${plainText(opt.title)}"` : '', q.answer!.heard ? 'said in the conversation' : ''].filter(Boolean).join(' · '), owner: 'done' },
      stage === 'writing'
        ? { key: 'writeup', title: 'Agent\'s write-up', detail: `Writing ${writing} now`, owner: 'agents' }
        : stage === 'rewriting'
          ? { key: 'writeup', title: 'Agent\'s write-up', detail: `Rewriting ${decision!.ref}: you said "${sentBack!.body}"`, owner: 'agents' }
          : { key: 'writeup', title: 'Agent\'s write-up', detail: `${decision!.ref} · ${clock(decision!.created_at, now)}`, owner: 'done' },
      stage === 'waiting'
        ? { key: 'confirm', title: 'Your confirm', detail: decision!.replaces ? `Waiting on you: it would replace ${decision!.replaces.ref}` : 'Waiting on you', owner: 'waiting' }
        : stage === 'done'
          ? { key: 'confirm', title: 'Your confirm', detail: clock(decision!.last_confirmed_at, now), owner: 'done' }
          : { key: 'confirm', title: 'Your confirm', detail: '', owner: 'todo' },
    ]
    const onIt = !!on && (stage === 'writing' || stage === 'rewriting') && (on.ref === q.ref || (!!decision && on.ref === decision.ref))
    return { point: q, decision, stage, stops, chosenAt: q.answer!.at, writing, sentBack, onIt }
  })
}

export function inFlight(all: Trail[]): Trail[] {
  return all.filter(t => t.stage !== 'done')
}

/** The one line the question card shows once he has chosen, instead of the options. */
export function cardNote(t: Trail): string {
  switch (t.stage) {
    case 'writing': return `Agent writing ${t.writing} → in the panel`
    case 'rewriting': return `Agent rewriting ${t.decision!.ref} → in the panel`
    case 'waiting': return `${t.decision!.ref} waits for your confirm → in the panel`
    case 'done': return `Decided → ${t.decision!.ref}`
  }
}

/** Where the trail stands, in a few words, for the Decisions page's strip. */
export function stageWords(t: Trail): string {
  switch (t.stage) {
    case 'writing': return t.onIt ? 'agent writing now' : 'agent to write'
    case 'rewriting': return 'agent rewriting'
    case 'waiting': return 'waits on you'
    case 'done': return 'done'
  }
}

/** The options he could still switch to: only until the write-up lands. */
export function switchable(t: Trail): string[] {
  if (t.stage !== 'writing') return []
  return t.point.options.map(o => o.label).filter(l => l !== t.point.answer?.option)
}
