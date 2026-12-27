import { describe, expect, it } from 'vitest'

import { anchorHeadings, areaOrder, areaState, blockers, draftLine, fileOpen, docLink, chaseText, currentStage, duration, fileTitle, gate, isAgentConflict, isMine, journey, leadOwner, mineLine, nextAction, openIn, openWords, othersLine, passCounts, passOf, readingMinutes, reviewItems, sendBackBody, staleByTarget, whatRests } from '../app/utils/projectView'
import type { Package, PreviewFile, ProjectArea, ProjectCheck, ProjectQuestion, ProjectRequirement, ProjectView } from '../app/utils/types'

const cov = { total: 0, covered: 0, gaps: [], proposed: 0, needs_reconfirm: 0 }
const area = (a: string, more: Partial<ProjectArea> = {}): ProjectArea => ({
  slug: `s-${a}`, title: a, area: a, hold_reason: null, keys: 1, covered: 1, needs_you: 0, open_points: 0, rules: 0, decisions: 0, sheets: 0, coverage: cov,
  items: { total: 2, confirmed: 0, requirements: 1, sheets: 0, decisions: 1, rules: 0, patterns: 0 }, links_in: 0, ...more,
})
const req = (key: string, more: Partial<ProjectRequirement> = {}): ProjectRequirement => ({
  key, ref: 'R-1', area: 'data', session: 's-data', spec_kind: 'fr', spec_status: 'as_spec', status: 'proposed', covered: true,
  text: 't', spec_text: 't', intent: null, rulings: [], questions: [], verbatim: true, ...more,
})
const q = (ref: string, owner: string, state = 'raised', keys: string[] = []): ProjectQuestion =>
  ({ ref, question: `${ref}?`, owner, state, answer: null, answered_by: null, answered_on: null, ruling: null, url: null, keys })
const clean: ProjectCheck = { ok: true, unowned_keys: [], gaps: [], stale_refs: [], newer_revisions: [], unruled_amendments: [], open_but_settled: [], duplicate_aliases: [] }

describe('passes', () => {
  it('puts a word-for-word key with nothing on it in the batch, and everything else where its reading is', () => {
    expect(passOf('requirement', req('K'), [])).toBe('as_written')
    expect(passOf('requirement', req('K', { verbatim: false }), [])).toBe('open')
    expect(passOf('requirement', req('K', { spec_status: 'varied', verbatim: false, rulings: ['RUL-1'] }), [])).toBe('varied')
    expect(passOf('requirement', req('K', { questions: ['Q1'] }), [q('Q1', 'Nora')])).toBe('open')
    // An answered question no longer holds it: back in the batch.
    expect(passOf('requirement', req('K', { questions: ['Q1'] }), [q('Q1', 'Nora', 'answered')])).toBe('as_written')
    expect(passOf('requirement', req('K', { intent: 'read so' }), [])).toBe('open')
    expect(passOf('requirement', undefined, [])).toBe('open')
    expect(passOf('decision', undefined, [])).toBe('rules')
    expect(passOf('sheet', undefined, [])).toBe('sheets')
    expect(passOf('point', undefined, [])).toBeNull()
  })

  it('counts what waits by pass, per area, and reads the time left', () => {
    const v = {
      requirements: [req('K1'), req('K2', { ref: 'R-2', verbatim: false })],
      questions: [],
      inbox: [
        { session: 's-data', area: 'data', ref: 'R-1', kind: 'requirement' as const, title: '', why: '', blocks: 3 },
        { session: 's-data', area: 'data', ref: 'R-2', kind: 'requirement' as const, title: '', why: '', blocks: 0 },
        { session: 's-api', area: 'api', ref: 'D-1', kind: 'decision' as const, title: '', why: '', blocks: 1 },
      ],
    }
    const c = passCounts(v)
    expect(c.all).toEqual({ as_written: 1, varied: 0, open: 1, rules: 1, sheets: 0 })
    expect(c.byArea.get('api')).toEqual({ as_written: 0, varied: 0, open: 0, rules: 1, sheets: 0 })
    expect(readingMinutes(c.all)).toBe(3) // 10 s + 60 s + 120 s
    expect(duration(145)).toBe('2 h 25 m')
    expect(duration(120)).toBe('2 h')
    expect(duration(22)).toBe('22 m')
  })
})

