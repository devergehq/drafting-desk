import { describe, expect, it } from 'vitest'

import { affectsText, agreedText, allAffectText, answeredText, changeOn, changeText, confirmFirst, editedTexts, editsTitle, noLabel, notByKey, onlyNo, otherChanges, refusedFor, seenIn, tickedText, waitingEdits, yesLabel } from '../app/utils/changes'
import { closeLabel, unfinished } from '../app/utils/close'
import { confirmPlan, decisionGroups, decisionHistory, listedItems, tabCounts } from '../app/utils/decisions'
import { reviewItems as inArea } from '../app/utils/projectView'
import { reviewItems } from '../app/utils/review'
import type { Decision, Desk, Package, Requirement } from '../app/utils/types'

const day = '2026-12-12T09:00:00Z'
function decision(n: number, over: Partial<Decision> = {}): Decision {
  return {
    ref: `D-${n}`, title: `Shelter ${n}`, context: '', chosen: { label: 'Glass', summary: '', rejected_reason: null }, rejected: [],
    supersedes: null, superseded_by: null, withdrawn_reason: null, links: [{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 1 }],
    status: 'confirmed', content_hash: `h${n}`, confirmed_at: day, last_confirmed_at: day, changed: [], created_at: day, ...over,
  }
}
function requirement(n: number, over: Partial<Requirement> = {}): Requirement {
  return {
    ref: `R-${n}`, kind: 'criterion', origin: 'ticket', source_quote: null, text: `Stop ${n} has a roof`, revision: 1, withdrawn_reason: null, amendments: [],
    status: 'confirmed', original_text: null, content_hash: `r${n}`, last_confirmed_at: day, changed: [], ...over,
  }
}
/** D-2 would replace D-1, and the agent asks to withdraw R-2. Nothing else waits. */
function pkg(): Package {
  return {
    session: { slug: 'stops', title: 'Stops', source_kind: 'idea', source_ref: null, source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null },
    requirements: [requirement(1), requirement(2, { waiting: { id: 5, by: null, reason: 'No budget', asked_at: day } })],
    sheets: [],
    decisions: [
      decision(1, { waiting: { id: 4, by: 'D-2', reason: '', asked_at: day } }),
      decision(2, { status: 'proposed', confirmed_at: null, last_confirmed_at: null, supersedes: 'D-1', replaces: { id: 4, ref: 'D-1' } }),
    ],
    coverage: { total: 2, covered: 1, gaps: [], proposed: 1, needs_reconfirm: 0 },
  }
}

describe('a change to something confirmed', () => {
  it('is asked on the new item, or on the one that would go, and names both', () => {
    const c = changeOn(pkg(), 'D-2')!
    expect(changeText(c)).toBe('Replaces D-1, which you confirmed on 12 December. D-1 stays in force until you confirm this.')
    expect([yesLabel(c), noLabel(c)]).toEqual(['Confirm D-2 and replace D-1', 'No, keep D-1'])
    expect(seenIn(c)).toEqual([{ ref: 'D-1', hash: 'h1' }, { ref: 'D-2', hash: 'h2' }])
    const w = changeOn(pkg(), 'R-2')!
    expect([w.reason, changeText(w), yesLabel(w), noLabel(w)]).toEqual(['No budget.', 'It stays in force until you agree.', 'Withdraw R-2', 'Keep R-2'])
    expect(seenIn(w)).toEqual([{ ref: 'R-2', hash: 'r2' }])
    // The one in force is not asked about twice.
    expect(changeOn(pkg(), 'D-1')).toBeNull()
    expect(changeOn(pkg(), 'R-1')).toBeNull()
    expect(answeredText(c, false)).toBe('D-1 stays. D-2 is withdrawn, and the agent is told.')
  })

  it('is in every list of what waits, once', () => {
    const p = pkg()
    expect(reviewItems(p).map(i => [i.ref, i.change?.id])).toEqual([['R-2', 5], ['D-2', 4]])
    expect(inArea(p, { requirements: [], questions: [], inbox: [] }).map(i => [i.ref, i.change?.id])).toEqual([['R-2', 5], ['D-2', 4]])
    expect(tabCounts(p)).toMatchObject({ needs: 1, confirmed: 1, all: 2 })
    p.decisions[0] = decision(1, { waiting: { id: 6, by: null, reason: 'Old.', asked_at: day } })
    p.decisions.pop()
    expect(decisionGroups(p, null, 'needs').map(g => [g.key, g.rows.map(r => r.ref)])).toEqual([['withdraw', ['D-1']]])
    // Changed since as well: one question, and one row.
    p.decisions[0]!.status = 'needs_reconfirm'
    expect(decisionGroups(p, null, 'needs').map(g => [g.key, g.rows.map(r => r.ref)])).toEqual([['withdraw', ['D-1']]])
  })

  it('is not offered as an ordinary confirm', () => {
    const p = pkg()
    for (const l of listedItems(p)) expect(confirmPlan(p, l)).toBeNull()
  })

  it('has replaced nothing yet in the history', () => {
    const p = pkg()
    const write = decisionHistory(listedItems(p)[1]!, p, null).find(e => e.title === 'Agent\'s write-up')!
    expect(write.detail).toContain('to replace D-1')
    expect(write.detail).not.toContain('replacing')
  })

  it('is named when a session is closed with it', () => {
    expect(closeLabel([{ ref: 'R-2', hash: 'r2', text: '', why: 'to be withdrawn', section: 'requirements', point: false }], 'shipped')).toBe('Close with 1 to be withdrawn')
  })
})

