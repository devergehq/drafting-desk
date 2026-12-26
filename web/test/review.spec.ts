import { describe, expect, it } from 'vitest'

import { boardTiles, capLines, TILE_LINES } from '../app/utils/board'
import { wordDiff } from '../app/utils/diff'
import { causeText, groupReview, reliance, reviewItems, stepsLine, toConfirmIn } from '../app/utils/review'
import type { ReviewItem } from '../app/utils/review'
import type { AmendedCause } from '../app/utils/types'
import type { Decision, Desk, Package, SectionView } from '../app/utils/types'
import { fit, MAX_SCALE, MIN_SCALE, pan, zoomAt } from '../app/utils/zoom'

const SECTIONS: [SectionView['key'], string, SectionView['group']][] = [
  ['problem', 'Problem', 'top'], ['today', 'How it works today', 'top'], ['backend', 'Back end', 'shape'],
  ['requirements', 'Requirements', 'top'], ['decisions', 'Decisions', 'top'],
]

function desk(): Desk {
  return {
    sections: SECTIONS.map(([key, label, group]) => ({ key, label, group, hidden: false, template: 'notes', template_picked: false, heading: '', intro: '', summary: '' })),
    points: [], entries: [], figures: [], messages: [], criteria: [],
    counts: { decisions: 0, open_points: 0, scope_questions: 0, gaps: 0, covered: 0, total: 0, to_confirm: 0, needs_you: 0 },
    agent: 'waiting_for_you',
    activity: { state: 'idle', on: null, queue: [], listening_at: null, listening: true },
    closes: [],
  }
}

function decision(n: number, status: Decision['status'], over: Partial<Decision> = {}): Decision {
  return {
    ref: `D-${n}`, title: `Decision ${n}`, context: '', chosen: { label: 'B', summary: '', rejected_reason: null }, rejected: [],
    supersedes: null, superseded_by: null, withdrawn_reason: null, links: [{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 1 }],
    status, content_hash: `h${n}`, confirmed_at: null, last_confirmed_at: null, changed: [], created_at: '', ...over,
  }
}