describe('area order and the next action', () => {
  const inbox = [{ area: 'timetables', blocks: 9 }, { area: 'data', blocks: 1 }]
  it('reviews what other areas lean on first, then by blocks; done, then held, last', () => {
    const areas = [
      area('timetables', { links_in: 35 }),
      area('data', { links_in: 98 }),
      area('depots', { links_in: 200, hold_reason: 'night network' }),
      area('api', { links_in: 51, items: { total: 3, confirmed: 3, requirements: 0, sheets: 0, decisions: 3, rules: 0, patterns: 0 } }),
      area('stops', { links_in: 35 }),
    ]
    expect(areaOrder(areas, inbox).map(a => a.area)).toEqual(['data', 'timetables', 'stops', 'api', 'depots'])
  })

  it('names the area and why, starting at its first pass with work', () => {
    const v = {
      areas: [area('data', { links_in: 98 }), area('timetables', { links_in: 35 })],
      inbox: [{ session: 's-data', area: 'data', ref: 'D-1', kind: 'decision' as const, title: '', why: '', blocks: 0 }],
      requirements: [], questions: [],
    }
    const n = nextAction(v)!
    expect(n.area.area).toBe('data')
    expect(n.pass).toBe('rules')
    expect(n.waiting).toBe(1)
    expect(n.reason).toContain('98 refs')
  })

  it('does not send you to an area where nothing waits on you', () => {
    const empty = { total: 0, confirmed: 0, requirements: 0, sheets: 0, decisions: 0, rules: 0, patterns: 0 }
    const v = {
      areas: [area('audit', { items: empty }), area('timetables')],
      inbox: [{ session: 's-timetables', area: 'timetables', ref: 'R-1', kind: 'requirement' as const, title: '', why: '', blocks: 0 }],
      requirements: [], questions: [],
    }
    expect(nextAction(v)!.area.area).toBe('timetables')
    expect(areaOrder(v.areas, v.inbox).map(a => a.area)).toEqual(['timetables', 'audit'])
  })

  it('a closed area with something left open is never done, and never next', () => {
    const items = { total: 1, confirmed: 1, requirements: 1, sheets: 0, decisions: 0, rules: 0, patterns: 0 }
    const [left, clean, open] = [area('a', { items, left_open: 1 }), area('b', { items, left_open: 0 }), area('c', { items })]
    expect([left, clean, open].map(a => areaState(a, new Map()))).toEqual(['left', 'done', 'done'])
    // Also where nobody has said yet what waits.
    expect(areaState(area('a', { left_open: 1 }))).toBe('left')
    expect(areaState(area('a', { left_open: 1, hold_reason: 'x' }))).toBe('held')
    expect(areaOrder([clean, left], []).map(a => a.area)).toEqual(['a', 'b'])
    expect(nextAction({ areas: [left, clean], inbox: [], requirements: [], questions: [] })).toBeNull()
  })

  const all = { total: 1, confirmed: 1, requirements: 1, sheets: 0, decisions: 0, rules: 0, patterns: 0 }
  const ask = (a: string) => ({ session: `s-${a}`, area: a, ref: 'Q-1', kind: 'point' as const, title: 'Roof', why: '', blocks: 0 })

  it('an area with an open question is not done, and is next', () => {
    const v = { areas: [area('a', { items: all }), area('b', { items: all })], inbox: [ask('b')], requirements: [], questions: [] }
    const waiting = new Map([['b', 1]])
    expect(v.areas.map(a => areaState(a, waiting))).toEqual(['done', 'todo'])
    const n = nextAction(v)!
    expect([n.area.area, n.waiting, n.questions.map(q => q.ref)]).toEqual(['b', 0, ['Q-1']])
  })

  it('an answer the agent has to write up is neither done nor yours', () => {
    const a = area('a', { items: all, answered_points: 1, open_questions: 1 })
    expect(areaState(a, new Map())).toBe('quiet')
    expect(areaState({ ...a, left_open: 0 }, new Map())).toBe('left')
    const v = { areas: [a], inbox: [], requirements: [], questions: [] }
    expect(nextAction(v)).toBeNull()
    expect(whatRests(v, 'Nora Fields')).toMatchObject({ title: '1 answer for the agent to write up', to: 'document' })
  })

  it('an open question of the project keeps an area from being done, and says who it waits for', () => {
    const a = area('a', { items: all, open_questions: 5, answered_points: 1, project_questions: ['Q1', 'Q2', 'Q3'] })
    expect(areaState(a, new Map())).toBe('quiet')
    const v = { inbox: [ask('a'), ask('b')], questions: [q('Q1', 'Nora Fields'), q('Q2', 'Theo Marsh'), q('Q3', 'Theo Marsh'), q('Q4', 'Theo Marsh')] }
    expect(openWords(openIn(a, v, 'Nora Fields'))).toEqual([
      { who: 'you', text: '2 questions for you' }, { who: 'other', text: '2 questions for Theo Marsh' }, { who: 'agent', text: '1 answer with its agent' },
    ])
    expect(openWords(openIn(area('b'), { inbox: [], questions: v.questions }, 'Nora Fields'))).toEqual([])
  })

  it('says what is open still and who it waits for, yours first', () => {
    const done = area('a', { items: all })
    const say = (areas: ProjectArea[], questions: ProjectQuestion[], inbox: ReturnType<typeof ask>[] = []) => whatRests({ areas, questions, inbox }, 'Nora Fields').title
    const theo = q('Q1', 'Theo Marsh')
    expect(say([done], [q('Q2', 'Nora Fields'), theo])).toBe('1 project question for you')
    expect(say([area('b', { items: all, hold_reason: 'x' })], [], [ask('b')])).toBe('What waits on you is in 1 held area')
    // Yours, and more in a held area: neither hides the other.
    const both = whatRests({ areas: [area('b', { items: all, hold_reason: 'x' })], questions: [q('Q2', 'Nora Fields')], inbox: [ask('b')] }, 'Nora Fields')
    expect(both).toMatchObject({ title: '1 project question for you', why: 'What else waits on you is in 1 held area: b.', yours: true })
    // Held and closed.
    expect(say([area('b', { items: all, hold_reason: 'x', left_open: 1 })], [])).toBe('1 closed area with something left open')
    expect(say([area('b', { items: all, hold_reason: 'x', left_open: 0, answered_points: 1 })], [])).toBe('1 closed area with something left open')
    expect(say([area('b', { items: all, hold_reason: 'x', answered_points: 1 })], [])).toBe('1 answer for the agent to write up')
    // Marked as yours only when something in it is.
    const yours = (areas: ProjectArea[], questions: ProjectQuestion[], inbox: ReturnType<typeof ask>[] = []) => whatRests({ areas, questions, inbox }, 'Nora Fields').yours
    expect(yours([area('b', { items: all, hold_reason: 'x' })], [], [ask('b')])).toBe(true)
    expect([yours([done], [theo]), yours([done], []), yours([area('b', { items: all, answered_points: 1 })], []), yours([area('b', { items: all, left_open: 1 })], [])]).toEqual([false, false, false, false])
    // Nobody named.
    expect(say([done], [q('Q5', '')])).toBe('1 project question without an owner')
    expect(say([done], [theo, q('Q5', '')])).toBe('1 project question for Theo Marsh, 1 without an owner')
    expect(openWords(openIn(area('a', { project_questions: ['Q5'] }), { inbox: [], questions: [q('Q5', '')] }, 'Nora Fields'))).toEqual([{ who: 'other', text: '1 question without an owner' }])
    expect(say([area('b', { items: all, left_open: 1 })], [theo])).toBe('1 closed area with something left open')
    expect(say([done], [theo])).toBe('1 project question for Theo Marsh')
    expect(say([done], [theo, q('Q3', "Ada O'Byrne")])).toBe('2 project questions for 2 people')
    expect(say([done], [q('Q4', 'Theo Marsh', 'closed')])).toBe('Nothing waits on you in any area')
  })

  it('has nothing next when every area is done or held', () => {
    const done = { total: 1, confirmed: 1, requirements: 1, sheets: 0, decisions: 0, rules: 0, patterns: 0 }
    expect(nextAction({ areas: [area('a', { items: done }), area('b', { hold_reason: 'x' })], inbox: [], requirements: [], questions: [] })).toBeNull()
  })
})

