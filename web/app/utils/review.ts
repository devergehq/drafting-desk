// Everything waiting on the developer's confirmation, where it lives, and why it is back.
// Pure, so the unit tests can hold it.

import { changeOn } from './changes'
import type { Change } from './changes'
import { needsYou } from './desk'
import { shownHash } from './shown'
import type { AmendedCause, Link, OtherChoice, Package, ReconfirmCause, SectionKey, Status } from './types'

export type ReviewKind = 'Requirement' | 'Sheet' | 'Decision'

export interface ReviewItem {
  ref: string
  hash: string
  kind: ReviewKind
  text: string
  /** The page the item is shown on. */
  section: SectionKey
  status: Status
  links: Link[]
  changed: ReconfirmCause[]
  last_confirmed_at: string | null
  /** On a decision: questions that it settles with another option than they chose. */
  other?: OtherChoice[]
  /** It would replace or withdraw something confirmed: answered by itself, never with others. */
  change?: Change
}

/** A sheet drawn for a page lives there; any other sheet, and every decision, on Decisions. */
export function sheetSection(section: string | null | undefined): SectionKey {
  return (section ?? 'decisions') as SectionKey
}

/** Requirements first, then sheets, then decisions: the order a confirm has to go in. */
export function reviewItems(p: Package): ReviewItem[] {
  return [
    ...p.requirements.filter(needsYou).map(r => ({
      ref: r.ref, hash: r.content_hash, kind: 'Requirement' as const, text: r.text, section: 'requirements' as const,
      status: r.status, links: [], changed: r.changed ?? [], last_confirmed_at: r.last_confirmed_at ?? null,
    })),
    ...p.sheets.filter(needsYou).map(x => ({
      ref: x.ref, hash: x.content_hash, kind: 'Sheet' as const, text: x.title, section: sheetSection(x.section),
      status: x.status, links: x.links, changed: x.changed ?? [], last_confirmed_at: x.last_confirmed_at ?? null,
    })),
    ...p.decisions.filter(needsYou).map(d => ({
      ref: d.ref, hash: shownHash(d), kind: 'Decision' as const, text: `${d.title}: ${d.chosen.label}`, section: 'decisions' as const,
      status: d.status, links: d.links, changed: d.changed ?? [], last_confirmed_at: d.last_confirmed_at ?? null, other: d.other_choice,
    })),
  ].map((i) => {
    const change = changeOn(p, i.ref)
    return change ? { ...i, change } : i
  })
}

/** How many items on one page wait for confirmation. */
export function toConfirmIn(p: Package, key: SectionKey): number {
  return reviewItems(p).filter(i => i.section === key).length
}

/** "28 Nov", from a stored UTC time. */
export function shortDate(iso: string | null): string {
  if (!iso) return ''
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })
}

const KIND_WORD: Record<ReviewKind, string> = { Requirement: 'requirement', Sheet: 'sheet', Decision: 'decision' }

/** Why this item depends on a requirement, in its own link's words. */
export function reliance(c: { requirement: string, role: string | null, rationale: string }, kind: ReviewKind): string {
  const why = c.rationale.trim()
  if (!why) return `Linked to ${c.requirement} (no reason recorded)`
  const verb = c.role === 'illustrates' ? 'illustrates' : 'relies on'
  return `This ${KIND_WORD[kind]} ${verb} ${c.requirement} for: ${why}`
}

/** "Amended 27 Nov: keyed network id · amended 29 Nov: leads via visitor_id" */
export function stepsLine(c: AmendedCause): string {
  return c.steps.map(st => `amended ${shortDate(st.at)}: ${st.reason}`).join(' · ').replace(/^a/, 'A')
}

/** One line for a cause that is not a requirement amendment. */
export function causeText(c: Exclude<ReconfirmCause, AmendedCause>, item: { kind: ReviewKind, last_confirmed_at: string | null }): string {
  switch (c.kind) {
    case 'linked':
      return `Now also answers ${c.requirement}, linked on ${shortDate(c.at)}`
    case 'revised':
      return c.at
        ? `The agent revised this ${KIND_WORD[item.kind]} on ${shortDate(c.at)} (now r${c.revision})`
        : `The agent revised this ${KIND_WORD[item.kind]} (now r${c.revision}); this store did not record when`
    case 'unknown':
      return `Changed since you confirmed it${item.last_confirmed_at ? ` on ${shortDate(item.last_confirmed_at)}` : ''}; the record does not say what`
  }
}

/** A dependent row inside a group: the item, and its causes other than the group's. */
export interface Dependent { item: ReviewItem, cause: AmendedCause, others: ReconfirmCause[] }

export type ReviewBlock =
  | { kind: 'group', requirement: string, change: AmendedCause, head: ReviewItem | null, dependents: Dependent[] }
  | { kind: 'item', item: ReviewItem }

function amendedOf(i: ReviewItem): AmendedCause[] {
  return i.changed.filter((c): c is AmendedCause => c.kind === 'amended')
}

/**
 * One block per requirement change that sent sheets or decisions back, then every other item.
 * A group shows the change once: the requirement's own row if it waits too, else a header.
 * An item that depends on two amended requirements sits in the first group and names the other.
 */
export function groupReview(items: ReviewItem[]): ReviewBlock[] {
  const groups = new Map<string, Extract<ReviewBlock, { kind: 'group' }>>()
  const grouped = new Set<string>()
  for (const i of items) {
    if (i.kind === 'Requirement' || i.status !== 'needs_reconfirm') continue
    const [first] = amendedOf(i)
    if (!first) continue
    let g = groups.get(first.requirement)
    if (!g) {
      g = { kind: 'group', requirement: first.requirement, change: first, head: null, dependents: [] }
      groups.set(first.requirement, g)
    }
    g.dependents.push({ item: i, cause: first, others: i.changed.filter(c => c !== first) })
    grouped.add(i.ref)
  }
  for (const g of groups.values()) {
    const head = items.find(i => i.ref === g.requirement && i.status === 'needs_reconfirm') ?? null
    if (head) {
      g.head = head
      grouped.add(head.ref)
      // The requirement's own change, since its own last confirm, is the one to show.
      g.change = amendedOf(head)[0] ?? g.change
    }
  }
  const out: ReviewBlock[] = []
  const placed = new Set<string>()
  for (const i of items) {
    if (!grouped.has(i.ref)) { out.push({ kind: 'item', item: i }); continue }
    const g = groups.get(i.kind === 'Requirement' ? i.ref : amendedOf(i)[0]!.requirement)
    if (g && !placed.has(g.requirement)) { out.push(g); placed.add(g.requirement) }
  }
  return out
}

/** Whether a dependent's own diff differs from the group's (it was confirmed at another time). */
export function sameChange(a: AmendedCause, b: AmendedCause): boolean {
  return a.previous_text === b.previous_text && a.new_text === b.new_text
}
