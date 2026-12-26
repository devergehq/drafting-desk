import { describe, expect, it } from 'vitest'

import { boardTiles } from '../app/utils/board'
import { confirmPlan, decisionGroups, decisionHistory, listedItems, shortCause, stepRef, tabCounts } from '../app/utils/decisions'
import type { Decision, Desk, Message, Package, Point, Requirement, SectionView } from '../app/utils/types'
import { codeRefs, isCodeRef, messageLabel, navStat, plainNotes, pointFigures } from '../app/utils/words'

const NOW = new Date('2026-11-29T12:00:00Z')

const SECTIONS: [SectionView['key'], string, SectionView['group']][] = [
  ['problem', 'Problem', 'top'], ['frontend', 'Front end', 'shape'], ['backend', 'Back end', 'shape'],
  ['requirements', 'Requirements', 'top'], ['decisions', 'Decisions', 'top'], ['plan', 'Plan & dependencies', 'top'],
]

function point(n: number, answeredAt: string | null, resolvedBy: string | null, section: Point['section'] = 'backend'): Point {
  return {
    ref: `Q-${n}`, label: String(n), kind: 'question', section, title: `Point ${n}`, question: `Point ${n}?`, context: '',
    options: [{ label: 'A', title: 'a', summary: '', cost: '', undo: '' }, { label: 'B', title: 'b', summary: '', cost: '', undo: '' }],
    requirements: [], state: resolvedBy ? 'resolved' : answeredAt ? 'answered' : 'open',
    answer: answeredAt ? { option: 'B', note: '', at: answeredAt, heard: null } : null, resolved_by: resolvedBy, heard: null, withdrawal: null, settled_before: [], withdrawn_reason: null, content_hash: 'h', created_at: '',
  }
}

function msg(id: number, over: Partial<Message>): Message {
  return { id, author: 'agent', kind: 'say', section: 'backend', ref: null, title: '', body: '', touches: [], option: null, reply_to: null, verdict: null, read: true, answered: null, label: '', intent: '', created_at: '2026-11-29T10:00:00Z', ...over }
}

function desk(): Desk {
  return {
    sections: SECTIONS.map(([key, label, group]) => ({ key, label, group, hidden: false, template: 'notes', template_picked: false, heading: '', intro: '', summary: '' })),
    points: [point(6, '2026-11-29T09:00:00Z', 'D-24'), point(7, '2026-11-13T09:00:00Z', 'D-1'), point(8, null, null, 'frontend')],
    entries: [], figures: [], messages: [], criteria: [],
    counts: { decisions: 0, open_points: 1, scope_questions: 0, gaps: 0, covered: 0, total: 0, to_confirm: 0, needs_you: 0 },
    agent: 'waiting_for_you',
    activity: { state: 'idle', on: null, queue: [], listening_at: null, listening: true },
    closes: [],
  }
}

function req(n: number, status: Requirement['status']): Requirement {
  return { ref: `R-${n}`, kind: 'criterion', origin: 'ticket', source_quote: null, text: `Req ${n}`, revision: 1, withdrawn_reason: null, amendments: [], status, original_text: null, content_hash: `r${n}`, last_confirmed_at: null, changed: [] }
}

function decision(n: number, status: Decision['status'], over: Partial<Decision> = {}): Decision {
  return {
    ref: `D-${n}`, title: `Decision ${n}`, context: '', chosen: { label: 'B', summary: '', rejected_reason: null }, rejected: [],
    supersedes: null, superseded_by: null, withdrawn_reason: null, links: [{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 1 }],
    status, content_hash: `h${n}`, confirmed_at: status === 'confirmed' ? '2026-11-25T09:00:00Z' : null, last_confirmed_at: null, changed: [],
    created_at: '2026-11-22T09:00:00Z', ...over,
  }
}

const twice = {
  kind: 'amended' as const, requirement: 'R-11', previous_text: 'within 10 s', new_text: 'within 5 s', reason: 'no blank screen', at: '2026-11-29T00:49:00Z',
  steps: [
    { at: '2026-11-27T09:00:00Z', reason: 'relay tests', previous_text: 'a', new_text: 'within 10 s' },
    { at: '2026-11-29T00:49:00Z', reason: 'no blank screen', previous_text: 'within 10 s', new_text: 'within 5 s' },
  ],
  role: 'satisfies' as const, rationale: 'the number must survive a lost network',
}

