// Project mode (0.7.0): the groupings, words and links the project page, the home page and
// the session views share, held against fixtures shaped like docs/project-mode.md.

import { describe, expect, it } from 'vitest'

import projectsJson from '../fixtures/projects.json'
import projectJson from '../fixtures/project.json'
import sessionsJson from '../fixtures/sessions.json'
import { canConfirm, traceMatrix } from '../app/utils/desk'
import {
  areaLine, breadcrumb, checkLists, checkSummary, groupByProject, inboxLink, inboxName, isOpenQuestion, keyParts, leftOpen, linkChip,
  projectLine, questionsByOwner, refArea, refChip, registerTab, requirementOrigin, safeUrl, whoText,
} from '../app/utils/project'
import type { Decision, Link, Package, ProjectSummary, ProjectView, Requirement, SessionSummary } from '../app/utils/types'

const view = projectJson as unknown as ProjectView
const projects = projectsJson.projects as ProjectSummary[]
const sessions = sessionsJson.sessions as unknown as SessionSummary[]

describe('the fixtures', () => {
  it('count keys the way the store works them out', () => {
    const by = (st: string) => view.requirements.filter(r => r.spec_status === st).length
    expect(view.keys.total).toBe(view.requirements.length)
    expect([by('as_spec'), by('varied'), by('open'), by('held')]).toEqual([view.keys.as_spec, view.keys.varied, view.keys.open, view.keys.held])
    expect(view.requirements.filter(r => r.covered).length).toBe(view.keys.covered)
  })
})

describe('groupByProject', () => {
  it('puts area sessions under their project and keeps the rest loose', () => {
    const { groups, loose } = groupByProject(sessions, projects)
    expect(groups.map(g => g.slug)).toEqual(['trams'])
    expect(groups[0]!.title).toBe('City Tram Timetable')
    expect(groups[0]!.sessions.map(s => s.area)).toEqual(['stops', 'timetables', 'notices', 'depots'])
    expect(loose.map(s => s.slug)).toEqual(['dev-1290-snooze'])
  })

  it('names a project the list does not know by its slug (an old binary, or a race)', () => {
    const { groups } = groupByProject(sessions, [])
    expect(groups).toHaveLength(1)
    expect(groups[0]).toMatchObject({ slug: 'trams', title: 'trams', summary: null })
  })

  it('leaves out a known project with no session in this tab', () => {
    const { groups, loose } = groupByProject(sessions.filter(s => !s.project), projects)
    expect(groups).toEqual([])
    expect(loose).toHaveLength(1)
  })

  it('treats sessions with no project field (before 0.7.0) as loose', () => {
    const old = sessions.map(({ project: _p, area: _a, hold_reason: _h, ...s }) => s as SessionSummary)
    expect(groupByProject(old, projects).loose).toHaveLength(old.length)
  })
})

describe('project words', () => {
  it('lists key counts as spec, varied, open, held', () => {
    expect(keyParts(view.keys).map(k => `${k.n} ${k.label}`)).toEqual(['5 as spec', '1 varied', '2 open', '2 held'])
  })

  it('says the home page line, with and without a summary', () => {
    expect(projectLine(4, { summary: projects[0]! })).toBe('4 areas · 10 keys: 5 as spec, 1 varied, 2 open, 2 held · 6 need you')
    expect(projectLine(1, { summary: null })).toBe('1 area')
    // What closed areas left open is said beside what can still be answered, and only if there is any.
    expect(projectLine(4, { summary: { ...projects[0]!, needs_you: 0, left_open: 2 } })).toMatch(/ · 0 need you · 2 left open at close$/)
    expect(projectLine(4, { summary: { ...projects[0]!, left_open: 0 } })).toMatch(/6 need you$/)
    expect(leftOpen(1)).toBe('1 left open at close')
  })

  it('says what an area tile holds, and that a held area keeps its keys open', () => {
    const [stops, , , depots] = view.areas
    expect(areaLine(stops!)).toBe('3 / 4 keys covered')
    expect(areaLine(depots!)).toBe('held · 2 keys stay open')
    expect(areaLine({ hold_reason: null, keys: 0, covered: 0 })).toBe('owns no keys')
  })

  it('shows origin "spec" for a keyed requirement', () => {
    expect(requirementOrigin({ origin: 'ticket', key: 'TRM:FR-T07' })).toBe('spec')
    expect(requirementOrigin({ origin: 'agent', key: null })).toBe('agent (inferred)')
    expect(requirementOrigin({ origin: 'developer' })).toBe('developer')
  })

  it('reads the register tab from the address', () => {
    expect(registerTab('rulings')).toBe('rulings')
    expect(registerTab('nonsense')).toBe('requirements')
    expect(registerTab(undefined)).toBe('requirements')
  })

  it('opens only https links', () => {
    expect(safeUrl('https://linear.app/x')).toBe('https://linear.app/x')
    expect(safeUrl('javascript:alert(1)')).toBeNull()
    expect(safeUrl(null)).toBeNull()
  })
})

