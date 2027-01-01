// The project view (0.7.1): the route from loaded spec keys to a confirmed design document.
// Home says where the project is and what to do next; an area is reviewed in passes; the
// blockers are sorted by who acts; the document shows what would export now.
// Pure, so the unit tests can hold it. Every number here comes from the ProjectView and
// the export preview: nothing is estimated from outside the record except reading time.

import type { Decision, InboxItem, Package, PreviewFile, ProjectArea, ProjectCheck, ProjectQuestion, ProjectRequirement, ProjectView, Requirement, Sheet, Status } from './types'
import { changeOn } from './changes'
import type { Change } from './changes'
import { canConfirm, needsYou } from './desk'
import { isOpenQuestion, leftOpen } from './project'
import { shownHash } from './shown'

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`

// ------------------------------------------------------------------ passes

/**
 * Items are read in passes, like with like: switching mode on every row is what made the
 * old 570-row inbox slow. A pass is decided by the reading an item needs.
 */
export type Pass = 'as_written' | 'varied' | 'open' | 'rules' | 'sheets'

export const PASSES: { key: Pass, label: string, short: string, hint: string, seconds: number }[] = [
  { key: 'as_written', short: 'same', label: 'Same as the spec', hint: 'Word for word the spec, no ruling, no open question. Skim and confirm as a batch.', seconds: 10 },
  { key: 'varied', short: 'varied', label: 'Varied by a ruling', hint: 'Read the new wording against the spec and the ruling that changed it.', seconds: 60 },
  { key: 'open', short: 'open', label: 'Open, reworded or inferred', hint: 'Designed to the spec while a question is open, read by intent, reworded, or added by the agent.', seconds: 60 },
  { key: 'rules', short: 'design', label: 'Decisions, rules and patterns', hint: 'Layer, mechanism, what it prevents, and what it leans on.', seconds: 120 },
  { key: 'sheets', short: 'sheets', label: 'Sheets', hint: 'A sheet is one write-up: text, tables or a diagram. These are from all pages of the area. Read each against the keys it satisfies.', seconds: 120 },
]

export const PASS_LABEL = Object.fromEntries(PASSES.map(p => [p.key, p.label])) as Record<Pass, string>

/** Whether a requirement's questions still hold it open. */
export function hasOpenQuestion(r: Pick<ProjectRequirement, 'questions'>, questions: Pick<ProjectQuestion, 'ref' | 'state'>[]): boolean {
  return r.questions.some(ref => isOpenQuestion(questions.find(q => q.ref === ref)?.state ?? ''))
}

/** The pass a waiting item belongs in. `req` is the keyed requirement, when it is one. */
export function passOf(kind: InboxItem['kind'], req: ProjectRequirement | undefined, questions: Pick<ProjectQuestion, 'ref' | 'state'>[]): Pass | null {
  if (kind === 'point') return null
  if (kind === 'sheet') return 'sheets'
  if (kind === 'decision') return 'rules'
  if (!req) return 'open'
  const open = hasOpenQuestion(req, questions)
  if (req.verbatim && !req.rulings.length && !open && !req.intent && req.spec_status === 'as_spec') return 'as_written'
  if (req.spec_status === 'varied' && !open) return 'varied'
  return 'open'
}

/** Keyed requirements by `session/ref`, to look an inbox row up. */
export function requirementIndex(v: Pick<ProjectView, 'requirements'>): Map<string, ProjectRequirement> {
  return new Map(v.requirements.map(r => [`${r.session}/${r.ref}`, r]))
}

export interface PassCounts { as_written: number, varied: number, open: number, rules: number, sheets: number }

const emptyCounts = (): PassCounts => ({ as_written: 0, varied: 0, open: 0, rules: 0, sheets: 0 })

/** What waits on a confirm, by pass, for the whole project and for each area. */
export function passCounts(v: Pick<ProjectView, 'requirements' | 'questions' | 'inbox'>): { all: PassCounts, byArea: Map<string, PassCounts> } {
  const idx = requirementIndex(v)
  const all = emptyCounts()
  const byArea = new Map<string, PassCounts>()
  for (const i of v.inbox) {
    const p = passOf(i.kind, idx.get(`${i.session}/${i.ref}`), v.questions)
    if (!p) continue
    all[p]++
    const a = byArea.get(i.area) ?? emptyCounts()
    a[p]++
    byArea.set(i.area, a)
  }
  return { all, byArea }
}

/** Reading time for what is left, by the pass seconds above. */
export function readingMinutes(c: PassCounts): number {
  return Math.round(PASSES.reduce((s, p) => s + c[p.key] * p.seconds, 0) / 60)
}

/** "2 h 25 m", "22 m", "0 m". */
export function duration(minutes: number): string {
  const h = Math.floor(minutes / 60)
  const m = minutes % 60
  return h ? `${h} h${m ? ` ${m} m` : ''}` : `${m} m`
}

// ------------------------------------------------------------------ areas

/** todo: something waits on you there, a question too; quiet: not finished, but nothing to do in it (empty,
 *  with its agent, or a question of the project is open); left: closed with something open in it, so it is not done, and nobody can answer there. */
export type AreaState = 'held' | 'done' | 'todo' | 'quiet' | 'left'

/** Closed with something open in it: left for the developer, or answered and never written up. */
const leftBehind = (a: Pick<ProjectArea, 'left_open' | 'answered_points'>): boolean => !!a.left_open || (a.left_open != null && !!a.answered_points)

export function areaState(a: Pick<ProjectArea, 'area' | 'hold_reason' | 'items' | 'left_open' | 'answered_points' | 'open_questions'>, waiting?: Map<string, number>): AreaState {
  if (a.hold_reason) return 'held'
  if (leftBehind(a)) return 'left'
  // Before the items: a question can be open where all of them are confirmed.
  if (waiting?.get(a.area)) return 'todo'
  if (a.open_questions) return 'quiet'
  const it = a.items
  if (it && it.total > 0 && it.confirmed >= it.total) return 'done'
  return waiting ? 'quiet' : 'todo'
}

/** The questions of the areas that wait for your answer, by area. */
export function askedByArea(inbox: InboxItem[]): Map<string, InboxItem[]> {
  const m = new Map<string, InboxItem[]>()
  for (const i of inbox) if (i.kind === 'point') m.set(i.area, [...(m.get(i.area) ?? []), i])
  return m
}

export const forYou = (n: number): string => `${plural(n, 'question')} for you`

/** What is open in an area besides its items, by who it waits for. */
export interface OpenIn { asked: InboxItem[], mine: ProjectQuestion[], others: Blockers['others'], answered: number }

export function openIn(a: ProjectArea, v: Pick<ProjectView, 'inbox' | 'questions'>, me: string | null): OpenIn {
  const held = a.project_questions ?? []
  const { mine, others } = blockers(v.questions.filter(q => held.includes(q.ref)), me)
  return { asked: askedByArea(v.inbox).get(a.area) ?? [], mine, others, answered: a.answered_points ?? 0 }
}

/** The same in words. One you answered is the agent's turn, and never worded as if it waited for you. */
export function openWords(o: OpenIn): { who: 'you' | 'other' | 'agent', text: string }[] {
  const yours = o.asked.length + o.mine.length
  return [
    ...yours ? [{ who: 'you' as const, text: forYou(yours) }] : [],
    ...o.others.map(x => ({ who: 'other' as const, text: `${plural(x.questions.length, 'question')} ${x.owner === NO_OWNER ? 'without an owner' : `for ${x.owner}`}` })),
    ...o.answered ? [{ who: 'agent' as const, text: `${plural(o.answered, 'answer')} with its agent` }] : [],
  ]
}

/** How many inbox items wait on you in each area. */
export function waitingByArea(inbox: Pick<InboxItem, 'area'>[]): Map<string, number> {
  const m = new Map<string, number>()
  for (const i of inbox) m.set(i.area, (m.get(i.area) ?? 0) + 1)
  return m
}

/** Inbox `blocks` summed per area: how much leans on what still waits there. */
export function blocksByArea(inbox: Pick<InboxItem, 'area' | 'blocks'>[]): Map<string, number> {
  const m = new Map<string, number>()
  for (const i of inbox) m.set(i.area, (m.get(i.area) ?? 0) + i.blocks)
  return m
}

/**
 * The order to review areas in: what other areas' design leans on first (refs into the
 * area from other areas), then what leans on most inside the project (inbox blocks), then by name. Done
 * areas follow, after those closed with something left open, and held areas come last: they wait on
 * something outside the project.
 */
export function areaOrder(areas: ProjectArea[], inbox: Pick<InboxItem, 'area' | 'blocks'>[]): ProjectArea[] {
  const blocks = blocksByArea(inbox)
  const waiting = waitingByArea(inbox)
  const rank: Record<AreaState, number> = { todo: 0, quiet: 1, left: 2, done: 3, held: 4 }
  return [...areas].sort((a, b) =>
    rank[areaState(a, waiting)] - rank[areaState(b, waiting)]
    || (b.links_in ?? 0) - (a.links_in ?? 0)
    || (blocks.get(b.area) ?? 0) - (blocks.get(a.area) ?? 0)
    || a.area.localeCompare(b.area))
}

export interface NextAction { area: ProjectArea, reason: string, pass: Pass | null, waiting: number, /** Its questions that wait for your answer. */ questions: InboxItem[] }

/** The one thing to do next, and why; null when every area is done or held. */
export function nextAction(v: Pick<ProjectView, 'areas' | 'inbox' | 'requirements' | 'questions'>): NextAction | null {
  const order = areaOrder(v.areas, v.inbox)
  const waitingHere = waitingByArea(v.inbox)
  const first = order[0]
  if (!first || areaState(first, waitingHere) !== 'todo') return null
  const counts = passCounts(v).byArea.get(first.area)
  const pass = counts ? PASSES.find(p => counts[p.key] > 0)?.key ?? null : null
  const waiting = counts ? Object.values(counts).reduce((a, b) => a + b, 0) : 0
  const others = order.filter(a => areaState(a, waitingHere) === 'todo').length - 1
  const lean = first.links_in ?? 0
  const questions = askedByArea(v.inbox).get(first.area) ?? []
  const reason = !waiting && questions.length
    ? `Nothing else here waits for your confirm. Your answer can still change the design.`
    : lean
    ? `The rest of the design leans on it most: ${plural(lean, 'ref')} from other areas' items point at its design. Confirm it first, so a late change here does not send confirmed work elsewhere back.`
    : others > 0
      ? `No other area leans on what is left, so take the one with the most leaning on it inside the project.`
      : `It is the last area with anything left to confirm.`
  return { area: first, reason, pass, waiting, questions }
}

