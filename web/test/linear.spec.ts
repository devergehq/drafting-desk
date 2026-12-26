import { describe, expect, it } from 'vitest'

import { hasTicketOrGap, isIssue, linearGroups, linearRows, linearTotals, ticketTone } from '../app/utils/linear'
import type { LinearLink } from '../app/utils/types'

const link = (role: LinearLink['role'], linear: string | null, more: Partial<LinearLink> = {}): LinearLink =>
  ({ item: 'D-1', current: 'D-1', alias: null, title: 'T', role, linear, kind: 'ticket', blocks: null, note: '', ticket: null, register: null, ...more })
const ticket = (state_type: string) => ({ title: '', state: '', state_type, assignee: null, milestone: null, url: '', fetched_at: '' })

describe('the Linear mirror', () => {
  it('groups by role, gaps first, and leaves empty roles out', () => {
    const g = linearGroups([link('implemented-by', 'A-1'), link('needs-ticket', null), link('needs-ticket', null)])
    expect(g.map(x => [x.role, x.links.length])).toEqual([['needs-ticket', 2], ['implemented-by', 1]])
  })
  it('puts conflicts with work in progress first and keeps the rest in order', () => {
    const g = linearGroups([link('conflicts-with', 'A-1'), link('conflicts-with', 'A-2', { ticket: ticket('completed') }), link('conflicts-with', 'A-3', { ticket: ticket('started') })])
    expect(g[0]!.links.map(l => l.linear)).toEqual(['A-3', 'A-1', 'A-2'])
  })
  const d = (ref: string) => ({ ref, label: ref, title: '' })
  it("shows an item its own links, and what was recorded on the item it replaced", () => {
    const moved = link('implemented-by', 'A-1', { item: 'D-1', current: 'D-4' })
    const g = linearRows([moved, link('implemented-by', 'A-2'), link('implemented-by', 'A-3', { current: null })], [d('D-4')])
    expect(g.map(x => x.rows.map(r => r.link.linear))).toEqual([['A-1']])
  })
  it('rolls a requirement up: a shared ticket once, naming each item it came through', () => {
    const on = (current: string, note: string) => link('implemented-by', 'A-1', { current, note })
    const g = linearRows([on('D-1', 'x'), on('D-2', 'x'), on('D-3', 'y'), link('needs-ticket', null, { note: 'p' }), link('needs-ticket', null, { note: 'q' })], [d('D-1'), d('D-2'), d('D-3')])
    expect(g.map(x => [x.role, x.rows.length])).toEqual([['needs-ticket', 2], ['implemented-by', 1]])
    expect(g[1]!.rows[0]!.notes.map(n => [n.via.map(v => v.ref), n.note])).toEqual([[['D-1', 'D-2'], 'x'], [['D-3'], 'y']])
  })
  it('counts a ticket that builds it or a marked gap as covered, and nothing else', () => {
    const covered = (...links: LinearLink[]) => hasTicketOrGap(linearRows(links, [d('D-1')]))
    expect(covered(link('implemented-by', 'A-1'))).toBe(true)
    expect(covered(link('needs-ticket', null))).toBe(true)
    expect(covered(link('answers-question', 'A-1'), link('conflicts-with', 'A-2'))).toBe(false)
    expect(covered()).toBe(false)
  })
  it('tells an issue from a PR or a document', () => {
    expect(['ABC-1', 'ABC-2#comment-a', 'repo#73', 'repo:NOTES.md#x', null].map(isIssue)).toEqual([true, true, false, false, false])
  })
  it('counts gaps and dates the project by its oldest read', () => {
    const a = { area: 'a', links: 3, gaps: 1, by_role: {}, tickets: 1, with_state: 1, imported_at: null, fetched_at: '2026-12-22T10:00:00Z' }
    expect(linearTotals({ areas: [a, { ...a, gaps: 2, fetched_at: '2026-12-21T10:00:00Z' }, { ...a, links: 0, gaps: 0, fetched_at: null }] }))
      .toEqual({ links: 6, gaps: 3, fetched_at: '2026-12-21T10:00:00Z' })
    expect(ticketTone('started')).toBe('agent')
    expect(ticketTone('backlog')).toBe('')
  })
})
