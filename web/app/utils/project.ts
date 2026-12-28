// Project mode (0.7.0): a project groups the area sessions that design one larger thing.
// Words, groupings and links the project page, the home page and the session views share.
// Pure, so the unit tests can hold it.

import type { BroughtInItem, CameIn, DecisionKind, InboxItem, ItemRef, Link, ProjectCheck, ProjectQuestion, ProjectSummary, Requirement, Session, SessionSummary, SpecStatus } from './types'

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`

export const SPEC_STATUS_LABEL: Record<SpecStatus, string> = {
  as_spec: 'As spec',
  varied: 'Varied',
  open: 'Open',
  held: 'Held',
}

/** The tag tone for a spec status: varied is a settled change, open waits on a question. */
export const SPEC_STATUS_TONE: Record<SpecStatus, string> = {
  as_spec: '',
  varied: 'agent',
  open: 'open',
  held: 'held',
}

export const KIND_LABEL: Record<DecisionKind, string> = { design: 'Decision', rule: 'Rule', pattern: 'Pattern' }

/** Where a requirement came from, in the table's words: a keyed one is the spec's. */
export function requirementOrigin(r: Pick<Requirement, 'origin' | 'key'>): string {
  if (r.key) return 'spec'
  return r.origin === 'agent' ? 'agent (inferred)' : r.origin
}

/** "Project › area" for the top bar, or null for a session with no project. */
export function breadcrumb(s: Pick<Session, 'project' | 'area'> | null | undefined, projects: Pick<ProjectSummary, 'slug' | 'title'>[] = []): { slug: string, project: string, area: string | null } | null {
  if (!s?.project) return null
  const p = projects.find(x => x.slug === s.project)
  return { slug: s.project, project: p?.title ?? s.project, area: s.area ?? null }
}

export interface ProjectGroup { slug: string, title: string, summary: ProjectSummary | null, sessions: SessionSummary[] }

/**
 * The home page's rows: sessions grouped under their project, in the order the projects
 * are listed (then any the list doesn't know, by slug), and the sessions with no project
 * on their own, as before.
 */
export function groupByProject(sessions: SessionSummary[], projects: ProjectSummary[]): { groups: ProjectGroup[], loose: SessionSummary[] } {
  const groups = new Map<string, ProjectGroup>()
  for (const p of projects) groups.set(p.slug, { slug: p.slug, title: p.title, summary: p, sessions: [] })
  const loose: SessionSummary[] = []
  for (const s of sessions) {
    if (!s.project) { loose.push(s); continue }
    let g = groups.get(s.project)
    if (!g) { g = { slug: s.project, title: s.project, summary: null, sessions: [] }; groups.set(s.project, g) }
    g.sessions.push(s)
  }
  const known = projects.map(p => groups.get(p.slug)!).filter(g => g.sessions.length)
  const unknown = [...groups.values()].filter(g => !g.summary).sort((a, b) => a.slug.localeCompare(b.slug))
  return { groups: [...known, ...unknown], loose }
}

/** A project's key counts, the order a reader needs them: what is settled, then what isn't. */
export function keyParts(k: { total: number, as_spec: number, varied: number, open: number, held: number }): { key: SpecStatus, n: number, label: string }[] {
  return (['as_spec', 'varied', 'open', 'held'] as const).map(key => ({ key, n: k[key], label: SPEC_STATUS_LABEL[key].toLowerCase() }))
}

/** Questions by owner: the owner with most first, then by name; each owner's in ref order. */
export function questionsByOwner(qs: ProjectQuestion[]): { owner: string, questions: ProjectQuestion[], open: number }[] {
  const by = new Map<string, ProjectQuestion[]>()
  for (const q of qs) {
    const owner = q.owner.trim() || 'No owner'
    by.set(owner, [...(by.get(owner) ?? []), q])
  }
  return [...by.entries()]
    .map(([owner, questions]) => ({
      owner,
      questions: [...questions].sort((a, b) => a.ref.localeCompare(b.ref, undefined, { numeric: true })),
      open: questions.filter(q => isOpenQuestion(q.state)).length,
    }))
    .sort((a, b) => b.questions.length - a.questions.length || a.owner.localeCompare(b.owner))
}

/** A question holds its keys open while it is a draft or raised. */
export function isOpenQuestion(state: string): boolean {
  return state === 'draft' || state === 'raised'
}

/**
 * What an inbox row is called, after its area. A point by its short label ("point 1a"); a
 * requirement or decision by the label the store gives it (the spec key, or the alias),
 * with its ref after, since keys are what get confirmed project-wide: "TRM:FR-T07 · R-1".
 */
export function inboxName(i: Pick<InboxItem, 'kind' | 'ref' | 'label'>): string {
  if (i.kind === 'point') return `point ${i.label ?? i.ref}`
  return i.label && i.label !== i.ref ? `${i.label} · ${i.ref}` : i.ref
}

/** Where an inbox row opens: the item's own place in its area session. */
export function inboxLink(i: Pick<InboxItem, 'session' | 'kind' | 'ref'>): { path: string, query: Record<string, string> } {
  const path = `/sessions/${encodeURIComponent(i.session)}`
  switch (i.kind) {
    case 'point': return { path, query: { view: 'conversation', point: i.ref } }
    case 'requirement': return { path, query: { view: 'workbook', section: 'requirements' } }
    case 'decision': return { path, query: { view: 'workbook', section: 'decisions', item: i.ref } }
    default: return { path, query: {} }
  }
}

/** The area in `area/D-n`; null for a bare alias. */
export function refArea(to: string): string | null {
  const i = to.indexOf('/')
  return i > 0 ? to.slice(0, i) : null
}

export interface Chip { text: string, title: string, flag: string | null }

/** "I-15 · timetables", flagged when its target was superseded or withdrawn. */
export function refChip(r: ItemRef): Chip {
  const area = refArea(r.to)
  const name = r.to_alias ?? (area ? r.to.slice(area.length + 1) : r.to)
  return {
    text: area ? `${name} · ${area}` : name,
    title: `${r.role} ${r.to}${r.to_title ? `: ${r.to_title}` : ''}${r.stale ? ' (stale: superseded or withdrawn)' : ''}`,
    flag: r.stale ? 'stale' : null,
  }
}

/** Whether a link points at a requirement in another area. */
export function isCrossArea(l: Pick<Link, 'area'>): boolean {
  return !!l.area
}

/** "TRM:FR-T07 · stops", flagged when the requirement moved past the pinned revision. */
export function linkChip(l: Link): Chip {
  const own = l.area && l.requirement.startsWith(`${l.area}/`) ? l.requirement.slice(l.area.length + 1) : l.requirement
  const name = l.key ?? own
  const pinned = l.pinned_revision ?? l.requirement_revision
  return {
    text: l.area ? `${name} · ${l.area}` : name,
    title: `${l.role} ${l.area ? `${l.area}/${own}` : l.requirement} at r${pinned}${l.newer_revision ? ' (a newer revision exists)' : ''}`,
    flag: l.newer_revision ? 'newer revision' : null,
  }
}

/** Who decided. From an agent it is what the agent wrote, and is never shown as more. */
export function whoText(who: string | null | undefined, came: CameIn | undefined): string {
  return came?.by === 'agent' ? `the agent says: ${who?.trim() || 'nobody named'}` : who ?? ''
}

const broughtInText = (b: BroughtInItem): string =>
  [b.item, whoText(b.agent_says, { by: 'agent' }), b.source ?? 'no source given', b.mac_name].filter(Boolean).join(' · ')

export interface CheckList { key: keyof Omit<ProjectCheck, 'ok'>, label: string, rows: string[] }

/** Each list the project check returns, as lines a person reads. Empty lists stay, as "none". */
export function checkLists(c: ProjectCheck): CheckList[] {
  return [
    { key: 'gaps', label: 'Keys with nothing on them', rows: c.gaps.map(g => `${g.key} · ${g.area}`) },
    { key: 'unowned_keys', label: 'Keys no area holds', rows: c.unowned_keys },
    { key: 'stale_refs', label: 'Stale refs', rows: c.stale_refs.map(r => `${r.from} → ${r.to} (${r.why})`) },
    { key: 'newer_revisions', label: 'Pinned to an older revision', rows: c.newer_revisions.map(r => `${r.from} → ${r.key} (r${r.pinned}, now r${r.now})`) },
    { key: 'unruled_amendments', label: 'Variations with no ruling', rows: c.unruled_amendments.map(a => `${a.key} r${a.revision}`) },
    { key: 'open_but_settled', label: 'Open, but treated as settled', rows: c.open_but_settled.map(o => `${o.key} · ${o.question} · settled by ${o.by}`) },
    { key: 'duplicate_aliases', label: 'Aliases used twice', rows: c.duplicate_aliases },
    ...c.brought_in?.length ? [{ key: 'brought_in' as const, label: 'Brought in by an agent, to read', rows: c.brought_in.map(broughtInText) }] : [],
  ]
}

/** What the check found, in words. An open question treated as settled is a warning, not a problem. */
export function checkSummary(c: ProjectCheck): string {
  const warnings = c.open_but_settled.length
  const n = checkLists(c).reduce((a, l) => a + l.rows.length, 0) - warnings - (c.brought_in?.length ?? 0)
  const problems = c.ok && n === 0 ? 'No problems' : plural(n, 'problem')
  return warnings ? `${problems}, ${plural(warnings, 'warning')}` : problems
}

/** What a closed session says of the items that nobody answered or confirmed. */
export const leftOpen = (n: number): string => `${n} left open at close`

/** One line for an area tile: what it owns and how much is covered. */
export function areaLine(a: { hold_reason: string | null, keys: number, covered: number }): string {
  if (a.hold_reason) return `held · ${plural(a.keys, 'key')} stay open`
  return a.keys ? `${a.covered} / ${a.keys} keys covered` : 'owns no keys'
}

/** Only https opens, as with a PR link: anything else stays text. */
export function safeUrl(url: string | null | undefined): string | null {
  return url && /^https:\/\/\S+$/.test(url) ? url : null
}

export type RegisterTab = 'requirements' | 'rules' | 'rulings' | 'questions' | 'check'
export const REGISTER_TABS: [RegisterTab, string][] = [
  ['requirements', 'Requirements'],
  ['rules', 'Rules and patterns'],
  ['rulings', 'Rulings'],
  ['questions', 'Questions'],
  ['check', 'Check'],
]

/** The tab the address asks for, else Requirements. */
export function registerTab(q: unknown): RegisterTab {
  return REGISTER_TABS.some(([k]) => k === q) ? q as RegisterTab : 'requirements'
}

/** The line beside a project's name on the home page: areas, keys by spec status, need you. */
export function projectLine(areas: number, g: Pick<ProjectGroup, 'summary'>): string {
  const p = g.summary
  const out = [plural(areas, 'area')]
  if (p) {
    out.push(`${plural(p.keys.total, 'key')}: ${keyParts(p.keys).map(k => `${k.n} ${k.label}`).join(', ')}`)
    out.push(`${p.needs_you} need${p.needs_you === 1 ? 's' : ''} you`)
    if (p.left_open) out.push(leftOpen(p.left_open))
  }
  return out.join(' · ')
}
