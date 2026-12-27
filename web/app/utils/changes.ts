// A change to something the developer confirmed (0.15.0): the agent asks, the item stays in
// force, and the developer answers. Pure, so the unit tests can hold it.
import { wordDiff } from './diff'
import type { DiffPart } from './diff'
import { shownHash } from './shown'
import type { Link, Package, Status, Waiting, WaitingEdit } from './types'

/** A question to answer, asked on the new item, or on the one that would go. */
export interface Change {
  id: number
  /** The item in force. */
  old: { ref: string, hash: string, title: string, confirmed_at: string | null }
  /** What would replace it. Null: the agent asks to edit or to withdraw it. */
  by: { ref: string, hash: string } | null
  reason: string
  /** The edit it asks for, beside what the item says now. */
  edit?: { to: WaitingEdit, was: { text: string, intent: string, body: string, mermaid: string } }
  /** Confirmed items that need confirming again after a yes, because they are linked to it. */
  affects?: string[]
}

interface Item { ref: string, content_hash: string, noted_hash?: string, status: Status, last_confirmed_at: string | null, waiting?: Waiting | null, replaces?: { id: number, ref: string } | null, title?: string, text?: string, intent?: string | null, body?: string, mermaid?: string, links?: Link[] }

const find = (p: Package, ref: string): Item | undefined =>
  [...p.requirements, ...p.sheets, ...p.decisions].find(x => x.ref === ref)

/** Whether it carries a question itself: the agent asks to edit or to withdraw it. */
export const asksHere = (x: { waiting?: Waiting | null }): boolean => !!x.waiting && !x.waiting.by
/** Whether the agent asks to withdraw it. */
export const asksOut = (x: { waiting?: Waiting | null }): boolean => asksHere(x) && !x.waiting!.edit
/** Whether the agent asks to edit it. */
export const asksEdit = (x: { waiting?: Waiting | null }): boolean => asksHere(x) && !!x.waiting!.edit

/** The question the developer answers on this item, if there is one. */
export function changeOn(p: Package, ref: string): Change | null {
  const x = find(p, ref)
  const old = x?.replaces ? find(p, x.replaces.ref) : x && asksHere(x) ? x : undefined
  if (!x || !old) return null
  const to = x.replaces ? null : x.waiting!.edit
  return {
    id: x.replaces?.id ?? x.waiting!.id,
    old: { ref: old.ref, hash: shownHash(old), title: old.title ?? old.text ?? '', confirmed_at: old.last_confirmed_at },
    by: x.replaces ? { ref: x.ref, hash: shownHash(x) } : null,
    // The agent may have left out the full stop, and a sentence follows.
    reason: x.replaces ? '' : x.waiting!.reason.replace(/[^.!?…]$/, '$&.'),
    ...(to && {
      edit: { to, was: { text: x.text ?? '', intent: x.intent ?? '', body: x.body ?? '', mermaid: x.mermaid ?? '' } },
      affects: to.text === undefined
        ? []
        : [...p.sheets, ...p.decisions].filter(i => i.status === 'confirmed' && i.links.some(l => !l.area && l.requirement === ref)).map(i => i.ref),
    }),
  }
}

/** A text before and after the edit, each with the words that differ marked. */
export interface EditedText { key: 'text' | 'intent' | 'body', name: string, was: DiffPart[], now: DiffPart[] }

/** Comparing words takes time and memory by the square of the length: beyond this, no marks. */
const LONG = 20_000

export function editedTexts(c: Change): EditedText[] {
  if (!c.edit) return []
  const { to, was } = c.edit
  const names = { text: '', intent: 'How it is read', body: 'The sheet\'s text' }
  return (['text', 'intent', 'body'] as const).flatMap((key) => {
    const now = to[key]
    if (now === undefined) return []
    const same = (text: string): DiffPart[] => text ? [{ op: 'same', text }] : []
    if (was[key].length + now.length > LONG) return [{ key, name: names[key], was: same(was[key]), now: same(now) }]
    const parts = wordDiff(was[key], now)
    return [{ key, name: names[key], was: parts.filter(p => p.op !== 'add'), now: parts.filter(p => p.op !== 'del') }]
  })
}

/** The requirements to confirm before a yes: the desk would refuse it. */
export function confirmFirst(p: Package, c: Change): string[] {
  const x = find(p, c.by?.ref ?? c.old.ref)
  if (!x || (!c.by && !c.edit)) return []
  const linked = [...(x.links ?? []).filter(l => !l.area).map(l => l.requirement), ...(c.edit?.to.links ?? []).map(l => l.requirement)]
  return p.requirements.filter(r => linked.includes(r.ref) && (r.status === 'proposed' || r.status === 'needs_reconfirm')).map(r => r.ref)
}

/** "R-1, R-2 and S-1". */
export const refList = (refs: string[]) => refs.length < 2 ? refs.join('') : `${refs.slice(0, -1).join(', ')} and ${refs.at(-1)}`

/** What a yes does to what is linked to it. Empty when it does nothing. */
export function affectsText(c: Change): string {
  if (!c.affects?.length) return ''
  const [need, are] = c.affects.length === 1 ? ['needs', 'it is'] : ['need', 'they are']
  return `If you agree, ${refList(c.affects)} ${need} confirming again, because ${are} linked to ${c.old.ref}.`
}