describe('journey', () => {
  const v = {
    project: { slug: 'trams', title: 'Trams', spec_ref: '', scope: '' },
    keys: { total: 240, as_spec: 110, varied: 40, open: 88, held: 2, covered: 240, confirmed: 0 },
    areas: [area('data', { items: { total: 510, confirmed: 0, requirements: 0, sheets: 0, decisions: 0, rules: 0, patterns: 0 } })],
    requirements: [], rulings: [], questions: [], rules: [], inbox: [],
    check: { ...clean, open_but_settled: [{ key: 'K', question: 'Q', by: 'D-1' }] },
  } as ProjectView
  const files: PreviewFile[] = [
    { path: 'README.md', markdown: '', items_total: 510, items_confirmed: 0, ready: false },
    { path: '04-rulings.md', markdown: '', items_total: 0, items_confirmed: 0, ready: true },
  ]
  it('runs loaded to ready with live counts, and is at the first stage not complete', () => {
    const s = journey(v, files)
    expect(s.map(x => x.value)).toEqual(['240 keys', '240 / 240', '0 / 510', '150 / 240', '6 / 6', '1 / 2'])
    expect(currentStage(s)).toBe('confirmed')
  })
  it('says why a file is a draft, and never "0 of n"', () => {
    const f = (o: Partial<PreviewFile>): PreviewFile => ({ path: 'areas/data.md', markdown: '', items_total: 2, items_confirmed: 2, ready: false, ...o })
    expect(fileOpen(f({}))).toBe('')
    expect(fileOpen(f({ open_questions: 1 }))).toBe('1 open question')
    expect(fileOpen(f({ open_questions: 2, left_open: 1 }))).toBe('2 open questions · 1 left open at close')
    expect(draftLine(f({ open_questions: 1 }))).toBe('Draft: 1 open question.')
    expect(draftLine(f({ items_confirmed: 1 }))).toBe('Draft: 1 of 2 items here are proposed, not confirmed. The export marks them so.')
    expect(draftLine(f({ items_confirmed: 1, left_open: 2 }))).toBe('Draft: 1 of 2 items here are proposed, not confirmed. The export marks them so. 2 left open at close.')
  })
  it('gates on confirms and the check, and lists open questions without blocking', () => {
    const g = gate({ ...v, questions: [q('Q1', 'Nora')] }, files, '/projects/trams')
    expect(g[0]).toMatchObject({ label: 'Every item confirmed', ok: false, blocks: true })
    expect(g.find(l => l.label.startsWith('Nothing treats'))).toMatchObject({ ok: false, blocks: false, detail: '1 warning: listed, they do not stop the export', to: '/projects/trams/blockers' })
    expect(g.at(-1)).toMatchObject({ label: 'Open questions', ok: true, blocks: false, detail: '1 open: listed in 05, they do not stop the export' })
    // An area's own count too, and one of the project counts once, however many areas it touches.
    const say = (questions: ProjectQuestion[], ...areas: ProjectArea[]) => gate({ ...v, questions, areas }, files, '/p').at(-1)!
    const own = area('a', { open_questions: 1, project_questions: [] })
    const both = area('b', { open_questions: 2, project_questions: ['Q1'] })
    expect(say([], own)).toMatchObject({ detail: '1 open in the areas, they do not stop the export', to: '/p', ok: true })
    expect(say([q('Q1', 'Nora')], own, both, area('c', { open_questions: 1, project_questions: ['Q1'] }))).toMatchObject({ detail: '3 open: 1 listed in 05, 2 in the areas, they do not stop the export', to: '/p/blockers' })
    expect(say([], area('a', { left_open: 1 }))).toMatchObject({ detail: '1 left open at close', to: '/p' })
    expect(say([], area('a'))).toMatchObject({ detail: 'none', to: null })
  })
  it('still blocks on a link pinned to an older revision', () => {
    const g = gate({ ...v, check: { ...clean, ok: false, newer_revisions: [{ from: 'a/D-1', key: 'K', pinned: 1, now: 2 }] } }, files, '/projects/trams')
    expect(g.find(l => l.label.startsWith('No link pinned'))).toMatchObject({ ok: false, blocks: true, detail: '1 problem' })
  })
  it('opens a link between export files as that file, at its anchor', () => {
    expect(docLink('README.md', 'areas/data.md')).toEqual({ path: 'areas/data.md', anchor: '' })
    expect(docLink('areas/data.md', '../02-rules.md#i-24')).toEqual({ path: '02-rules.md', anchor: 'i-24' })
    expect(docLink('02-rules.md', '#i-24')).toEqual({ path: '02-rules.md', anchor: 'i-24' })
    expect(docLink('README.md', 'https://linear.app/x')).toBeNull()
    expect(docLink('README.md', 'mailto:a@b')).toBeNull()
    expect(docLink('README.md', 'package.json')).toBeNull()
    expect(anchorHeadings('<h2>&lt;a id=&quot;i-24&quot;&gt;&lt;/a&gt;I-24: Money</h2>')).toBe('<h2 id="i-24">I-24: Money</h2>')
    // Anything but a plain id stays escaped text.
    expect(anchorHeadings('<h2>&lt;a id=&quot;x onload=y&quot;&gt;&lt;/a&gt;</h2>')).toContain('&lt;a id')
  })

  it('titles export files as the folder shows them', () => {
    expect(fileTitle('01-scope-and-baseline.md')).toBe('01 Scope and baseline')
    expect(fileTitle('areas/stop-reads.md')).toBe('stop-reads')
    expect(fileTitle('README.md')).toBe('README')
  })
})