/** "2 project questions for Theo Marsh, 1 without an owner". */
function questionsFor(others: Blockers['others'], total: number): string {
  const nobody = others.find(o => o.owner === NO_OWNER)?.questions.length ?? 0
  const people = others.filter(o => o.owner !== NO_OWNER)
  if (!people.length) return `${plural(total, 'project question')} without an owner`
  const who = people.length === 1 ? people[0]!.owner : `${people.length} people`
  return `${plural(total - nobody, 'project question')} for ${who}${nobody ? `, ${nobody} without an owner` : ''}`
}

/** The Blockers card on what waits for you, after its number. */
export function mineLine({ mine }: Pick<Blockers, 'mine'>): string {
  const agents = mine.filter(isAgentConflict).length
  return `project question${mine.length === 1 ? '' : 's'} only you can answer${agents ? `, the first ${agents} raised by the area agents` : ''}`
}

/** The Blockers card on what waits for others, its number apart: "3" and "with 2 other owners,
 *  most with Theo Marsh (2), and 1 without an owner". Nobody is not an owner. */
export function othersLine({ others, othersTotal }: Pick<Blockers, 'others' | 'othersTotal'>): { count: number, text: string } {
  const nobody = others.find(o => o.owner === NO_OWNER)?.questions.length ?? 0
  const people = others.filter(o => o.owner !== NO_OWNER)
  if (nobody && !people.length) return { count: nobody, text: 'without an owner' }
  const most = people[0] ? `, most with ${people[0].owner} (${people[0].questions.length})` : ''
  return { count: othersTotal - nobody, text: `with ${plural(people.length, 'other owner')}${most}${nobody ? `, and ${nobody} without an owner` : ''}` }
}

