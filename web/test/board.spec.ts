import { describe, expect, it } from 'vitest'

import { boardTiles, bullets, firstSection, pointsFor, threadFor } from '../app/utils/board'
import { navStat } from '../app/utils/words'
import type { Desk, Message, Package, Point, SectionView } from '../app/utils/types'

const SECTIONS: [SectionView['key'], string, SectionView['group']][] = [
  ['problem', 'Problem', 'top'], ['today', 'How it works today', 'top'], ['frontend', 'Front end', 'shape'],
  ['backend', 'Back end', 'shape'], ['data', 'Data', 'shape'], ['workflows', 'Workflows', 'shape'],
  ['requirements', 'Requirements', 'top'], ['decisions', 'Decisions', 'top'], ['plan', 'Plan & dependencies', 'top'], ['delivery', 'Delivery', 'top'],
]

function point(ref: string, section: Point['section'], state: Point['state'] = 'open', kind: Point['kind'] = 'question'): Point {
  return {
    ref, label: ref.slice(2), kind, section, title: `Title ${ref}`, question: `Question ${ref}?`, context: '',
    options: [{ label: 'A', title: 'a', summary: '', cost: '', undo: '' }, { label: 'B', title: 'b', summary: '', cost: '', undo: '' }],
    requirements: [], state, answer: null, resolved_by: state === 'resolved' ? 'D-1' : null, heard: null, withdrawal: null, settled_before: [], withdrawn_reason: null, content_hash: 'h', created_at: '',
  }
}

function msg(id: number, over: Partial<Message>): Message {
  return { id, author: 'agent', kind: 'say', section: 'board', ref: null, title: '', body: '', touches: [], option: null, reply_to: null, verdict: null, read: false, answered: null, label: '', intent: '', created_at: '', ...over }
}

function desk(): Desk {
  return {
    sections: SECTIONS.map(([key, label, group]) => ({ key, label, group, hidden: key === 'workflows', template: 'notes', template_picked: false, heading: '', intro: '', summary: '' })),
    points: [point('Q-1', 'backend'), point('Q-2', 'backend', 'answered'), point('Q-3', 'frontend', 'open', 'scope'), point('Q-4', 'data', 'resolved')],
    entries: [
      { ref: 'E-1', section: 'frontend', kind: 'state', text: 'Lays out for this screen', detail: 'Ada, 4 Nov', tag: 'agreed', point: null, withdrawn_reason: null, created_at: '' },
      { ref: 'E-2', section: 'frontend', kind: 'state', text: 'The note box refuses while closed', detail: 'opening hours', tag: 'gap', point: null, withdrawn_reason: null, created_at: '' },
      { ref: 'E-3', section: 'problem', kind: 'note', text: 'The tablet shows a photo of the paper board', detail: '', tag: '', point: null, withdrawn_reason: null, created_at: '' },
    ],
    figures: [],
    messages: [
      msg(1, { body: 'Four open points need you.' }),
      msg(2, { section: 'backend', body: 'On 1b' }),
      msg(3, { section: 'backend', ref: 'Q-1', body: 'About Q-1' }),
      msg(4, { kind: 'proposal', section: 'requirements', title: 'Raise these three' }),
      msg(5, { author: 'developer', kind: 'reply', section: 'requirements', reply_to: 4, verdict: 'accept' }),
    ],
    criteria: [
      { ref: 'R-1', state: 'covered', where: [{ ref: 'D-1', title: 'x' }] },
      { ref: 'R-2', state: 'open', where: [{ ref: 'Q-1', title: 'Title Q-1' }] },
      { ref: 'R-3', state: 'gap', where: [] },
    ],
    counts: { decisions: 1, open_points: 2, scope_questions: 1, gaps: 1, covered: 1, total: 3, to_confirm: 0, needs_you: 2 },
    agent: 'waiting_for_you',
    activity: { state: 'idle', on: null, queue: [], listening_at: null, listening: true },
    closes: [],
  }
}