/** R-1 and D-1 are confirmed, and the agent wants to change both. */
function edited(): Package {
  const p = pkg()
  const none = { links: [], refs: [], why: [] }
  p.requirements = [
    requirement(1, { waiting: { id: 7, by: null, reason: '', asked_at: day, edit: { ...none, text: 'Stop 1 has a glass roof', why: [{ reason: 'Rain', cause: 'developer', ruling: null }] } } }),
    requirement(2),
    requirement(3, { status: 'proposed' }),
  ]
  p.decisions = [
    decision(1, { waiting: { id: 8, by: null, reason: '', asked_at: day, edit: { ...none, links: [{ requirement: 'R-3', role: 'satisfies', rationale: '' }] } } }),
    decision(2),
    decision(3, { links: [{ requirement: 'R-2', role: 'satisfies', rationale: '', requirement_revision: 1 }] }),
  ]
  return p
}

describe('an edit of something confirmed', () => {
  it('is asked on the item, with both texts', () => {
    const c = changeOn(edited(), 'R-1')!
    expect(changeText(c)).toBe('The agent wants to change this. The confirmed version stays in force until you agree.')
    expect([yesLabel(c), noLabel(c)]).toEqual(['Confirm the change to R-1', 'No, keep R-1 as it is'])
    expect([answeredText(c, true), answeredText(c, false)]).toEqual(['Confirmed the change to R-1.', 'R-1 stays as it is. The agent is told.'])
    expect(seenIn(c)).toEqual([{ ref: 'R-1', hash: 'r1' }])
    const [t] = editedTexts(c)
    expect(t!.was.map(x => x.text).join('')).toBe('Stop 1 has a roof')
    expect(t!.now.map(x => x.text).join('')).toBe('Stop 1 has a glass roof')
    expect(t!.now.filter(x => x.op === 'add').map(x => x.text.trim())).toEqual(['glass'])
  })

  it('shows very long texts whole, without marks', () => {
    const p = edited()
    p.requirements[0]!.waiting!.edit!.text = 'word '.repeat(5000)
    const [t] = editedTexts(changeOn(p, 'R-1')!)
    expect(t!.now).toEqual([{ op: 'same', text: 'word '.repeat(5000) }])
    expect(t!.was).toEqual([{ op: 'same', text: 'Stop 1 has a roof' }])
  })

  it('names what a new text sends back, and nothing for other edits', () => {
    const p = edited()
    expect(affectsText(changeOn(p, 'R-1')!)).toBe('If you agree, D-1 and D-2 need confirming again, because they are linked to R-1.')
    // One that is not confirmed has nothing to lose.
    p.decisions[0]!.status = 'needs_reconfirm'
    expect(affectsText(changeOn(p, 'R-1')!)).toBe('If you agree, D-2 needs confirming again, because it is linked to R-1.')
    p.requirements[0]!.waiting!.edit = { intent: 'Read so', links: [], refs: [], why: [] }
    expect(affectsText(changeOn(p, 'R-1')!)).toBe('')
  })

  it('waits for the requirement that a new link names', () => {
    const p = edited()
    expect(confirmFirst(p, changeOn(p, 'D-1')!)).toEqual(['R-3'])
    p.requirements[2]!.status = 'confirmed'
    expect(confirmFirst(p, changeOn(p, 'D-1')!)).toEqual([])
  })

  it('can only be refused once a requirement of a new link is withdrawn', () => {
    const p = edited()
    expect(onlyNo(changeOn(p, 'D-1')!)).toBe('')
    const links = p.decisions[0]!.waiting!.edit!.links
    links[0]!.withdrawn = true
    expect(onlyNo(changeOn(p, 'D-1')!)).toBe('R-3 was withdrawn after the agent asked for this, so you can only keep D-1 as it is.')
    expect(notByKey(changeOn(p, 'D-1')!)).toBe('C does not answer this. Press "No, keep D-1 as it is".')
    links.push({ requirement: 'depots/R-1', role: 'satisfies', rationale: '', withdrawn: true })
    expect(onlyNo(changeOn(p, 'D-1')!)).toBe('R-3 and depots/R-1 were withdrawn after the agent asked for this, so you can only keep D-1 as it is.')
  })

  it('is in every list of what waits, once, and no ordinary confirm', () => {
    const p = edited()
    expect(reviewItems(p).map(i => [i.ref, i.change?.id])).toEqual([['R-1', 7], ['R-3', undefined], ['D-1', 8]])
    expect(decisionGroups(p, null, 'needs').map(g => [g.title, g.rows.map(r => [r.ref, r.sub])])).toEqual([
      ['The agent wants to change', [['D-1', 'confirmed, and the agent wants to change it']]],
    ])
    const left = unfinished({ points: [] } as unknown as Desk, p)
    expect(left.map(i => [i.ref, i.why])).toEqual([['R-1', 'to be changed'], ['R-3', 'unconfirmed'], ['D-1', 'to be changed']])
    expect(closeLabel(left, 'shipped')).toBe('Close with 1 unconfirmed, 2 to be changed')
    for (const l of listedItems(p)) expect(confirmPlan(p, l)).toBeNull()
  })
})