function pkg(): Package {
  return {
    session: { slug: 's', title: 'Kitchen orders', source_kind: 'ticket', source_ref: 'DEV-4272', source_text: 'Two counters.', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [req(1, 'confirmed'), { ...req(11, 'needs_reconfirm'), changed: [twice] }],
    sheets: [],
    decisions: [
      decision(1, 'proposed', { created_at: '2026-11-13T10:00:00Z' }),
      decision(2, 'superseded', { superseded_by: 'D-24' }),
      decision(3, 'confirmed'),
      decision(13, 'needs_reconfirm', { last_confirmed_at: '2026-11-25T09:00:00Z', changed: [twice], links: [{ requirement: 'R-11', role: 'satisfies', rationale: 'the number must survive a lost network', requirement_revision: 2 }] }),
      decision(15, 'needs_reconfirm', { last_confirmed_at: '2026-11-25T09:00:00Z', changed: [{ kind: 'linked', requirement: 'R-1', at: '2026-11-29T01:00:00Z', role: 'satisfies', rationale: '' }] }),
      decision(23, 'proposed', { created_at: '2026-11-29T10:00:00Z' }),
      decision(24, 'proposed', { created_at: '2026-11-29T10:00:00Z', supersedes: 'D-2' }),
    ],
    coverage: { total: 2, covered: 2, gaps: [], proposed: 3, needs_reconfirm: 3 },
  }
}

describe('the decisions list', () => {
  it('counts each tab: needs you, confirmed, superseded and all', () => {
    expect(tabCounts(pkg())).toEqual({ needs: 5, confirmed: 1, superseded: 1, all: 7 })
  })

  it('groups what needs you by why: changed, written up from your choices by day, then the agent\'s own', () => {
    const g = decisionGroups(pkg(), desk(), 'needs', NOW)
    expect(g.map(x => [x.title, x.rows.map(r => r.ref)])).toEqual([
      ['Back because something changed', ['D-13', 'D-15']],
      ['Written up from your 13 Nov choices', ['D-1']],
      ['Written up from today\'s choices', ['D-24']],
      ['Proposed by the agent', ['D-23']],
    ])
  })

  it('says on each row why it is there', () => {
    const rows = decisionGroups(pkg(), desk(), 'needs', NOW).flatMap(g => g.rows)
    const sub = (r: string) => rows.find(x => x.ref === r)!.sub
    expect(sub('D-13')).toBe('R-11 changed twice since you confirmed')
    expect(sub('D-15')).toBe('now also answers R-1 (linked 29 Nov)')
    expect(sub('D-24')).toBe('your choice on 6 · today')
    expect(sub('D-23')).toBe('agent wrote it up · today')
  })

  it('lists the confirmed and the superseded with what became of them', () => {
    expect(decisionGroups(pkg(), desk(), 'confirmed', NOW)[0]!.rows.map(r => r.sub)).toEqual(['confirmed 25 Nov'])
    expect(decisionGroups(pkg(), desk(), 'superseded', NOW)[0]!.rows.map(r => r.sub)).toEqual(['superseded by D-24'])
  })

  it('names a cause that is one of several, and an amendment made three times', () => {
    expect(shortCause([{ ...twice, steps: [...twice.steps, twice.steps[1]!] }, { kind: 'unknown' }])).toBe('R-11 changed 3 times since you confirmed +1 more')
  })

  it('moves through the list with J and K, stopping at the ends', () => {
    const refs = ['D-13', 'D-15', 'D-24']
    expect(stepRef(refs, null, 1)).toBe('D-13')
    expect(stepRef(refs, 'D-13', 1)).toBe('D-15')
    expect(stepRef(refs, 'D-24', 1)).toBe('D-24')
    expect(stepRef(refs, 'D-13', -1)).toBe('D-13')
    expect(stepRef([], 'D-1', 1)).toBeNull()
  })
})

describe('the decision detail', () => {
  const of = (ref: string) => listedItems(pkg()).find(l => l.item.ref === ref)!

  it('confirms a waiting requirement first, in the same request, and says so', () => {
    expect(confirmPlan(pkg(), of('D-13'))).toEqual({ label: 'Confirm R-11, then D-13', items: [{ ref: 'R-11', hash: 'r11' }, { ref: 'D-13', hash: 'h13' }] })
    expect(confirmPlan(pkg(), of('D-15'))).toEqual({ label: 'Confirm D-15', items: [{ ref: 'D-15', hash: 'h15' }] })
    expect(confirmPlan(pkg(), of('D-3'))).toBeNull()
  })

  it('tells the history in order: your choice, the write-up, your confirm, what changed', () => {
    expect(decisionHistory(of('D-13'), pkg(), desk()).map(e => `${e.title} | ${e.detail}`)).toEqual([
      'Agent\'s write-up | 22 Nov',
      'You confirmed | 25 Nov',
      'R-11 amended twice | 27 Nov and 29 Nov · sent back to you',
    ])
    expect(decisionHistory(of('D-24'), pkg(), desk()).map(e => e.title)).toEqual(['Your choice: B', 'Agent\'s write-up'])
    expect(decisionHistory(of('D-2'), pkg(), desk()).map(e => e.title)).toEqual(['Agent\'s write-up', 'Superseded by D-24'])
  })
})

describe('words the agent may not give', () => {
  it('a tile leads with the agent\'s summary when it set one, and reads its items when not', () => {
    const d = desk()
    const without = boardTiles(d, pkg()).find(t => t.key === 'backend')!
    expect(without.lines.some(l => l.said)).toBe(false)
    expect(without.badges).toContainEqual({ text: 'empty', tone: 'muted' })
    d.sections.find(s => s.key === 'backend')!.summary = '1a: full orders, changed lines or day sheets'
    const tile = boardTiles(d, pkg()).find(t => t.key === 'backend')!
    expect(tile.lines[0]).toEqual({ text: '1a: full orders, changed lines or day sheets', tone: 'agent', summary: true, said: true })
    expect(tile.lines.slice(1)).toEqual(without.lines)
  })

  it('the plan row says what it waits on when a plan note names another ticket', () => {
    const d = desk()
    d.entries.push({ ref: 'E-1', section: 'plan', kind: 'note', text: 'Can\'t ship before DEV-4353\'s three parts.', detail: '', tag: 'open', point: null, withdrawn_reason: null, created_at: '' })
    expect(navStat(d, pkg(), 'plan')).toMatchObject({ text: 'waits on DEV-4353', tone: 'open' })
    d.entries[0]!.text = 'Ships with DEV-4272 itself.'
    expect(navStat(d, pkg(), 'plan')).toMatchObject({ text: '1 note', tone: 'muted' })
  })

  it('a message shows the agent\'s label, else one worked out, else none', () => {
    const d = desk()
    const all = [
      msg(1, { label: 'corrected question' }),
      msg(2, { ref: 'D-24' }),
      msg(3, { ref: 'Q-6', created_at: '2026-11-29T09:30:00Z' }),
      msg(4, { author: 'developer', body: 'Why?' }),
      msg(5, { body: 'Because.' }),
      msg(6, { body: 'Unprompted.' }),
    ]
    expect(all.map(m => messageLabel(m, all, d))).toEqual(['corrected question', 'write-up', 'after your answer', '', 'reply', ''])
  })

  it('code refs come from the agent\'s notes, else from the sheet\'s text, else none', () => {
    const d = desk()
    const p = pkg()
    expect(codeRefs(d, p, 'backend')).toEqual([])
    p.sheets.push({ ref: 'S-1', kind: 'architecture', title: 'Link', body: 'The card is a button (orders.rs:120-150); see also `badges.rs:20`.', mermaid: '', revision: 1, author: 'agent', supersedes: null, superseded_by: null, withdrawn_reason: null, section: 'backend', links: [], status: 'confirmed', content_hash: 's', confirmed_at: null, last_confirmed_at: null, changed: [] })
    expect(codeRefs(d, p, 'backend').map(r => [r.at, r.note, r.from])).toEqual([['orders.rs:120-150', 'in S-1', 'sheet'], ['badges.rs:20', 'in S-1', 'sheet']])
    d.entries.push(
      { ref: 'E-1', section: 'backend', kind: 'note', text: 'kitchen/mod.rs:60-62', detail: 'no Accept on a question', tag: '', point: 'Q-6', withdrawn_reason: null, created_at: '' },
      { ref: 'E-2', section: 'backend', kind: 'note', text: 'The tablet gets its own copy', detail: '', tag: '', point: null, withdrawn_reason: null, created_at: '' },
    )
    expect(codeRefs(d, p, 'backend').map(r => [r.at, r.note, r.from, r.point])).toEqual([['kitchen/mod.rs:60-62', 'no Accept on a question', 'agent', 'Q-6']])
    expect(plainNotes(d.entries).map(e => e.ref)).toEqual(['E-2'])
    expect(['main.rs:1', 'a/b.ts:1-9'].every(isCodeRef)).toBe(true)
    expect(['main:1', 'main.rs', 'see main.rs:1', 'main.rs:1-'].some(isCodeRef)).toBe(false)
  })

  it('beside a point: the frame the agent tied to it, else its page\'s frames, said as such', () => {
    const d = desk()
    const fig = (n: number, point: string | null) => ({ ref: `F-${n}`, section: 'frontend' as const, title: `Frame ${n}`, caption: '', tag: '' as const, sha256: '', bytes: 1, withdrawn_reason: null, point })
    d.figures = [fig(1, null), fig(2, null), fig(3, null)]
    const q = d.points.find(x => x.ref === 'Q-8')!
    expect(pointFigures(d, q)).toEqual({ figures: [fig(1, null), fig(2, null)], linked: false })
    d.figures[2]!.point = 'Q-8'
    expect(pointFigures(d, q)).toEqual({ figures: [fig(3, 'Q-8')], linked: true })
    expect(pointFigures(d, d.points[0]!)).toEqual({ figures: [], linked: false })
  })
})

describe('his answer in a thread', () => {
  it('reads as picked up once a write-up resolves the point, even if inbox never marked it', async () => {
    const { readState, pointLabel } = await import('../app/utils/words')
    const d = desk()
    const answer = msg(7, { author: 'developer', kind: 'choice', ref: 'Q-6', read: false })
    expect(readState(answer, d)).toBe('picked up by the agent') // Q-6 is resolved by D-24
    expect(readState({ ...answer, ref: 'Q-8' }, d)).toBe('not read yet') // Q-8 is still open
    expect(readState({ ...answer, read: true }, d)).toBe('read by the agent')
    expect(readState(msg(8, { author: 'developer', kind: 'say', ref: 'Q-6' }), d)).toBe('read by the agent')
    expect([pointLabel('Q-6', d), pointLabel('Q-99', d), pointLabel(null, d)]).toEqual(['6', 'Q-99', ''])
  })
})
