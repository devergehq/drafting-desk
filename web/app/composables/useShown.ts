import { seenIn } from '~/utils/changes'
import type { Change } from '~/utils/changes'
import { isWaiting } from '~/utils/desk'
import { Shown, shownHash } from '~/utils/shown'
import type { Read, Then } from '~/utils/shown'
import type { Desk, Package, Point, ProjectQuestion, Requirement } from '~/utils/types'

// One for the whole page, whatever component shows the item.
const shown = new Shown(shallowReactive(new Map()))
export const useShown = () => shown

/** An item of a session, by its ref, as the page shows it. */
export const readOf = (slug: string, items: { ref: string, hash: string, label?: string, panel?: boolean }[]): Read[] =>
  items.map(i => ({ id: `${slug}/${i.ref}`, label: i.label ?? i.ref, hash: i.hash, ...(i.panel && { panel: true }) }))
/** The question about a change, apart from its items: the agent can ask again, for another reason,
 *  while they stay as they are. */
export const readAsked = (slug: string, c: Change): Read =>
  ({
    id: `${slug}/${c.old.ref} asked`,
    label: c.by || c.edit ? `The question about ${c.old.ref}` : `The request to withdraw ${c.old.ref}`,
    // An edit is never changed itself: a further one is a new question, with a new number.
    hash: JSON.stringify([c.id, c.reason]),
    ...(c.edit && { changed: 'The agent changed this edit' }),
  })
/** All that an answer to it is for. */
export const readChange = (slug: string, c: Change): Read[] => [...readOf(slug, seenIn(c)), readAsked(slug, c)]
/** What the agent noted as the reader's answer: with a new note it is another question. */
export const readHeard = (slug: string, q: Point): Read[] => [
  ...readOf(slug, [{ ref: q.ref, hash: q.content_hash }]),
  ...(q.heard ? [{ id: `${slug}/${q.ref} heard`, label: `The agent's note on ${q.ref}`, hash: JSON.stringify([q.heard.id, q.heard.option, q.heard.words]) }] : []),
]
/** The agent's request to withdraw a question that the reader answered, beside that answer. */
export const readWithdrawal = (slug: string, q: Point): Read[] => [
  ...readOf(slug, [{ ref: q.ref, hash: q.content_hash }]),
  ...(q.withdrawal ? [{ id: `${slug}/${q.ref} withdrawal`, label: `The request to withdraw ${q.ref}`, hash: JSON.stringify([q.withdrawal.id, q.withdrawal.reason, q.answer?.option]) }] : []),
]
/** A project's question: it has no hash, so its own words stand for it. */
export const readQuestion = (project: string, q: ProjectQuestion): Read =>
  ({ id: `project ${project}/${q.ref}`, label: q.ref, hash: JSON.stringify([q.question, q.keys]) })

/** What the desk says now about everything that is signed by its hash. */
export function knowNow(slug: string, p: Package, d?: Desk, label = (r: Requirement) => r.ref) {
  const id = (ref: string) => `${slug}/${ref}`
  shown.know([
    ...p.requirements.map(r => ({ id: id(r.ref), label: label(r), hash: r.content_hash })),
    ...[...p.sheets, ...p.decisions].map(i => ({ id: id(i.ref), label: i.ref, hash: shownHash(i), waits: isWaiting(i.status), rests: i.links.map(l => id(l.requirement)) })),
    ...(d?.points ?? []).map(q => ({ id: id(q.ref), label: q.ref, hash: q.content_hash })),
  ])
}

/** `v-shows="items"`, on whatever shows the words of something that can be signed, whether or not
 *  it can be signed now: a button that appears later has then nothing to remember for itself. */
export const shows = {
  mounted(el: HTMLElement, b: { value: Read[] }) { shown.show(el, b.value) },
  updated(el: HTMLElement, b: { value: Read[] }) { shown.show(el, b.value) },
  beforeUnmount(el: HTMLElement) { shown.hide(el) },
}

/** Before each write that signs something: throws, and nothing is sent, when any of it changed
 *  after the reader was shown it. */
export function asRead(items: Read[], then: Then) {
  const changed = shown.changed(items)
  if (!changed.length) return
  const text = shown.text(changed, then)
  shown.told(changed)
  throw new Error(text)
}

/** Nothing was recorded: read the desk again. If it refused for a change that the page had not
 *  heard of, the reader has now been told. After any other failure they have not. */
export async function readAgain(e: unknown, items: Read[], load: () => Promise<unknown>) {
  await load()
  await nextTick()
  if (e instanceof Error && e.message.includes('changed since you looked at it')) shown.told(shown.changed(items))
}