describe('breadcrumb', () => {
  it('names the project and the area', () => {
    expect(breadcrumb({ project: 'trams', area: 'stops' }, projects)).toEqual({ slug: 'trams', project: 'City Tram Timetable', area: 'stops' })
  })
  it('falls back to the slug, and is null with no project', () => {
    expect(breadcrumb({ project: 'trams', area: null }, [])).toEqual({ slug: 'trams', project: 'trams', area: null })
    expect(breadcrumb({ project: null, area: null })).toBeNull()
    expect(breadcrumb(null)).toBeNull()
  })
})

describe('questionsByOwner', () => {
  it('groups by owner, most questions first, refs in order', () => {
    const g = questionsByOwner(view.questions)
    expect(g.map(o => [o.owner, o.questions.length, o.open])).toEqual([['Nora Fields', 3, 2], ['Ada O\'Byrne', 1, 1]])
    expect(g[0]!.questions.map(q => q.ref)).toEqual(['QRY-0090', 'QRY-0112', 'QRY-0153'])
  })
  it('puts a question with no owner under "No owner"', () => {
    expect(questionsByOwner([{ ...view.questions[0]!, owner: ' ' }])[0]!.owner).toBe('No owner')
  })
  it('holds a key open only while a draft or raised', () => {
    expect(['draft', 'raised', 'answered', 'withdrawn'].map(isOpenQuestion)).toEqual([true, true, false, false])
  })
})

describe('inboxName', () => {
  it('names a point by its label, and other items by their key or alias, then ref', () => {
    expect(view.inbox.map(inboxName)).toEqual(['point 1a', 'D-14 · D-4', 'TRM:FR-S05 · R-4', 'W06 · S-2'])
  })
  it('falls back to the ref when there is no label', () => {
    expect(inboxName({ kind: 'point', ref: 'Q-3', label: null })).toBe('point Q-3')
    expect(inboxName({ kind: 'requirement', ref: 'R-1', label: null })).toBe('R-1')
    expect(inboxName({ kind: 'decision', ref: 'D-2', label: 'D-2' })).toBe('D-2')
  })
})

describe('inboxLink', () => {
  it('opens each kind where it lives in its session', () => {
    const [point, decision, requirement, sheet] = view.inbox
    expect(inboxLink(point!)).toEqual({ path: '/sessions/trams-notices-5e6f', query: { view: 'conversation', point: 'Q-1' } })
    expect(inboxLink(decision!)).toEqual({ path: '/sessions/trams-stops-1a2b', query: { view: 'workbook', section: 'decisions', item: 'D-4' } })
    expect(inboxLink(requirement!).query).toEqual({ view: 'workbook', section: 'requirements' })
    expect(inboxLink(sheet!).query).toEqual({})
  })
})

describe('chips', () => {
  it('shows a ref as alias · area, flagged when stale', () => {
    expect(refArea('timetables/D-3')).toBe('timetables')
    expect(refArea('I-15')).toBeNull()
    expect(refChip({ to: 'timetables/D-1', to_alias: 'I-15', to_title: 'The table of the current season is never removed.', role: 'depends', stale: false }))
      .toEqual({ text: 'I-15 · timetables', title: 'depends timetables/D-1: The table of the current season is never removed.', flag: null })
    const stale = refChip({ to: 'timetables/D-5', to_alias: null, to_title: '', role: 'enforces', stale: true })
    expect(stale.text).toBe('D-5 · timetables')
    expect(stale.flag).toBe('stale')
  })

  it('shows a cross-area link by its key, flagged on a newer revision', () => {
    const l: Link = { requirement: 'TRM:FR-T07', role: 'satisfies', rationale: '', requirement_revision: 1, area: 'timetables', key: 'TRM:FR-T07', pinned_revision: 1, newer_revision: true }
    expect(linkChip(l)).toMatchObject({ text: 'TRM:FR-T07 · timetables', flag: 'newer revision' })
  })

  it('shows a keyless cross-area link as R-n · area', () => {
    const l: Link = { requirement: 'stops/R-7', role: 'illustrates', rationale: '', requirement_revision: 2, area: 'stops', key: null, pinned_revision: 2, newer_revision: false }
    expect(linkChip(l)).toEqual({ text: 'R-7 · stops', title: 'illustrates stops/R-7 at r2', flag: null })
  })
})