function pkg(): Package {
  return {
    session: { slug: 'dev-4272', title: 'Kitchen orders as a list of cards', source_kind: 'ticket', source_ref: 'DEV-4272', source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [
      { ref: 'R-1', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'Fits a narrow tablet', revision: 1, withdrawn_reason: null, amendments: [], status: 'proposed', original_text: null, content_hash: 'h', last_confirmed_at: null, changed: [] },
      { ref: 'R-2', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'Order within 2 s', revision: 1, withdrawn_reason: null, amendments: [], status: 'proposed', original_text: null, content_hash: 'h', last_confirmed_at: null, changed: [] },
      { ref: 'R-3', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'A note sent from here arrives once', revision: 1, withdrawn_reason: null, amendments: [], status: 'proposed', original_text: null, content_hash: 'h', last_confirmed_at: null, changed: [] },
    ],
    sheets: [],
    decisions: [{ ref: 'D-1', title: 'Answer at the counter', context: '', chosen: { label: 'One place to answer', summary: '', rejected_reason: null }, rejected: [], supersedes: null, superseded_by: null, withdrawn_reason: null, links: [], status: 'proposed', content_hash: 'h', confirmed_at: null, last_confirmed_at: null, changed: [], created_at: '' }],
    coverage: { total: 3, covered: 1, gaps: ['R-2', 'R-3'], proposed: 4, needs_reconfirm: 0 },
  }
}

describe('the board', () => {
  it('has one tile per visible section, and none for a hidden one', () => {
    const keys = boardTiles(desk(), pkg()).map(t => t.key)
    expect(keys).toHaveLength(9)
    expect(keys).not.toContain('workflows')
  })

  it('lists a shape section\'s real open points and its open or gap states', () => {
    const fe = boardTiles(desk(), pkg()).find(t => t.key === 'frontend')!
    expect(fe.lines.map(l => l.text)).toEqual(['2 states: 1 agreed.', '3: Title Q-3', 'The note box refuses while closed'])
    const be = boardTiles(desk(), pkg()).find(t => t.key === 'backend')!
    expect(be.badges).toEqual([{ text: '2 open points', tone: 'open' }])
  })

  it('shows requirements as covered, open and gaps, naming each gap', () => {
    const r = boardTiles(desk(), pkg()).find(t => t.key === 'requirements')!
    expect(r.lines[0]!.text).toBe('3 criteria: 1 covered, 1 open, 1 gap.')
    expect(r.lines).toContainEqual({ text: 'Gap: A note sent from here arrives once', tone: 'gap', ref: 'R-3' })
    expect(r.badges.map(b => b.text)).toEqual(['3 to confirm', '1 gap', '1 open'])
  })

  it('lists decisions with their chosen option', () => {
    const d = boardTiles(desk(), pkg()).find(t => t.key === 'decisions')!
    expect(d.lines[0]).toEqual({ text: 'Answer at the counter: One place to answer', tone: 'open', ref: 'D-1', waiting: true })
  })

  it('says a section is empty rather than inventing content', () => {
    const plan = boardTiles(desk(), pkg()).find(t => t.key === 'plan')!
    expect(plan.lines).toEqual([])
    expect(plan.badges).toEqual([{ text: 'empty', tone: 'muted' }])
  })
})

describe('open counts', () => {
  it('a shape tile\'s open count counts open points, not entries', () => {
    const d = desk()
    // Data: one open point and two notes tagged open. Round 5 showed "2 open" here.
    d.points.push(point('Q-5', 'data'))
    d.entries.push(
      { ref: 'E-8', section: 'data', kind: 'note', text: 'The order number restarts at 0', detail: '', tag: 'open', point: null, withdrawn_reason: null, created_at: '' },
      { ref: 'E-9', section: 'data', kind: 'note', text: 'Since you looked', detail: '', tag: 'open', point: null, withdrawn_reason: null, created_at: '' },
    )
    const data = boardTiles(d, pkg()).find(t => t.key === 'data')!
    expect(data.badges).toEqual([{ text: '1 open point', tone: 'open' }])
    expect(navStat(d, pkg(), 'data').text).toBe('1 open point')
  })

  it('shows gaps as their own badge', () => {
    const fe = boardTiles(desk(), pkg()).find(t => t.key === 'frontend')!
    expect(fe.badges).toEqual([{ text: '1 open point', tone: 'open' }, { text: '1 gap', tone: 'gap' }])
  })
})

describe('the section nav', () => {
  it('says the most pressing thing on each page in words, never "N items"', () => {
    expect(navStat(desk(), pkg(), 'frontend')).toMatchObject({ text: '1 open point', tone: 'open', all: ['1 open point', '1 gap'] })
    expect(navStat(desk(), pkg(), 'requirements')).toMatchObject({ text: '3 to confirm', tone: 'open' })
    expect(navStat(desk(), pkg(), 'decisions')).toMatchObject({ text: '1 to confirm', tone: 'open' })
    expect(navStat(desk(), pkg(), 'data')).toMatchObject({ text: 'empty', tone: 'muted' })
    expect(navStat(desk(), pkg(), 'problem')).toMatchObject({ text: '1 note', tone: 'muted' })
  })

  it('opens the workbook on the first visible section', () => {
    const d = desk()
    d.sections[0]!.hidden = true
    expect(firstSection(d)).toBe('today')
  })
})

describe('threads', () => {
  it('ties messages to the board, a section, or one open point', () => {
    const m = desk().messages
    expect(threadFor(m, { kind: 'board' }).map(x => x.id)).toEqual([1, 4, 5])
    expect(threadFor(m, { kind: 'section', key: 'backend' }).map(x => x.id)).toEqual([2])
    expect(threadFor(m, { kind: 'point', ref: 'Q-1' }).map(x => x.id)).toEqual([3])
  })

  it('shows only open and answered points in a panel, but any point in its own thread', () => {
    const d = desk()
    expect(pointsFor(d, { kind: 'board' }).map(p => p.ref)).toEqual(['Q-1', 'Q-2', 'Q-3'])
    expect(pointsFor(d, { kind: 'section', key: 'data' })).toEqual([])
    expect(pointsFor(d, { kind: 'point', ref: 'Q-4' }).map(p => p.ref)).toEqual(['Q-4'])
  })
})

describe('option tables', () => {
  it('reads cost notes one point per line', () => {
    expect(bullets('- Send every order whole\n• Repeats the dishes\n\n')).toEqual(['Send every order whole', 'Repeats the dishes'])
  })
})
