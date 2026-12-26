import { describe, expect, it } from 'vitest'

import { ACTIVITY_LABEL, panelLabel, placeLabel, queueLabel, targetFor } from '../app/utils/activity'
import type { Desk, QueueItem } from '../app/utils/types'

function desk(): Desk {
  const sections = [['frontend', 'Front end'], ['backend', 'Back end'], ['workflows', 'Workflows']].map(([key, label]) => ({
    key: key as Desk['sections'][number]['key'], label: label!, group: 'shape' as const, hidden: key === 'workflows', template: 'notes' as const, template_picked: false, heading: '', intro: '', summary: '',
  }))
  return {
    sections,
    points: [{ ref: 'Q-3', label: '3', kind: 'question', section: 'backend', title: 't', question: 'q?', context: '', options: [], requirements: [], state: 'answered', answer: null, resolved_by: null, heard: null, withdrawal: null, settled_before: [], withdrawn_reason: null, content_hash: 'h', created_at: '' }],
    entries: [], figures: [], messages: [], criteria: [],
    counts: { decisions: 0, open_points: 1, scope_questions: 0, gaps: 0, covered: 0, total: 0, to_confirm: 0, needs_you: 1 },
    agent: 'working',
    activity: { state: 'working', on: null, queue: [], listening_at: null, listening: false },
    closes: [],
  }
}

const q = (id: number): QueueItem => ({ id, kind: 'say', section: 'frontend', ref: null, text: 'x', created_at: '' })

describe('the activity strip', () => {
  it('names each of the four states in words', () => {
    expect(Object.values(ACTIVITY_LABEL)).toEqual(['Working', 'Waiting for you', 'Idle', 'Not listening'])
  })

  it('names an open point by the label the desk uses everywhere else', () => {
    const d = desk()
    d.points[0]!.label = '1b'
    expect(placeLabel(d, 'backend', 'Q-3')).toBe('1b · Back end')
  })

  it('names anything else by its ref and section, or the board', () => {
    expect(placeLabel(desk(), 'requirements', 'R-4')).toBe('R-4 · requirements')
    expect(placeLabel(desk(), 'board', null)).toBe('Board')
  })

  it('gives the agent panel the strip\'s own state, so the two cannot disagree', () => {
    expect(panelLabel('not_listening')).toBe('not listening')
    expect(panelLabel('waiting_for_you')).toBe('waiting for you')
    expect(panelLabel('idle')).toBe('idle')
    expect(panelLabel('working')).toBe('working')
  })

  it('counts the queue as waiting, and says nothing when it is empty', () => {
    expect(queueLabel([q(1), q(2)])).toBe('2 waiting')
    expect(queueLabel([])).toBeNull()
  })

  it('goes to an open point\'s thread, a section\'s page, or the board', () => {
    expect(targetFor(desk(), 'backend', 'Q-3')).toEqual({ kind: 'point', ref: 'Q-3' })
    expect(targetFor(desk(), 'backend', 'R-1')).toEqual({ kind: 'section', key: 'backend' })
    expect(targetFor(desk(), 'workflows', null)).toEqual({ kind: 'board' })
    expect(targetFor(desk(), 'board', null)).toEqual({ kind: 'board' })
  })
})
