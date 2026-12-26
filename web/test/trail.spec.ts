import { describe, expect, it } from 'vitest'

import { cardNote, clock, inFlight, liveSuccessor, stageWords, switchable, trails } from '../app/utils/trail'
import { decisionHistory, listedItems, settles } from '../app/utils/decisions'
import type { Decision, Desk, Message, Package, Point } from '../app/utils/types'

const NOW = new Date('2026-11-29T12:00:00Z')

function point(n: number, chosen: string | null, at: string, resolvedBy: string | null = null): Point {
  return {
    ref: `Q-${n}`, label: String(n), kind: 'question', section: 'backend', title: `Point ${n}`, question: `${n}?`, context: '',
    options: [{ label: 'A', title: 'Plain press', summary: '', cost: '', undo: '' }, { label: 'B', title: 'Accept this order', summary: '', cost: '', undo: '' }],
    requirements: [], state: resolvedBy ? 'resolved' : chosen ? 'answered' : 'open', answer: chosen ? { option: chosen, note: '', at, heard: null } : null,
    resolved_by: resolvedBy, heard: null, withdrawal: null, settled_before: [], withdrawn_reason: null, content_hash: `q${n}`, created_at: '',
  }
}
function decision(n: number, status: Decision['status'], over: Partial<Decision> = {}): Decision {
  return {
    ref: `D-${n}`, title: `Write-up ${n}`, context: '', chosen: { label: 'B', summary: 'Accept this order', rejected_reason: null },
    rejected: [{ label: 'A', summary: 'Plain press', rejected_reason: 'a stale tap' }], supersedes: null, superseded_by: null, withdrawn_reason: null,
    links: [], status, content_hash: `h${n}`, confirmed_at: null, last_confirmed_at: status === 'confirmed' ? '2026-11-29T11:46:00Z' : null, changed: [],
    created_at: '2026-11-29T11:44:00Z', ...over,
  }
}
function msg(id: number, over: Partial<Message>): Message {
  return { id, author: 'developer', kind: 'say', section: 'decisions', ref: null, title: '', body: '', touches: [], option: null, reply_to: null, verdict: null, read: true, answered: null, label: '', intent: '', created_at: '2026-11-29T11:50:00Z', ...over }
}
function world(): { d: Desk, p: Package } {
  const d: Desk = {
    sections: [], entries: [], figures: [], criteria: [], messages: [],
    points: [
      point(1, 'B', '2026-11-29T11:42:00Z', 'D-1'), // written up, waiting on you
      point(2, 'A', '2026-11-29T11:43:00Z'), // the agent is writing
      point(3, 'B', '2026-11-29T11:40:00Z', 'D-2'), // confirmed: done
      point(4, null, ''), // not chosen: no trail
      point(5, 'B', '2026-11-29T11:45:00Z'), // also being written
    ],
    counts: { decisions: 2, open_points: 1, scope_questions: 0, gaps: 0, covered: 0, total: 0, to_confirm: 1, needs_you: 2 },
    agent: 'working',
    activity: { state: 'working', on: { section: 'backend', ref: 'Q-2', text: 'Writing up', source: 'activity' }, queue: [], listening_at: null, listening: true },
    closes: [],
  }
  const p: Package = {
    session: { slug: 's', title: 't', source_kind: 'idea', source_ref: null, source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [], sheets: [], decisions: [decision(1, 'proposed'), decision(2, 'confirmed')],
    coverage: { total: 0, covered: 0, gaps: [], proposed: 1, needs_reconfirm: 0 },
  }
  return { d, p }
}

describe('the trail', () => {
  it('has none for an answered point that the agent asks to withdraw', () => {
    const { d, p } = world()
    d.points[1]!.withdrawal = { id: 1, reason: 'Out of scope', at: '' }
    expect(trails(d, p, NOW).map(t => t.point.ref)).toEqual(['Q-3', 'Q-1', 'Q-5'])
  })

  it('is one per answered point, in the order chosen, and none for a point not yet chosen', () => {
    const { d, p } = world()
    expect(trails(d, p, NOW).map(t => [t.point.ref, t.stage])).toEqual([['Q-3', 'done'], ['Q-1', 'waiting'], ['Q-2', 'writing'], ['Q-5', 'writing']])
    expect(inFlight(trails(d, p, NOW)).map(t => t.point.ref)).toEqual(['Q-1', 'Q-2', 'Q-5'])
  })

  it('names the owner of each stop: your choice, the agent writing, your confirm still to come', () => {
    const { d, p } = world()
    const t = trails(d, p, NOW).find(x => x.point.ref === 'Q-2')!
    expect(t.stops.map(s => [s.title, s.owner, s.detail])).toEqual([
      ['Your choice: A', 'done', `${clock('2026-11-29T11:43:00Z', NOW)} · "Plain press"`],
      ['Agent\'s write-up', 'agents', 'Writing D-3 now'],
      ['Your confirm', 'todo', ''],
    ])
    // Two being written: they take the next numbers in the order chosen.
    expect(trails(d, p, NOW).find(x => x.point.ref === 'Q-5')!.writing).toBe('D-4')
  })

  it('turns the last stop amber once the write-up is in, and green with a time once confirmed', () => {
    const { d, p } = world()
    const [done, waiting] = trails(d, p, NOW)
    expect(waiting!.stops.map(s => s.owner)).toEqual(['done', 'done', 'waiting'])
    expect(waiting!.stops[1]!.detail).toBe(`D-1 · ${clock('2026-11-29T11:44:00Z', NOW)}`)
    expect(done!.stops.map(s => s.owner)).toEqual(['done', 'done', 'done'])
    expect(done!.stops[2]!.detail).toBe(clock('2026-11-29T11:46:00Z', NOW))
  })

  it('says which one the agent is on, from the activity strip', () => {
    const { d, p } = world()
    expect(trails(d, p, NOW).filter(t => t.onIt).map(t => t.point.ref)).toEqual(['Q-2'])
  })

  it('goes back to the agent after "That\'s not why", and follows the rewrite that supersedes the write-up', () => {
    const { d, p } = world()
    d.messages.push(msg(9, { intent: 'not_why', ref: 'D-1', body: 'It was the stale tap' }))
    const back = trails(d, p, NOW).find(x => x.point.ref === 'Q-1')!
    expect(back.stage).toBe('rewriting')
    expect(back.stops[1]).toMatchObject({ owner: 'agents', detail: 'Rewriting D-1: you said "It was the stale tap"' })
    expect(back.point.answer!.option).toBe('B') // the choice stands
    // The agent writes D-3, superseding D-1: the trail now waits on D-3.
    p.decisions[0]!.status = 'superseded'
    p.decisions[0]!.superseded_by = 'D-3'
    p.decisions.push(decision(3, 'proposed', { supersedes: 'D-1' }))
    expect(liveSuccessor(p, 'D-1')!.ref).toBe('D-3')
    const t = trails(d, p, NOW).find(x => x.point.ref === 'Q-1')!
    expect([t.stage, t.decision!.ref]).toEqual(['waiting', 'D-3'])
    expect(settles(d, 'D-3', p)!.ref).toBe('Q-1')
    expect(decisionHistory(listedItems(p).find(l => l.item.ref === 'D-1')!, p, d).map(e => e.title)).toContain('You sent it back: that\'s not why')
  })

  it('offers to switch the choice only until the write-up lands', () => {
    const { d, p } = world()
    const all = trails(d, p, NOW)
    expect(switchable(all.find(t => t.point.ref === 'Q-2')!)).toEqual(['B'])
    expect(switchable(all.find(t => t.point.ref === 'Q-1')!)).toEqual([])
  })

  it('puts one line on the question card for each stage', () => {
    const { d, p } = world()
    const all = trails(d, p, NOW)
    const of = (r: string) => all.find(t => t.point.ref === r)!
    expect(cardNote(of('Q-2'))).toBe('Agent writing D-3 → in the panel')
    expect(cardNote(of('Q-1'))).toBe('D-1 waits for your confirm → in the panel')
    expect(cardNote(of('Q-3'))).toBe('Decided → D-2')
    expect([stageWords(of('Q-2')), stageWords(of('Q-5')), stageWords(of('Q-1'))]).toEqual(['agent writing now', 'agent to write', 'waits on you'])
  })
})
