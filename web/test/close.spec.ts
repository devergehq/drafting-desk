import { describe, expect, it } from 'vitest'

import { closedLine, closeLabel, homeTabs, matches, suggestion, unfinished } from '../app/utils/close'
import { prLabel, prRepo, safePr } from '../app/utils/links'
import type { Desk, Message, Package, Point, SessionSummary } from '../app/utils/types'

const msg = (over: Partial<Message>): Message => ({
  id: 1, author: 'agent', kind: 'say', section: 'board', ref: null, title: '', body: '', touches: [], option: null,
  reply_to: null, verdict: null, read: false, answered: null, label: '', intent: '', created_at: '2026-11-29T10:00:00Z', ...over,
})

const point = (ref: string, state: Point['state']): Point => ({
  ref, label: ref === 'Q-1' ? '1a' : '2', kind: 'question', section: 'backend', title: `Point ${ref}`, question: '?', context: '',
  options: [], requirements: [], state, answer: null, resolved_by: null, heard: null, withdrawal: null, settled_before: [], withdrawn_reason: null, content_hash: 'h', created_at: '',
})

function desk(over: Partial<Desk> = {}): Desk {
  return {
    sections: [], points: [point('Q-1', 'open'), point('Q-2', 'resolved')], entries: [], figures: [], messages: [], criteria: [],
    counts: { decisions: 0, open_points: 1, scope_questions: 0, gaps: 0, covered: 0, total: 0, to_confirm: 0, needs_you: 0 },
    agent: 'waiting_for_you', activity: { state: 'idle', on: null, queue: [], listening_at: null, listening: true }, closes: [], ...over,
  } as Desk
}