export interface Rest { title: string, why: string, to: 'blockers' | 'document', /** Whether something in it waits on you. */ yours: boolean }

/** What to say when no area has anything for you to do: what is open still, and who it waits for. */
export function whatRests(v: Pick<ProjectView, 'areas' | 'inbox' | 'questions'>, me: string | null): Rest {
  const { mine, others, othersTotal } = blockers(v.questions, me)
  const names = (of: ProjectArea[]) => of.map(a => a.area).join(', ')
  const waiting = waitingByArea(v.inbox)
  const held = v.areas.filter(a => a.hold_reason && waiting.get(a.area))
  if (mine.length) return { title: `${plural(mine.length, 'project question')} for you`, why: held.length ? `What else waits on you is in ${plural(held.length, 'held area')}: ${names(held)}.` : 'Nothing else waits on you in any area.', to: 'blockers', yours: true }
  if (held.length) return { title: `What waits on you is in ${plural(held.length, 'held area')}`, why: `Held: ${names(held)}. Nothing else waits on you.`, to: 'document', yours: true }
  const total = (of: ProjectArea[], n: (a: ProjectArea) => number) => of.reduce((s, a) => s + n(a), 0)
  const agent = v.areas.filter(a => a.left_open == null && a.answered_points)
  if (agent.length) return { title: `${plural(total(agent, a => a.answered_points!), 'answer')} for the agent to write up`, why: `Nothing waits on you. The agent has your answer in ${names(agent)} and has not recorded the decision yet.`, to: 'document', yours: false }
  // Also one that is held as well, which is all its state says.
  const closed = v.areas.filter(leftBehind)
  if (closed.length) return { title: `${plural(closed.length, 'closed area')} with something left open`, why: `Nothing waits on you while ${names(closed)} ${closed.length === 1 ? 'is' : 'are'} closed. To settle what was left, reopen the session.`, to: 'document', yours: false }
  if (othersTotal) return { title: questionsFor(others, othersTotal), why: 'Nothing waits on you. An open project question does not stop the export.', to: 'blockers', yours: false }
  return { title: 'Nothing waits on you in any area', why: 'Check the document and its gate, then export it from the CLI.', to: 'document', yours: false }
}

