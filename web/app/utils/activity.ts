// Pure helpers for the top bar's activity strip. No Vue, so the unit tests can hold them.

import { sectionLabel } from './board'
import type { ActivityState, Desk, QueueItem } from './types'

export const ACTIVITY_LABEL: Record<ActivityState, string> = {
  working: 'Working',
  waiting_for_you: 'Waiting for you',
  idle: 'Idle',
  not_listening: 'Not listening',
}

export const ACTIVITY_HINT: Record<ActivityState, string> = {
  working: 'The agent has something in hand.',
  waiting_for_you: 'The agent is listening and waiting on an open point or proposal of yours.',
  idle: 'The agent is listening and nothing is waiting on either side.',
  not_listening: 'Nothing is running `drafting-desk inbox --wait` for this session, so what you send will wait until the agent looks.',
}

/**
 * The agent panel's status line. It is the strip's state in lower case and nothing else,
 * so the two can never disagree.
 */
export function panelLabel(state: ActivityState): string {
  return ACTIVITY_LABEL[state].toLowerCase()
}

/** The dot colour for a state, matching the strip. */
export function stateTone(state: ActivityState): 'agent' | 'open' | 'gap' | '' {
  return state === 'working' ? 'agent' : state === 'waiting_for_you' ? 'open' : state === 'not_listening' ? 'gap' : ''
}

/** How the desk names an item: an open point by its label (`1b`), anything else by its ref. */
export function itemLabel(d: Desk, ref: string): string {
  const p = /^Q-\d+$/i.test(ref) ? d.points.find(x => x.ref === ref.toUpperCase()) : undefined
  return p ? p.label : ref
}

/** Where a strip item lives, e.g. "1b · Back end", or "Board". */
export function placeLabel(d: Desk, section: string, ref: string | null): string {
  const where = sectionLabel(d, section)
  return ref ? `${itemLabel(d, ref)} · ${where}` : where
}

/** "2 waiting", or nothing when the queue is empty. */
export function queueLabel(queue: QueueItem[]): string | null {
  return queue.length ? `${queue.length} waiting` : null
}

/** Where clicking a strip item goes: an open point's thread, a section's page, or the Board. */
export type Target = { kind: 'board' } | { kind: 'section', key: string } | { kind: 'point', ref: string }

export function targetFor(d: Desk, section: string, ref: string | null): Target {
  if (ref && /^Q-\d+$/i.test(ref) && d.points.some(p => p.ref === ref.toUpperCase())) return { kind: 'point', ref: ref.toUpperCase() }
  if (section !== 'board' && d.sections.some(s => s.key === section && !s.hidden)) return { kind: 'section', key: section }
  return { kind: 'board' }
}