/** Everything the question is about, as shown: a yes and a no are both for exactly this. */
export const seenIn = (c: Change): { ref: string, hash: string }[] =>
  [c.old, ...(c.by ? [c.by] : [])].map(({ ref, hash }) => ({ ref, hash }))

const longDay = (iso: string) => new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })

/** What it says, before the buttons. A withdrawal's reason is the agent's own words, shown apart. */
export function changeText(c: Change): string {
  if (c.edit) return 'The agent wants to change this. The confirmed version stays in force until you agree.'
  if (!c.by) return 'It stays in force until you agree.'
  const on = c.old.confirmed_at ? ` on ${longDay(c.old.confirmed_at)}` : ''
  return `Replaces ${c.old.ref}, which you confirmed${on}. ${c.old.ref} stays in force until you confirm this.`
}
export const yesLabel = (c: Change) => c.edit ? `Confirm the change to ${c.old.ref}` : c.by ? `Confirm ${c.by.ref} and replace ${c.old.ref}` : `Withdraw ${c.old.ref}`
export const noLabel = (c: Change) => c.edit ? `No, keep ${c.old.ref} as it is` : c.by ? `No, keep ${c.old.ref}` : `Keep ${c.old.ref}`

/** What to say once it is answered. */
export function answeredText(c: Change, agreed: boolean): string {
  if (c.edit) return agreed ? `Confirmed the change to ${c.old.ref}.` : `${c.old.ref} stays as it is. The agent is told.`
  if (agreed) return c.by ? `Confirmed ${c.by.ref}. It replaces ${c.old.ref}.` : `${c.old.ref} is withdrawn.`
  return c.by ? `${c.old.ref} stays. ${c.by.ref} is withdrawn, and the agent is told.` : `${c.old.ref} stays. The agent is told.`
}

/** Why C does not answer it. */
export const notByKey = (c: Change) => `C does not answer this. Press ${onlyNo(c) ? '' : `"${yesLabel(c)}" or `}"${noLabel(c)}".`

/** Why a yes is no longer possible: a requirement that a new link names was withdrawn. Else empty. */
export function onlyNo(c: Change): string {
  const gone = c.edit?.to.links.filter(l => l.withdrawn).map(l => l.requirement) ?? []
  return gone.length ? `${refList(gone)} ${gone.length === 1 ? 'was' : 'were'} withdrawn after the agent asked for this, so you can only keep ${c.old.ref} as it is.` : ''
}

// Many edits in one list (DEV-1791): only edits of requirements, whose words fit side by side.

/** The edits of confirmed requirements that wait. */
export const waitingEdits = (p: Package): Change[] =>
  p.requirements.filter(asksEdit).map(r => changeOn(p, r.ref)!)

/** What else waits here, for the line that says it is not in the list. */
export function otherChanges(p: Package): string[] {
  const all: Item[] = [...p.requirements, ...p.sheets, ...p.decisions]
  return all.flatMap((x) => {
    const c = p.requirements.some(r => r.ref === x.ref) && asksEdit(x) ? null : changeOn(p, x.ref)
    return !c ? [] : c.edit ? [`the change to ${c.old.ref}`] : c.by ? [`the replacement of ${c.old.ref}`] : [`the withdrawal of ${c.old.ref}`]
  })
}
export const editsTitle = (n: number) => n === 1 ? 'A change to a requirement you confirmed' : `Changes to ${n} requirements you confirmed`

/** Above the button: what the press takes, and what it leaves. `unseen`: not shown yet. */
export function tickedText(ticked: number, unticked: number, unseen: number): string {
  return [
    `${ticked} ticked.`,
    unticked && `${unticked} not ticked: ${unticked === 1 ? 'it keeps' : 'they keep'} waiting.`,
    unseen && `${unseen} not shown yet.`,
  ].filter(Boolean).join(' ')
}

/** What a yes to all of these does to what is linked to them. */
export function allAffectText(these: Change[]): string {
  const refs = [...new Set(these.flatMap(c => c.affects ?? []))]
  if (!refs.length) return ''
  const one = these.length === 1
  return `If you confirm ${one ? 'this' : 'these'}, ${refList(refs)} ${refs.length === 1 ? 'needs' : 'need'} confirming again, because ${refs.length === 1 ? 'it is' : 'they are'} linked to ${one ? 'it' : 'them'}.`
}
export const agreeLabel = (n: number) => n === 0 ? 'Tick the changes you agree to' : n === 1 ? 'Confirm the ticked change' : `Confirm the ${n} ticked changes`

export function agreedText(refs: string[], left: number): string {
  const done = `Confirmed the ${refs.length === 1 ? 'change' : 'changes'} to ${refList(refs)}.`
  return left ? `${done} ${left === 1 ? '1 change still waits' : `${left} changes still wait`}.` : done
}

/** The edit that the desk refused all of them for, if that is why: its words are others now. */
export const refusedFor = (e: unknown): string | null =>
  e instanceof Error ? /^(\S+) changed since you looked at it/.exec(e.message)?.[1] ?? null : null
export const editChangedText = (ref: string) => `Nothing was saved: the agent changed the edit of ${ref}. Read it again, then tick it.`
