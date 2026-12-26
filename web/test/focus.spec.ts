import { describe, expect, it } from 'vitest'

import { clampWidth, escapesFocus, pagePeek, pageTally, PANEL_MAX, PANEL_MIN, railOrder, sinceMarker, widthReadout } from '../app/utils/focus'
import type { Desk, Entry, Message, Point } from '../app/utils/types'

function point(ref: string, section: Point['section'], state: Point['state'] = 'open'): Point {
  return {
    ref, label: ref.slice(2), kind: 'question', section, title: `Title ${ref}`, question: `${ref}?`, context: '', options: [], requirements: [],
    state, answer: null, resolved_by: state === 'resolved' ? 'D-1' : null, heard: null, withdrawal: null, settled_before: [], withdrawn_reason: null, content_hash: 'h', created_at: '',
  }
}
function entry(n: number, tag: Entry['tag'], point: string | null = null): Entry {
  return { ref: `E-${n}`, section: 'frontend', kind: 'state', text: `Row ${n}`, detail: '', tag, point, withdrawn_reason: null, created_at: '' }
}
function msg(id: number, over: Partial<Message> = {}): Message {
  return { id, author: 'agent', kind: 'say', section: 'board', ref: null, title: '', body: '', touches: [], option: null, reply_to: null, verdict: null, read: true, answered: null, label: '', intent: '', created_at: '', ...over }
}
function desk(): Desk {
  return {
    sections: [], criteria: [], figures: [], messages: [],
    points: [point('Q-1', 'backend'), point('Q-2', 'frontend', 'answered'), point('Q-3', 'frontend'), point('Q-4', 'frontend', 'resolved'), point('Q-5', 'data')],
    entries: [entry(1, 'agreed'), entry(5, 'open', 'Q-2'), entry(6, 'open', 'Q-3'), entry(7, 'gap')],
    counts: { decisions: 0, open_points: 4, scope_questions: 0, gaps: 0, covered: 0, total: 0, to_confirm: 0, needs_you: 4 },
    agent: 'waiting_for_you',
    activity: { state: 'idle', on: null, queue: [], listening_at: null, listening: true },
    closes: [],
  }
}

describe('the panel width', () => {
  it('stays between the docked width and one and a half times it, and a drag past that stops', () => {
    expect([clampWidth(200), clampWidth(400.4), clampWidth(900), clampWidth(Number.NaN)]).toEqual([PANEL_MIN, 400, PANEL_MAX, PANEL_MIN])
    expect(PANEL_MAX / PANEL_MIN).toBe(1.5)
  })

  it('reads out the width while dragging, and says when it is at the max', () => {
    expect(widthReadout(900)).toBe('570 px · 1.5× · max')
    expect(widthReadout(456)).toBe('456 px · 1.2×')
    expect(widthReadout(380)).toBe('380 px · 1× · docked')
  })
})

describe('focus', () => {
  it('lists the questions this page links to first in the rail, its own and those its rows wait on, then the rest', () => {
    const d = desk()
    d.entries.push(entry(9, 'open', 'Q-5'))
    const r = railOrder(d, 'frontend')
    expect(r.here.map(p => p.ref)).toEqual(['Q-2', 'Q-3', 'Q-5'])
    expect(r.elsewhere.map(p => p.ref)).toEqual(['Q-1'])
    expect(railOrder(d, null).here.map(p => p.ref)).toEqual(['Q-1', 'Q-2', 'Q-3', 'Q-5'])
  })

  it('peeks only what is open on the page: open and gap rows, then points no row names', () => {
    const d = desk()
    d.points.push(point('Q-9', 'frontend'))
    expect(pagePeek(d, 'frontend').map(r => [r.label, r.sub, r.point])).toEqual([
      ['05', 'Open point 2 · answered', 'Q-2'],
      ['06', 'Open point 3 · open', 'Q-3'],
      ['07', 'Gap', null],
      ['9', 'Open point 9 · open', 'Q-9'],
    ])
  })

  it('counts the page\'s rows agreed, open and gaps, leaving out a zero', () => {
    expect(pageTally(desk(), 'frontend').map(t => t.text)).toEqual(['1 agreed', '2 open', '1 gap'])
    expect(pageTally(desk(), 'data').map(t => t.text)).toEqual(['1 open'])
  })

  it('marks where new messages start since the last visit, and nowhere on a first visit', () => {
    const all = [msg(1), msg(2), msg(3, { author: 'developer' }), msg(4)]
    expect(sinceMarker(all, 2)).toEqual({ before: 3, count: 2 })
    expect(sinceMarker(all, null)).toBeNull()
    expect(sinceMarker(all, 4)).toBeNull()
    expect(sinceMarker(all, 0)).toBeNull() // everything is new: no line above the first message
  })

  it('leaves focus on Escape unless an overlay of its own is open', () => {
    expect(escapesFocus('Escape', false)).toBe(true)
    expect(escapesFocus('Escape', true)).toBe(false)
    expect(escapesFocus('Enter', false)).toBe(false)
  })
})