// ------------------------------------------------------------------ journey

export type StageKey = 'loaded' | 'proposed' | 'confirmed' | 'settled' | 'checked' | 'exported'

export interface Stage { key: StageKey, label: string, done: number, total: number, value: string, note: string, complete: boolean }

/**
 * The check's seven lists, in the order the gate shows them. One that does not block is a
 * warning: listed with its count, but it neither fails the check nor stops the export.
 */
export const CHECK_LISTS: { key: keyof Omit<ProjectCheck, 'ok' | 'brought_in'>, label: string, blocks: boolean }[] = [
  { key: 'gaps', label: 'Every key has a design', blocks: true },
  { key: 'unowned_keys', label: 'Every key has an area', blocks: true },
  { key: 'stale_refs', label: 'No ref to a superseded or withdrawn item', blocks: true },
  { key: 'newer_revisions', label: 'No link pinned to an older revision', blocks: true },
  { key: 'unruled_amendments', label: 'Every variation cites a ruling', blocks: true },
  { key: 'duplicate_aliases', label: 'No alias used twice', blocks: true },
  { key: 'open_but_settled', label: 'Nothing treats an open question as settled', blocks: false },
]

const BLOCKING_LISTS = CHECK_LISTS.filter(l => l.blocks)

/** How many of the lists that block are clean. */
export function checkClean(c: ProjectCheck): number {
  return BLOCKING_LISTS.filter(l => c[l.key].length === 0).length
}

export function itemTotals(areas: Pick<ProjectArea, 'items'>[]): { total: number, confirmed: number } {
  return areas.reduce((a, x) => ({ total: a.total + (x.items?.total ?? 0), confirmed: a.confirmed + (x.items?.confirmed ?? 0) }), { total: 0, confirmed: 0 })
}

/** What besides its items keeps a file from being ready, in words: "1 open question". */
export function fileOpen(f: Pick<PreviewFile, 'open_questions' | 'left_open'>): string {
  return [f.open_questions && plural(f.open_questions, 'open question'), f.left_open && leftOpen(f.left_open)].filter(Boolean).join(' · ')
}
/** Why a file is a draft. */
export function draftLine(f: PreviewFile): string {
  const n = f.items_total - f.items_confirmed
  return ['Draft:', n > 0 && `${n} of ${f.items_total} items here are proposed, not confirmed. The export marks them so.`, fileOpen(f) && `${fileOpen(f)}.`].filter(Boolean).join(' ')
}