describe('blockers', () => {
  it('says what waits for you, and names the area agents only when they raised some', () => {
    const line = (...refs: string[]) => mineLine(blockers(refs.map(r => q(r, 'Nora Fields')), 'Nora Fields'))
    expect(line()).toBe('project questions only you can answer')
    expect(line('Q1')).toBe('project question only you can answer')
    expect(line('Q1', 'STOPS-Q1')).toBe('project questions only you can answer, the first 1 raised by the area agents')
  })

  it('says what waits for others, and never takes nobody for an owner', () => {
    const line = (...owners: string[]) => { const { count, text } = othersLine(blockers(owners.map((o, i) => q(`Q${i}`, o)), 'Nora Fields')); return `${count} ${text}` }
    expect(line('Theo Marsh')).toBe('1 with 1 other owner, most with Theo Marsh (1)')
    expect(line('Theo Marsh', 'Theo Marsh', "Ada O'Byrne")).toBe('3 with 2 other owners, most with Theo Marsh (2)')
    expect(line('', '')).toBe('2 without an owner')
    expect(line('', '', 'Theo Marsh')).toBe('1 with 1 other owner, most with Theo Marsh (1), and 2 without an owner')
    expect(line()).toBe('0 with 0 other owners')
  })
  it('reads the lead owner before any with, via, bracket or list', () => {
    expect(leadOwner('Nora Fields with Legal')).toBe('Nora Fields')
    expect(leadOwner('Nora Fields (Ines Holt\'s call)')).toBe('Nora Fields')
    expect(leadOwner('Finance via Nora Fields')).toBe('Finance')
    expect(leadOwner('Milo (Ada O\'Byrne ratifies)')).toBe('Milo')
    expect(leadOwner('Ada O\'Byrne and Nora Fields')).toBe('Ada O\'Byrne')
    expect(leadOwner('Legal, Finance')).toBe('Legal')
    expect(leadOwner('  ')).toBe('No owner')
    expect(isMine(q('X', 'Ada O\'Byrne with Milo'), 'ada o\'byrne')).toBe(true)
    expect(isMine(q('X', 'Milo (Ada O\'Byrne ratifies)'), 'Ada O\'Byrne')).toBe(false)
    expect(isMine(q('X', 'Ada'), null)).toBe(false)
    expect(isAgentConflict(q('STOP-READS-Q2', ''))).toBe(true)
    expect(isAgentConflict(q('QRY-0112', ''))).toBe(false)
    expect(isAgentConflict(q('TQ-D3', ''))).toBe(false)
  })

  it('puts yours first, agent conflicts on top; then owners, most first; answered ones drop out', () => {
    const me = 'Ada O\'Byrne'
    const b = blockers([
      q('QRY-1', me, 'raised', ['A', 'B']),
      q('DATA-Q1', me, 'draft'),
      q('QRY-2', 'Nora Fields'),
      q('QRY-3', 'Nora Fields with Legal'),
      q('QRY-4', 'Finance'),
      q('QRY-5', me, 'answered'),
    ], me)
    expect(b.mine.map(x => x.ref)).toEqual(['DATA-Q1', 'QRY-1'])
    expect(b.others.map(o => `${o.owner}:${o.questions.length}`)).toEqual(['Nora Fields:2', 'Finance:1'])
    expect(b.othersTotal).toBe(3)
    expect(chaseText('Finance', [q('QRY-4', 'Finance', 'raised', ['K'])])).toBe('Finance: 1 open question\n- QRY-4: QRY-4? (holds K)')
  })

  it('groups stale refs by target with their source areas', () => {
    const s = staleByTarget({ ...clean, stale_refs: [
      { from: 'timetables/D-3', to: 'ID-R4', why: 'superseded' },
      { from: 'review/D-1', to: 'ID-R4', why: 'superseded' },
      { from: 'api/D-9', to: 'D-47', why: 'withdrawn' },
    ] })
    expect(s[0]).toEqual({ to: 'ID-R4', why: 'superseded', from: ['timetables/D-3', 'review/D-1'], areas: ['review', 'timetables'] })
    expect(s).toHaveLength(2)
  })
})