/** 24 decisions at the scale of a real session: 17 confirmed, 2 superseded, 3 proposed, 2 back. */
function pkg(): Package {
  const decisions: Decision[] = []
  for (let n = 1; n <= 24; n++) {
    const status = [22, 23, 24].includes(n) ? 'proposed' : [13, 15].includes(n) ? 'needs_reconfirm' : [2, 19].includes(n) ? 'superseded' : 'confirmed'
    decisions.push(decision(n, status, status === 'needs_reconfirm'
      ? { last_confirmed_at: '2026-11-27T09:00:00Z', changed: [{ kind: 'amended', requirement: 'R-1', previous_text: 'Syncs hourly', new_text: 'Syncs every 15 minutes', reason: 'Field teams asked', at: '2026-11-28T10:00:00Z', steps: [{ at: '2026-11-28T10:00:00Z', reason: 'Field teams asked', previous_text: 'Syncs hourly', new_text: 'Syncs every 15 minutes' }], role: 'satisfies', rationale: 'the sync loop' }] }
      : {}))
  }
  return {
    session: { slug: 's', title: 'Offline field notes', source_kind: 'idea', source_ref: null, source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [
      { ref: 'R-1', kind: 'criterion', origin: 'ticket', source_quote: null, text: 'Syncs every 15 minutes', revision: 2, withdrawn_reason: null, amendments: [], status: 'confirmed', original_text: 'Syncs hourly', content_hash: 'r1', last_confirmed_at: null, changed: [] },
    ],
    sheets: [
      { ref: 'S-1', kind: 'sequence', title: 'Sync loop', body: '', mermaid: 'x', revision: 2, author: 'agent', supersedes: null, superseded_by: null, withdrawn_reason: null, section: 'backend', links: [], status: 'needs_reconfirm', content_hash: 's1', confirmed_at: null, last_confirmed_at: '2026-11-27T09:00:00Z', changed: [{ kind: 'revised', revision: 2, at: '2026-11-28T11:00:00Z' }] },
    ],
    decisions,
    coverage: { total: 1, covered: 1, gaps: [], proposed: 3, needs_reconfirm: 3 },
  }
}

describe('review and confirm', () => {
  it('lists every item waiting, requirements and sheets before decisions', () => {
    expect(reviewItems(pkg()).map(i => i.ref)).toEqual(['S-1', 'D-13', 'D-15', 'D-22', 'D-23', 'D-24'])
  })

  it('places each item on the page it lives on', () => {
    const where = Object.fromEntries(reviewItems(pkg()).map(i => [i.ref, i.section]))
    expect(where['S-1']).toBe('backend')
    expect(where['D-13']).toBe('decisions')
    expect(toConfirmIn(pkg(), 'decisions')).toBe(5)
    expect(toConfirmIn(pkg(), 'backend')).toBe(1)
  })

  it('says the agent revised a sheet, and when', () => {
    const s1 = reviewItems(pkg()).find(i => i.ref === 'S-1')!
    expect(causeText(s1.changed[0] as never, s1)).toBe('The agent revised this sheet on 28 Nov (now r2)')
  })

  it('says when the record cannot tell', () => {
    const item = { kind: 'Decision' as const, last_confirmed_at: '2026-11-27T09:00:00Z' }
    expect(causeText({ kind: 'linked', requirement: 'R-4', at: '2026-11-28T09:00:00Z', role: 'satisfies', rationale: '' }, item)).toBe('Now also answers R-4, linked on 28 Nov')
    expect(causeText({ kind: 'unknown' }, item)).toBe('Changed since you confirmed it on 27 Nov; the record does not say what')
    expect(causeText({ kind: 'revised', revision: 3, at: null }, item)).toContain('did not record when')
  })
})

describe('why an item relies on a changed requirement', () => {
  it('quotes the item\'s own link reason', () => {
    expect(reliance({ requirement: 'R-9', role: 'satisfies', rationale: 'geo from viewer headers; IP never stored' }, 'Sheet'))
      .toBe('This sheet relies on R-9 for: geo from viewer headers; IP never stored')
  })

  it('says so when the link has no reason', () => {
    expect(reliance({ requirement: 'R-9', role: 'satisfies', rationale: '  ' }, 'Decision')).toBe('Linked to R-9 (no reason recorded)')
  })

  it('names every amendment since the last confirm, with its date', () => {
    const c: AmendedCause = {
      kind: 'amended', requirement: 'R-9', previous_text: 'a', new_text: 'c', reason: 'second', at: '2026-11-29T00:49:00Z',
      steps: [{ at: '2026-11-27T10:00:00Z', reason: 'keyed id', previous_text: 'a', new_text: 'b' }, { at: '2026-11-29T00:49:00Z', reason: 'leads via visitor', previous_text: 'b', new_text: 'c' }],
      role: null, rationale: '',
    }
    expect(stepsLine(c)).toBe('Amended 27 Nov: keyed id · amended 29 Nov: leads via visitor')
  })
})

describe('the word diff', () => {
  it('marks only the words that changed', () => {
    expect(wordDiff('network id on every event and lead', 'network id on every event; leads get it through visitor_id')).toEqual([
      { op: 'same', text: 'network id on every event' },
      { op: 'del', text: ' and lead' },
      { op: 'add', text: '; leads get it through visitor_id' },
    ])
  })

  it('joins back to each side exactly', () => {
    const a = 'IP is used only for state and city, never stored'
    const b = 'IP is used only for state, city and region, never read or stored'
    const parts = wordDiff(a, b)
    expect(parts.filter(p => p.op !== 'add').map(p => p.text).join('')).toBe(a)
    expect(parts.filter(p => p.op !== 'del').map(p => p.text).join('')).toBe(b)
    expect(parts.filter(p => p.op === 'same').map(p => p.text).join('')).toContain('IP is used only for state')
  })

  it('leaves unchanged text alone', () => {
    expect(wordDiff('same words', 'same words')).toEqual([{ op: 'same', text: 'same words' }])
  })
})

describe('grouping by cause', () => {
  const change = (rationale: string, previous = 'old'): AmendedCause => ({
    kind: 'amended', requirement: 'R-9', previous_text: previous, new_text: 'new', reason: 'r', at: '2026-11-29T00:49:00Z',
    steps: [], role: 'satisfies', rationale,
  })
  const item = (ref: string, kind: ReviewItem['kind'], changed: ReviewItem['changed'], status: ReviewItem['status'] = 'needs_reconfirm'): ReviewItem => ({
    ref, hash: ref, kind, text: ref, section: kind === 'Requirement' ? 'requirements' : 'decisions', status, links: [], changed, last_confirmed_at: '2026-11-27T00:00:00Z',
  })
  const items = [
    item('R-9', 'Requirement', [{ ...change(''), role: null }]),
    item('S-2', 'Sheet', [change('geo from headers'), { kind: 'revised', revision: 2, at: '2026-11-29T01:00:00Z' }]),
    item('D-13', 'Decision', [change('keyed network id')]),
    item('D-15', 'Decision', [change(''), { kind: 'linked', requirement: 'R-1', at: '2026-11-29T01:00:00Z', role: 'satisfies', rationale: '' }]),
    item('D-22', 'Decision', [], 'proposed'),
  ]

  it('shows one change once, with the requirement on top and its dependents under it', () => {
    const blocks = groupReview(items)
    expect(blocks.map(b => b.kind === 'group' ? `group ${b.requirement}` : b.item.ref)).toEqual(['group R-9', 'D-22'])
    const g = blocks[0] as Extract<ReturnType<typeof groupReview>[number], { kind: 'group' }>
    expect(g.head?.ref).toBe('R-9')
    expect(g.dependents.map(d => d.item.ref)).toEqual(['S-2', 'D-13', 'D-15'])
  })

  it('keeps each dependent\'s own reason and its other causes', () => {
    const g = groupReview(items)[0] as Extract<ReturnType<typeof groupReview>[number], { kind: 'group' }>
    expect(g.dependents.map(d => d.cause.rationale)).toEqual(['geo from headers', 'keyed network id', ''])
    expect(g.dependents[0]!.others.map(c => c.kind)).toEqual(['revised'])
    expect(g.dependents[2]!.others.map(c => c.kind)).toEqual(['linked'])
  })

  it('shows a header for the change when the requirement is already confirmed', () => {
    const g = groupReview(items.slice(1))[0] as Extract<ReturnType<typeof groupReview>[number], { kind: 'group' }>
    expect(g.head).toBeNull()
    expect(g.dependents).toHaveLength(3)
  })

  it('leaves an item with an independent cause as its own row', () => {
    const solo = item('S-5', 'Sheet', [{ kind: 'revised', revision: 3, at: '2026-11-29T01:00:00Z' }])
    expect(groupReview([solo])).toEqual([{ kind: 'item', item: solo }])
  })
})

describe('board tiles at scale', () => {
  it('caps a tile at a fixed number of lines and counts the rest', () => {
    const t = boardTiles(desk(), pkg()).find(x => x.key === 'decisions')!
    expect(t.lines).toHaveLength(TILE_LINES)
    expect(t.more).toBe(22 - TILE_LINES + 0)
  })

  it('puts unconfirmed items first on a tile', () => {
    const t = boardTiles(desk(), pkg()).find(x => x.key === 'decisions')!
    expect(t.lines.slice(0, 5).map(l => l.ref)).toEqual(['D-13', 'D-15', 'D-22', 'D-23', 'D-24'])
  })

  it('shows each section\'s own "to confirm" count first among its badges', () => {
    const tiles = boardTiles(desk(), pkg())
    expect(tiles.find(x => x.key === 'decisions')!.badges[0]).toEqual({ text: '5 to confirm', tone: 'open' })
    expect(tiles.find(x => x.key === 'backend')!.badges[0]).toEqual({ text: '1 to confirm', tone: 'open' })
    expect(tiles.find(x => x.key === 'problem')!.badges.map(b => b.text)).not.toContain('to confirm')
  })

  it('leaves a short list whole', () => {
    expect(capLines([{ text: 'a', tone: 'muted' }, { text: 'b', tone: 'open', waiting: true }])).toEqual({ lines: [{ text: 'b', tone: 'open', waiting: true }, { text: 'a', tone: 'muted' }], more: 0 })
  })
})

describe('the full-screen diagram', () => {
  it('fits a drawing in the stage, centred', () => {
    const v = fit({ w: 1000, h: 500 }, { w: 1064, h: 800 })
    expect(v.scale).toBe(1)
    expect(v.x).toBe(32)
    expect(v.y).toBe(150)
  })

  it('zooms around the pointer, keeping that point still', () => {
    const v = zoomAt({ x: 0, y: 0, scale: 1 }, 2, 100, 50)
    // The drawing point under the pointer was (100, 50) and still is.
    expect((100 - v.x) / v.scale).toBe(100)
    expect((50 - v.y) / v.scale).toBe(50)
    expect(v.scale).toBe(2)
  })

  it('never zooms past its limits', () => {
    expect(zoomAt({ x: 0, y: 0, scale: 1 }, 1000, 0, 0).scale).toBe(MAX_SCALE)
    expect(zoomAt({ x: 0, y: 0, scale: 1 }, 0.0001, 0, 0).scale).toBe(MIN_SCALE)
  })

  it('pans by the drag distance', () => {
    expect(pan({ x: 10, y: 10, scale: 3 }, 5, -4)).toEqual({ x: 15, y: 6, scale: 3 })
  })
})