/** The six stages every screen shares, with live counts. `files` is the export preview. */
export function journey(v: ProjectView, files: PreviewFile[] | null): Stage[] {
  const k = v.keys
  const it = itemTotals(v.areas)
  const settled = k.as_spec + k.varied
  const clean = checkClean(v.check)
  const ready = files?.filter(f => f.ready).length ?? 0
  const st = (key: StageKey, label: string, done: number, total: number, note: string, value = `${done} / ${total}`): Stage =>
    ({ key, label, done, total, value, note, complete: total > 0 && done >= total })
  return [
    st('loaded', 'Loaded', k.total, k.total, `${plural(v.rulings.length, 'ruling')}, ${plural(v.questions.length, 'question')}`, plural(k.total, 'key')),
    st('proposed', 'Proposed', k.covered, k.total, 'keys with a design on them'),
    st('confirmed', 'Confirmed', it.confirmed, it.total, 'items you have confirmed'),
    st('settled', 'Settled', settled, k.total, `as spec or varied; ${k.open} open, ${k.held} held`),
    st('checked', 'Checked', clean, BLOCKING_LISTS.length, 'project checks clean'),
    st('exported', 'Ready', ready, files?.length ?? 0, files ? 'document files ready' : 'reading the document…'),
  ]
}

/** The stage you are at: the first one not complete. */
export function currentStage(stages: Stage[]): StageKey | null {
  return stages.find(s => !s.complete)?.key ?? null
}

// ------------------------------------------------------------------ questions

const NO_OWNER = 'No owner'