describe('area review', () => {
  const p = {
    session: { slug: 's-data', title: 'Data', source_kind: 'idea', source_ref: null, source_text: '', tier: 'full', state: 'open', created_at: '', updated_at: '', closed: null, pr_url: null, area: 'data' },
    requirements: [
      { ref: 'R-1', kind: 'functional', origin: 'ticket', source_quote: null, text: 't', revision: 1, withdrawn_reason: null, amendments: [], status: 'proposed', original_text: null, content_hash: 'h1', last_confirmed_at: null, changed: [], key: 'K1', spec_text: 't', spec_status: 'as_spec' },
      { ref: 'R-2', kind: 'functional', origin: 'agent', source_quote: null, text: 'x', revision: 1, withdrawn_reason: null, amendments: [], status: 'confirmed', original_text: null, content_hash: 'h2', last_confirmed_at: null, changed: [] },
    ],
    sheets: [],
    decisions: [{ ref: 'D-1', title: 'Model', context: '', chosen: { label: 'A', summary: '', rejected_reason: null }, rejected: [], supersedes: null, superseded_by: null, withdrawn_reason: null, links: [{ requirement: 'R-1', role: 'satisfies', rationale: '', requirement_revision: 1 }], status: 'proposed', content_hash: 'h3', confirmed_at: null, last_confirmed_at: null, changed: [], created_at: '', alias: 'DM-1' }],
    coverage: cov,
  } as unknown as Package
  const v = { requirements: [req('K1')], questions: [], inbox: [{ session: 's-data', area: 'data', ref: 'D-1', kind: 'decision' as const, title: '', why: '', blocks: 4 }] }

  it('lists only what waits, by pass, each with the hash shown', () => {
    const items = reviewItems(p, v)
    expect(items.map(i => `${i.pass}:${i.label}:${i.hash}`)).toEqual(['as_written:K1:h1', 'rules:DM-1:h3'])
    expect(items[1]!.blocks).toBe(4)
  })

  it('writes a send-back note the agent can act on', () => {
    const it = reviewItems(p, v)[1]!
    expect(sendBackBody(it, '  Name the lock order.  ')).toBe('Sent back from review: DM-1 (D-1). Rewrite it and record the change; it comes back to me to confirm.\n\nName the lock order.')
  })
})

describe('keepTokensWhole', () => {
  it('wraps identifiers and dates that hold a hyphen and a digit', async () => {
    const { keepTokensWhole } = await import('../app/utils/projectView')
    const out = keepTokensWhole('<td>See QRY-0148, TRM:FR-T12, OP-night-lines and (timetables/D-32) on 2026-11-09</td>')
    expect(out).toContain('<span class="nw">OP-night-lines</span>')
    expect(out).toContain('<span class="nw">QRY-0148</span>,')
    expect(out).toContain('<span class="nw">TRM:FR-T12</span>')
    expect(out).toContain('(<span class="nw">timetables/D-32</span>)')
    expect(out).toContain('<span class="nw">2026-11-09</span>')
  })
  it('leaves plain hyphenated words and tag attributes alone', async () => {
    const { keepTokensWhole } = await import('../app/utils/projectView')
    const out = keepTokensWhole('<a href="#lands-in-2">on-demand step-free</a>')
    expect(out).toBe('<a href="#lands-in-2">on-demand step-free</a>')
  })
})