describe('many edits in one list', () => {
  const edit = (id: number) => ({ id, by: null, reason: '', asked_at: day, edit: { text: 'Other words', links: [], refs: [], why: [] } })
  it('takes the edits of requirements, and names everything else that waits', () => {
    const p = pkg()
    expect(waitingEdits(p)).toEqual([])
    expect(otherChanges(p)).toEqual(['the withdrawal of R-2', 'the replacement of D-1'])
    p.requirements[0]!.waiting = edit(8)
    p.decisions.push(decision(9, { waiting: edit(9) }))
    expect(waitingEdits(p).map(c => c.old.ref)).toEqual(['R-1'])
    expect(otherChanges(p)).toEqual(['the withdrawal of R-2', 'the replacement of D-1', 'the change to D-9'])
  })
  it('says each number as the page needs it', () => {
    expect([editsTitle(1), editsTitle(5)]).toEqual(['A change to a requirement you confirmed', 'Changes to 5 requirements you confirmed'])
    expect(tickedText(2, 2, 1)).toBe('2 ticked. 2 not ticked: they keep waiting. 1 not shown yet.')
    expect(tickedText(0, 1, 0)).toBe('0 ticked. 1 not ticked: it keeps waiting.')
    expect(agreedText(['R-3', 'R-5'], 3)).toBe('Confirmed the changes to R-3 and R-5. 3 changes still wait.')
    expect(agreedText(['R-3'], 1)).toBe('Confirmed the change to R-3. 1 change still waits.')
    expect(agreedText(['R-3'], 0)).toBe('Confirmed the change to R-3.')
  })
  it('names each linked item once', () => {
    const c = (affects: string[]) => ({ id: 1, old: { ref: 'R-1', hash: '', title: '', confirmed_at: null }, by: null, reason: '', affects })
    expect(allAffectText([c(['S-1']), c(['S-1', 'D-2'])])).toBe('If you confirm these, S-1 and D-2 need confirming again, because they are linked to them.')
    expect(allAffectText([c(['S-1'])])).toBe('If you confirm this, S-1 needs confirming again, because it is linked to it.')
    expect(allAffectText([c([])])).toBe('')
  })
  it('knows the one that the desk refused all of them for', () => {
    expect(refusedFor(new Error('R-5 changed since you looked at it; reload and check it again'))).toBe('R-5')
    expect(refusedFor(new Error('The disk is full.'))).toBe(null)
  })
})