/** The person who acts: the owner's lead name, before any "with", "via", bracket or list. */
export function leadOwner(owner: string): string {
  const t = owner.trim()
  if (!t) return NO_OWNER
  return t.split(/\s+(?:with|via|and)\s+|\s*[(,;]/i)[0]!.trim() || t
}

/** A question the developer has to answer: its lead owner is the developer. */
export function isMine(q: Pick<ProjectQuestion, 'owner'>, me: string | null): boolean {
  return !!me && leadOwner(q.owner).toLowerCase() === me.trim().toLowerCase()
}

/** A question an area agent raised from a conflict it found: `AREA-Qn`. */
export function isAgentConflict(q: Pick<ProjectQuestion, 'ref'>): boolean {
  return /^[A-Z][A-Z0-9-]*-Q\d+$/.test(q.ref)
}

export interface Blockers {
  mine: ProjectQuestion[]
  others: { owner: string, questions: ProjectQuestion[] }[]
  othersTotal: number
}

/** Open questions by who has to act: yours first (agent conflicts on top), then by owner, most first. */
export function blockers(qs: ProjectQuestion[], me: string | null, keyCount: (q: ProjectQuestion) => number = q => q.keys.length): Blockers {
  const open = qs.filter(q => isOpenQuestion(q.state))
  const byKeys = (a: ProjectQuestion, b: ProjectQuestion) => keyCount(b) - keyCount(a) || a.ref.localeCompare(b.ref, undefined, { numeric: true })
  const mine = open.filter(q => isMine(q, me)).sort((a, b) => Number(isAgentConflict(b)) - Number(isAgentConflict(a)) || byKeys(a, b))
  const by = new Map<string, ProjectQuestion[]>()
  for (const q of open.filter(q => !isMine(q, me))) {
    const o = leadOwner(q.owner)
    by.set(o, [...(by.get(o) ?? []), q])
  }
  const others = [...by.entries()].map(([owner, questions]) => ({ owner, questions: questions.sort(byKeys) }))
    .sort((a, b) => b.questions.length - a.questions.length || a.owner.localeCompare(b.owner))
  return { mine, others, othersTotal: others.reduce((a, o) => a + o.questions.length, 0) }
}

/** A chase list to paste into a message: one line per question. */
export function chaseText(owner: string, qs: Pick<ProjectQuestion, 'ref' | 'question' | 'keys'>[]): string {
  return [`${owner}: ${plural(qs.length, 'open question')}`, ...qs.map(q => `- ${q.ref}: ${q.question.replace(/\s+/g, ' ').trim()}${q.keys.length ? ` (holds ${q.keys.join(', ')})` : ''}`)].join('\n')
}

/** Stale refs grouped by the item they point at, with the areas they come from. */
export function staleByTarget(c: ProjectCheck): { to: string, why: string, from: string[], areas: string[] }[] {
  const m = new Map<string, { to: string, why: string, from: string[], areas: Set<string> }>()
  for (const r of c.stale_refs) {
    const e = m.get(r.to) ?? { to: r.to, why: r.why, from: [], areas: new Set<string>() }
    e.from.push(r.from)
    const i = r.from.indexOf('/')
    if (i > 0) e.areas.add(r.from.slice(0, i))
    m.set(r.to, e)
  }
  return [...m.values()].map(e => ({ ...e, areas: [...e.areas].sort() })).sort((a, b) => b.from.length - a.from.length || a.to.localeCompare(b.to))
}

// ------------------------------------------------------------------ document

export interface FileGroup { label: string, files: PreviewFile[] }

/** The export's files as the folder shows them: the README, the numbered sections, the areas. */
export function fileGroups(files: PreviewFile[]): FileGroup[] {
  const areas = files.filter(f => f.path.startsWith('areas/'))
  const top = files.filter(f => !f.path.startsWith('areas/'))
  return [{ label: 'Sections', files: top }, { label: 'Areas', files: areas }].filter(g => g.files.length)
}

/** "01-scope-and-baseline.md" → "01 Scope and baseline"; "areas/data.md" → "data". */
export function fileTitle(path: string): string {
  const base = path.replace(/^areas\//, '').replace(/\.md$/, '')
  if (path.startsWith('areas/')) return base
  if (base === 'README') return 'README'
  const m = base.match(/^(\d+)-(.*)$/)
  if (!m) return base
  const words = m[2]!.replace(/-/g, ' ')
  return `${m[1]} ${words.charAt(0).toUpperCase()}${words.slice(1)}`
}

export interface GateLine { label: string, ok: boolean, detail: string, to: string | null, blocks: boolean }

/**
 * What stands between the record and a confirmed export, one line per check. Open
 * questions are listed but do not block: an item is designed to the spec text and cites
 * the question (area brief rule 4).
 */
export function gate(v: ProjectView, files: PreviewFile[] | null, base: string): GateLine[] {
  const it = itemTotals(v.areas)
  const lines: GateLine[] = [{
    label: 'Every item confirmed',
    ok: it.total > 0 && it.confirmed >= it.total,
    detail: `${it.confirmed} / ${it.total} confirmed${files ? ` · ${files.filter(f => f.ready).length} / ${files.length} files ready` : ''}`,
    to: base,
    blocks: true,
  }]
  for (const l of CHECK_LISTS) {
    const n = v.check[l.key].length
    lines.push({ label: l.label, ok: n === 0, detail: n ? (l.blocks ? plural(n, 'problem') : `${plural(n, 'warning')}: listed, they do not stop the export`) : 'clean', to: n ? `${base}/blockers` : null, blocks: l.blocks })
  }
  // The number README shows: the project's, each once, and the areas' own, which 05 does not list.
  const listed = v.questions.filter(q => isOpenQuestion(q.state)).length
  const own = v.areas.reduce((n, a) => n + (a.open_questions ?? 0) - (a.project_questions?.length ?? 0), 0)
  const left = v.areas.reduce((n, a) => n + (a.left_open ?? 0), 0)
  const where = own ? (listed ? `: ${listed} listed in 05, ${own} in the areas` : ' in the areas') : ': listed in 05'
  const detail = [listed + own && `${listed + own} open${where}, they do not stop the export`, left && leftOpen(left)].filter(Boolean).join(' · ')
  lines.push({ label: 'Open questions', ok: true, detail: detail || 'none', to: listed ? `${base}/blockers` : detail ? base : null, blocks: false })
  return lines
}

/** The CLI command that writes the document. Export stays on the CLI. */
export function exportCommand(slug: string): string {
  return `drafting-desk project export ${slug} --repo .`
}

// ------------------------------------------------------------------ area review

export type ReviewItem = { /** Answered by itself, never with others. */ change?: Change | null } & (
  | { kind: 'requirement', ref: string, hash: string, status: Status, pass: Pass, blocks: number, label: string, title: string, item: Requirement, meta: ProjectRequirement | undefined }
  | { kind: 'decision', ref: string, hash: string, status: Status, pass: Pass, blocks: number, label: string, title: string, item: Decision, meta?: undefined }
  | { kind: 'sheet', ref: string, hash: string, status: Status, pass: Pass, blocks: number, label: string, title: string, item: Sheet, meta?: undefined }
)

/**
 * Everything in one area waiting on a confirm, in review order: by pass, then what most
 * leans on it (the inbox's blocks), then by ref.
 */
export function reviewItems(p: Package, v: Pick<ProjectView, 'requirements' | 'questions' | 'inbox'>): ReviewItem[] {
  const slug = p.session.slug
  const idx = requirementIndex(v)
  const blocks = new Map(v.inbox.filter(i => i.session === slug).map(i => [i.ref, i.blocks]))
  const out: ReviewItem[] = []
  for (const r of p.requirements.filter(needsYou)) {
    const meta = idx.get(`${slug}/${r.ref}`)
    out.push({ kind: 'requirement', ref: r.ref, hash: r.content_hash, status: r.status, pass: passOf('requirement', meta, v.questions)!, blocks: blocks.get(r.ref) ?? 0, label: r.key ?? r.ref, title: r.text, item: r, meta })
  }
  for (const d of p.decisions.filter(needsYou)) {
    out.push({ kind: 'decision', ref: d.ref, hash: shownHash(d), status: d.status, pass: 'rules', blocks: blocks.get(d.ref) ?? 0, label: d.alias ?? d.ref, title: d.title, item: d })
  }
  for (const s of p.sheets.filter(needsYou)) {
    out.push({ kind: 'sheet', ref: s.ref, hash: s.content_hash, status: s.status, pass: 'sheets', blocks: blocks.get(s.ref) ?? 0, label: s.alias ?? s.ref, title: s.title, item: s })
  }
  for (const i of out) i.change = changeOn(p, i.ref)
  const order = Object.fromEntries(PASSES.map((x, i) => [x.key, i])) as Record<Pass, number>
  return out.sort((a, b) => order[a.pass] - order[b.pass] || b.blocks - a.blocks || a.ref.localeCompare(b.ref, undefined, { numeric: true }))
}

/** What an item waits on before it can be confirmed: the area's unconfirmed requirements it satisfies. */
export function waitingOn(p: Package, it: ReviewItem): string[] {
  if (it.kind === 'requirement') return []
  return canConfirm(p, { status: it.status, links: it.item.links }).waitingOn
}

/** Items in this area that satisfy or illustrate a requirement: what answers it. */
export function answeredBy(p: Package, ref: string): { ref: string, label: string, title: string, kind: 'decision' | 'sheet', status: Status }[] {
  const live = (s: Status) => s !== 'superseded' && s !== 'withdrawn'
  return [
    ...p.decisions.filter(d => live(d.status) && d.links.some(l => !l.area && l.requirement === ref)).map(d => ({ ref: d.ref, label: d.alias ?? d.ref, title: d.title, kind: 'decision' as const, status: d.status })),
    ...p.sheets.filter(s => live(s.status) && s.links.some(l => !l.area && l.requirement === ref)).map(s => ({ ref: s.ref, label: s.alias ?? s.ref, title: s.title, kind: 'sheet' as const, status: s.status })),
  ]
}

export interface Checked { ok: boolean, text: string }

/** The mechanical checks done before you read, so reading is spent on substance. */
export function checksFor(it: ReviewItem, v: Pick<ProjectView, 'rulings' | 'questions'>, p: Package): Checked[] {
  const out: Checked[] = []
  if (it.kind === 'requirement') {
    const r = it.item
    if (r.spec_text != null) out.push(it.meta?.verbatim ? { ok: true, text: 'Word for word the spec' } : { ok: true, text: 'Reworded from the spec: read both' })
    for (const a of r.amendments.filter(a => a.ruling)) {
      out.push(v.rulings.some(x => x.ref === a.ruling) ? { ok: true, text: `Ruling ${a.ruling} is on record` } : { ok: false, text: `Ruling ${a.ruling} is not on record` })
    }
    for (const q of (it.meta?.questions ?? []).map(ref => v.questions.find(x => x.ref === ref)).filter(Boolean) as ProjectQuestion[]) {
      out.push(isOpenQuestion(q.state) ? { ok: true, text: `${q.ref} is open: designed to the spec meanwhile` } : { ok: true, text: `${q.ref} is ${q.state}` })
    }
    const by = answeredBy(p, r.ref)
    out.push(by.length ? { ok: true, text: `Answered by ${by.map(x => x.label).join(', ')}` } : { ok: false, text: 'Nothing in this area answers it yet' })
  }
  else {
    const refs = it.item.refs ?? []
    const stale = refs.filter(r => r.stale)
    if (refs.length) out.push(stale.length ? { ok: false, text: `Leans on ${stale.map(r => r.to_alias ?? r.to).join(', ')}, superseded or withdrawn` } : { ok: true, text: `${refs.length} ref${refs.length === 1 ? '' : 's'}, none stale` })
    const newer = it.item.links.filter(l => l.newer_revision)
    if (newer.length) out.push({ ok: false, text: `${newer.map(l => l.key ?? l.requirement).join(', ')} moved past the revision pinned` })
    const wait = waitingOn(p, it)
    out.push(wait.length ? { ok: false, text: `Confirm ${wait.join(', ')} first: it satisfies ${wait.length === 1 ? 'it' : 'them'}` } : { ok: true, text: 'Every requirement it satisfies here is confirmed' })
  }
  return out
}

/** The section a message about an item is filed under, for the agent's inbox. */
export function sectionFor(it: ReviewItem): string {
  if (it.kind === 'requirement') return 'requirements'
  if (it.kind === 'decision') return 'decisions'
  return it.item.section ?? 'board'
}

/** The note an area agent reads when an item is sent back: what to rewrite and why. */
/** How a message that sends an item back begins. Also how such a message is known again. */
export const SENT_BACK = 'Sent back from review: '
export function sendBackBody(it: ReviewItem, note: string): string {
  return `${SENT_BACK}${it.label}${it.label !== it.ref ? ` (${it.ref})` : ''}. Rewrite it and record the change; it comes back to me to confirm.\n\n${note.trim()}`
}

/**
 * A link inside an exported file, resolved against that file: the export path it opens and
 * its anchor, or null for anything that is not another file of the export (a web link).
 */
export function docLink(from: string, href: string): { path: string, anchor: string } | null {
  if (!href || /^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith('/')) return null
  const [file = '', anchor = ''] = href.split('#')
  if (!file) return { path: from, anchor }
  if (!file.endsWith('.md')) return null
  const parts = from.split('/').slice(0, -1)
  for (const seg of file.split('/')) {
    if (seg === '..') parts.pop()
    else if (seg && seg !== '.') parts.push(seg)
  }
  return { path: parts.join('/'), anchor }
}

/**
 * The export writes an anchor as `<a id="x"></a>` at the start of a heading. The preview
 * parser has raw HTML off, so that arrives escaped: turn it back into the heading's id
 * (letters, digits and dashes only), so a link to `#x` lands and the text reads clean.
 */
export function anchorHeadings(html: string): string {
  return html.replace(/<h([1-6])>&lt;a id=(?:&quot;|")([a-z0-9-]+)(?:&quot;|")&gt;&lt;\/a&gt;/gi, '<h$1 id="$2">')
}

/**
 * Keeps identifiers and dates on one line in rendered markdown: any run of text with a
 * hyphen and a digit (QRY-0148, TRM:FR-T12, 2026-11-09, versions/D-32) is wrapped in
 * <span class="nw">, so the browser does not break it after its hyphen. Ordinary
 * hyphenated words (on-demand) still wrap. Text inside tags is left alone.
 */
export function keepTokensWhole(html: string): string {
  return html.split(/(<[^>]+>)/).map(part => part.startsWith('<')
    ? part
    : part.replace(/[A-Za-z0-9][^\s<>()[\],;&]*-[^\s<>()[\],;&]*/g, t =>
      (/\d/.test(t) || /^[A-Z]{2,}[A-Z0-9]*-/.test(t)) && t.length <= 48 ? `<span class="nw">${t}</span>` : t)).join('')
}