function pkg(): Package {
  return {
    session: { slug: 'dev-1290', title: 'Snooze', source_kind: 'ticket', source_ref: 'DEV-1290', source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [
      { ref: 'R-1', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'Comes back next round', revision: 1, withdrawn_reason: null, status: 'confirmed', content_hash: 'r1', amendments: [] },
      { ref: 'R-2', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'Shows who snoozed it', revision: 1, withdrawn_reason: null, status: 'confirmed', content_hash: 'r2', amendments: [] },
    ],
    sheets: [],
    decisions: [
      { ref: 'D-1', title: 'Where the window ends', context: '', chosen: { label: 'B', summary: '', rejected_reason: null }, rejected: [], supersedes: null, superseded_by: null, withdrawn_reason: null, links: [], status: 'proposed', content_hash: 'd1', confirmed_at: null, last_confirmed_at: null, changed: [] },
      { ref: 'D-2', title: 'Who can snooze', context: '', chosen: { label: 'A', summary: '', rejected_reason: null }, rejected: [], supersedes: null, superseded_by: null, withdrawn_reason: null, links: [], status: 'needs_reconfirm', content_hash: 'd2', confirmed_at: null, last_confirmed_at: null, changed: [] },
      { ref: 'D-3', title: 'Done', context: '', chosen: { label: 'A', summary: '', rejected_reason: null }, rejected: [], supersedes: null, superseded_by: null, withdrawn_reason: null, links: [], status: 'confirmed', content_hash: 'd3', confirmed_at: null, last_confirmed_at: null, changed: [] },
    ],
    coverage: { total: 2, covered: 1, proposed: 0, needs_reconfirm: 0, gaps: ['R-2'] },
  } as unknown as Package
}

describe('closing a session out', () => {
  it('lists an answered point that the agent asks to withdraw, and no other answered one', () => {
    const asked = { ...point('Q-3', 'answered'), withdrawal: { id: 1, reason: 'Out of scope', at: '' } }
    const d = desk({ points: [point('Q-2', 'answered'), asked] })
    expect(unfinished(d, pkg()).filter(i => i.point).map(i => i.ref)).toEqual(['Q-3'])
  })
  it('lists the unconfirmed, the ones to reconfirm, the open points and the gaps', () => {
    const left = unfinished(desk(), pkg())
    expect(left.map(i => `${i.why}:${i.ref}`)).toEqual(['unconfirmed:D-1', 'needs reconfirm:D-2', 'open point:Q-1', 'gap:R-2'])
    expect(left.find(i => i.ref === 'Q-1')).toMatchObject({ point: true, section: 'backend', text: '1a: Point Q-1' })
    expect(left.find(i => i.ref === 'R-2')).toMatchObject({ point: false, section: 'requirements', text: 'Shows who snoozed it' })
  })

  it('says what is left on the Close button, and the outcome when nothing is', () => {
    const left = unfinished(desk(), pkg())
    expect(closeLabel(left, 'shipped')).toBe('Close with 2 unconfirmed, 1 open point, 1 gap')
    expect(closeLabel(left.slice(0, 2), 'dropped')).toBe('Close with 2 unconfirmed')
    expect(closeLabel([], 'shipped')).toBe('Close as Shipped')
    expect(closeLabel([], 'dropped')).toBe('Close as Dropped')
  })

  it('reads the closed banner line with its outcome, date and note', () => {
    expect(closedLine({ at: '2026-11-29T10:00:00Z', outcome: 'shipped', note: 'PR #18 merged' })).toBe('Closed · Shipped · 29 Nov · PR #18 merged')
    expect(closedLine({ at: '2026-11-29T10:00:00Z', outcome: 'dropped', note: '' })).toBe('Closed · Dropped · 29 Nov')
  })

  it('shows the agent\'s suggestion until the session is closed or reopened after it', () => {
    const m = msg({ id: 7, intent: 'suggest_close', option: 'shipped', body: 'PR #18 merged', created_at: '2026-11-29T10:00:00Z' })
    expect(suggestion(desk({ messages: [m] }), null)).toMatchObject({ outcome: 'shipped', reason: 'PR #18 merged' })
    expect(suggestion(desk({ messages: [m] }), { at: '2026-11-29T11:00:00Z', outcome: 'shipped', note: '' })).toBeNull()
    const reopened = desk({ messages: [m], closes: [
      { event: 'closed', outcome: 'dropped', note: '', by: 'dev', at: '2026-11-29T11:00:00Z' },
      { event: 'reopened', outcome: null, note: '', by: 'dev', at: '2026-11-29T12:00:00Z' },
    ] })
    expect(suggestion(reopened, null)).toBeNull()
    expect(suggestion(desk({ messages: [msg({ body: 'just a message' })] }), null)).toBeNull()
  })
})

describe('the home page', () => {
  const row = (slug: string, ref: string | null, closed: SessionSummary['closed'] = null): SessionSummary => ({
    slug, title: `Title of ${slug}`, source_kind: ref ? 'ticket' : 'idea', source_ref: ref, source_text: '', tier: 'full', state: 'open',
    created_at: '', updated_at: '', closed, pr_url: null, coverage: { total: 0, covered: 0, proposed: 0, needs_reconfirm: 0, gaps: [] } as SessionSummary['coverage'],
    sheets: 0, decisions: 0, open_points: 0, needs_you: 0,
  })
  const all = [
    row('dev-1290-snooze', 'DEV-1290', { at: '2026-11-20T00:00:00Z', outcome: 'shipped', note: 'merged with the round fix' }),
    row('dev-4272-kitchen', 'DEV-4272'),
    row('idea-offline', null, { at: '2026-11-28T00:00:00Z', outcome: 'dropped', note: '' }),
  ]

  it('puts open sessions in Active and closed ones in Closed, newest close first', () => {
    const t = homeTabs(all, '')
    expect(t.active.map(s => s.slug)).toEqual(['dev-4272-kitchen'])
    expect(t.closed.map(s => s.slug)).toEqual(['idea-offline', 'dev-1290-snooze'])
  })

  it('finds a closed session by its ticket, its slug or its close note', () => {
    expect(homeTabs(all, 'dev-1290').closed.map(s => s.slug)).toEqual(['dev-1290-snooze'])
    expect(homeTabs(all, 'DEV-1290').active).toEqual([])
    expect(matches(all[0]!, 'round fix')).toBe(true)
    expect(matches(all[2]!, 'offline')).toBe(true)
    expect(matches(all[1]!, 'snooze')).toBe(false)
  })
})

describe('the PR link', () => {
  it('names a pull request by its number and repository', () => {
    expect(prLabel('https://github.com/example/desk/pull/18')).toBe('PR #18')
    expect(prRepo('https://github.com/example/desk/pull/18')).toBe('example/desk')
    expect(prLabel('https://gitlab.example.com/a/b/-/merge_requests/4')).toBe('PR #4')
  })

  it('only ever opens an https link', () => {
    expect(safePr('https://github.com/example/desk/pull/18')).toBe('https://github.com/example/desk/pull/18')
    expect(safePr('javascript:alert(1)')).toBeNull()
    expect(safePr('http://example.com/pull/1')).toBeNull()
    expect(safePr(null)).toBeNull()
  })
})