describe('whoText', () => {
  it('says who decided only as the words of the agent that brought it in', () => {
    expect(whoText('Nora', { by: 'agent' })).toBe('the agent says: Nora')
    expect(whoText('  ', { by: 'agent' })).toBe('the agent says: nobody named')
    for (const by of ['page', 'not_recorded'] as const) expect(whoText('Nora', { by })).toBe('Nora')
    expect(whoText('Nora', undefined)).toBe('Nora')
    expect(whoText(null, undefined)).toBe('')
  })
})

describe('checkLists', () => {
  it('lists every check, empty ones too, and counts the problems', () => {
    const l = checkLists(view.check)
    expect(l.map(x => x.key)).toEqual(['gaps', 'unowned_keys', 'stale_refs', 'newer_revisions', 'unruled_amendments', 'open_but_settled', 'duplicate_aliases'])
    expect(l.find(x => x.key === 'newer_revisions')!.rows).toEqual(['stops/S-1 → TRM:FR-T07 (r1, now r2)'])
    expect(l.find(x => x.key === 'stale_refs')!.rows).toEqual(['stops/D-2 → timetables/D-5 (superseded)'])
    expect(checkSummary(view.check)).toBe('5 problems, 1 warning')
  })
  it('says so when it found nothing', () => {
    const ok = { ok: true, unowned_keys: [], gaps: [], stale_refs: [], newer_revisions: [], unruled_amendments: [], open_but_settled: [], duplicate_aliases: [] }
    expect(checkSummary(ok)).toBe('No problems')
    const from = { ...ok, brought_in: [{ item: 'ruling RUL-1', agent_says: null, source: null, mac_name: 'Laptop' }] }
    expect(checkSummary(from), 'to read, and no problem').toBe('No problems')
    expect(checkLists(from).at(-1)!.rows).toEqual(['ruling RUL-1 · the agent says: nobody named · no source given · Laptop'])
    expect(checkLists(ok).map(l => l.key)).not.toContain('brought_in')
    expect(checkSummary({ ...ok, open_but_settled: [{ key: 'K', question: 'Q', by: 'a/D-1' }] })).toBe('No problems, 1 warning')
  })
})

describe('a cross-area link', () => {
  const req = (ref: string, status: Requirement['status']): Requirement => ({
    ref, kind: 'functional', origin: 'ticket', source_quote: null, text: ref, revision: 1, withdrawn_reason: null, amendments: [],
    status, original_text: null, content_hash: ref, last_confirmed_at: null, changed: [],
  })
  const pkg = (links: Link[]): { p: Package, d: Decision } => {
    const d = {
      ref: 'D-1', title: 't', context: '', chosen: { label: 'a', summary: '', rejected_reason: null }, rejected: [], supersedes: null, superseded_by: null,
      withdrawn_reason: null, links, status: 'proposed', content_hash: 'h', confirmed_at: null, last_confirmed_at: null, changed: [], created_at: '', kind: 'rule',
    } as Decision
    return { p: { session: {} as Package['session'], requirements: [req('R-1', 'confirmed'), req('R-3', 'proposed')], sheets: [], decisions: [d], coverage: { total: 2, covered: 1, gaps: [], proposed: 1, needs_reconfirm: 0 } }, d }
  }
  const remote: Link = { requirement: 'stops/R-3', role: 'satisfies', rationale: '', requirement_revision: 1, area: 'stops', key: null, pinned_revision: 1, newer_revision: false }

  it('never gates confirming, even when a local requirement shares its R-n', () => {
    const { p, d } = pkg([{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 1 }, { ...remote, requirement: 'R-3' }])
    expect(canConfirm(p, d)).toEqual({ ok: true, waitingOn: [] })
  })

  it('still lets a local requirement gate it', () => {
    const { p, d } = pkg([{ requirement: 'R-3', role: 'satisfies', rationale: '', requirement_revision: 1 }, remote])
    expect(canConfirm(p, d)).toEqual({ ok: false, waitingOn: ['R-3'] })
  })

  it('is not a cell in this session\'s traceability matrix', () => {
    const { p } = pkg([{ ...remote, requirement: 'R-3' }])
    const m = traceMatrix(p)
    expect(m.rows.find(r => r.requirement.ref === 'R-3')!.cells).toEqual([''])
  })
})
