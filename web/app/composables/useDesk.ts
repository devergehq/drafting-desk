import type { About, Desk, LinearMirror, Outcome, Package, Point, PreviewFile, ProjectQuestion, ProjectSummary, ProjectView, Ruling, Session, SessionSummary, Verdict } from '~/utils/types'
import { NoAnswer, call } from '~/utils/call'
import { seenIn } from '~/utils/changes'
import type { Change } from '~/utils/changes'
import type { Unfinished } from '~/utils/close'
import { Presses } from '~/utils/once'
import type { Read, Then } from '~/utils/shown'

/**
 * Dev preview only: `?fixture` in the address serves the project-mode fixtures in
 * web/fixtures instead of the binary, so the pages can be seen before the store has a
 * project. Dropped from the built dashboard (`import.meta.dev` is false there).
 */
async function fixture<T>(name: 'sessions' | 'projects' | 'project'): Promise<T | null> {
  if (import.meta.dev) {
    // Sticky for the tab, so a link followed from a fixture page stays on fixtures.
    if (new URLSearchParams(window.location.search).has('fixture')) sessionStorage.setItem('dd:fixture', '1')
    if (!sessionStorage.getItem('dd:fixture')) return null
    const all = { sessions: () => import('../../fixtures/sessions.json'), projects: () => import('../../fixtures/projects.json'), project: () => import('../../fixtures/project.json') }
    return (await all[name]()).default as T
  }
  return null
}

/** What was said about a change that was made, or may have been, until it is saved. */
const open = new Map<string, NoAnswer>()
/** The state in which the page last saw a session (by its slug) and each item (`slug/ref`). A change
 *  without a number is the same one again only while what it is about is in the same state. */
const states = new Map<string, string>()
/** Everything the developer signs or sends: only from a press that counts, and once. It is never
 *  sent again by itself: without an answer nobody knows whether the desk has it. */
async function write<T>(path: string, body: object, about: string[] = []): Promise<T> {
  spendPress()
  const sent = JSON.stringify(body)
  // The same change sent again. A number is in it, where it has one.
  const change = [path, sent, ...about.map(a => states.get(a))].join('\n')
  try {
    const r = await call<T>(path, { method: 'POST', body: sent })
    open.delete(change)
    for (const a of about) states.set(a, `${states.get(a)}, then saved`)
    return r
  }
  catch (e) {
    if (!(e instanceof NoAnswer) || e.says === 'no_right') useSignIn().askAgain()
    const before = open.get(change)
    if (!(e instanceof NoAnswer) || e.kind === 'stopped') {
      // Refused now, which says nothing about the one before. The reader needs the reason as well.
      if (before) throw new NoAnswer(`${before.message} ${e instanceof Error ? e.message : String(e)}`, before.kind, before.says)
      throw e
    }
    const maybe = e.kind === 'unreachable' || e.says === 'done' || e.says === 'unknown'
    // "Nothing was done" and "cannot be reached" are about this press only: the one before it may
    // have been recorded.
    if (before && (!maybe || before.says === 'done')) throw before
    if (maybe) {
      const told = e.kind === 'said' ? e : new NoAnswer(`${e.message}. It may or may not be saved: check before you press again.`, e.kind)
      open.set(change, told)
      throw told
    }
    throw e
  }
}
const kept = () => {
  try { return window.localStorage }
  catch { return null }
}
const presses = new Presses(kept())
/**
 * The same, for what would be recorded a second time if it were sent again: see utils/once.ts.
 * Confirming, closing and reopening need no number: the desk skips or refuses a repeat.
 * `asks`: the reader's own words, which they may mean to send twice. When the desk has them already
 * the reader is asked, and the number stays until they have answered.
 */
async function record<T>(path: string, body: object, { adds = false, asks = false } = {}): Promise<T & { again?: boolean, press: string }> {
  const press = presses.number(path, JSON.stringify(body), adds)
  const r = await write<T & { again?: boolean }>(path, { ...body, press })
  if (!asks || !r.again) presses.done(press)
  return { ...r, press }
}
const words = { adds: true, asks: true }
/** For what the reader signs: only as they were shown it. One rule, for every control and key. */
async function sign<T>(items: Read[], then: Then, send: () => Promise<T>): Promise<T> {
  asRead(items, then)
  return send()
}
export function useDesk() {
  return {
    ...useSignIn(),
    sessions: async () => ((await fixture<{ sessions: SessionSummary[] }>('sessions')) ?? await call<{ sessions: SessionSummary[] }>('/api/sessions')).sessions,
    /** The projects (0.7.0). A binary from before project mode has no route: none, then. */
    projects: async (): Promise<ProjectSummary[]> => {
      const r = (await fixture<{ projects: ProjectSummary[] }>('projects')) ?? await call<{ projects: ProjectSummary[] } | ProjectSummary[]>('/api/projects').catch((e) => {
        // No answer is not "none".
        if (e instanceof NoAnswer) throw e
        return []
      })
      return Array.isArray(r) ? r : r.projects
    },
    project: async (slug: string) => (await fixture<ProjectView>('project')) ?? call<ProjectView>(`/api/projects/${encodeURIComponent(slug)}`),
    /** What `project export` would write now, with each file's readiness. Writes nothing. */
    preview: async (slug: string) => (await call<{ files: PreviewFile[] }>(`/api/projects/${encodeURIComponent(slug)}/preview`)).files,
    /** The Linear mirror, with one area's links when named. Null from a binary before 0.9.0. */
    linear: (slug: string, area?: string) =>
      call<LinearMirror>(`/api/projects/${encodeURIComponent(slug)}/linear${area ? `/${encodeURIComponent(area)}` : ''}`).catch(() => null),
    /** Raise a question for its owner, as a draft AREA-Qn. The developer's alone. */
    raiseQuestion: (slug: string, q: { area: string, question: string, owner: string, keys: string[] }) =>
      record<{ question: ProjectQuestion }>(`/api/projects/${encodeURIComponent(slug)}/questions`, q, words),
    /** Answer a question: recorded on it and as a ruling with the same ref. */
    answerQuestion: (slug: string, q: ProjectQuestion, answer: string) =>
      sign([readQuestion(slug, q)], 'answer', () => record<{ question: ProjectQuestion, ruling: Ruling }>(`/api/projects/${encodeURIComponent(slug)}/questions/${encodeURIComponent(q.ref)}/answer`, { answer, question: q.question, keys: q.keys })),
    pkg: async (slug: string) => {
      const p = await call<Package>(`/api/sessions/${encodeURIComponent(slug)}`)
      for (const i of [...p.requirements, ...p.sheets, ...p.decisions]) states.set(`${slug}/${i.ref}`, `${'revision' in i ? i.revision : ''} ${i.last_confirmed_at}`)
      return p
    },
    desk: async (slug: string) => {
      const d = await call<Desk>(`/api/sessions/${encodeURIComponent(slug)}/desk`)
      states.set(slug, `${d.closes.length}`)
      return d
    },
    /** What is running: version, commit, store, schema, address, start, and the session. */
    about: (slug?: string | null) => call<About>(slug ? `/api/about?session=${encodeURIComponent(slug)}` : '/api/about'),
    /** Confirm exactly these items, as shown: each with the content hash that was on screen. */
    confirm: (slug: string, items: { ref: string, hash: string, label?: string, panel?: boolean }[]) =>
      sign(readOf(slug, items), 'confirm', () => write<{ confirmed: string[] }>(`/api/sessions/${encodeURIComponent(slug)}/confirm`, { items: items.map(({ ref, hash }) => ({ ref, hash })) }, items.map(i => `${slug}/${i.ref}`))),
    /** Agree to a change of something confirmed, or keep it as it is: for both items as shown. */
    answerChange: (slug: string, c: Change, agreed: boolean, note: string) =>
      sign(readChange(slug, c), 'answer', () => record<{ agreed: boolean }>(`/api/sessions/${encodeURIComponent(slug)}/changes/${c.id}`, { agreed, seen: seenIn(c), note })),
    /** Agree to these edits of confirmed requirements, each as shown: all of them or none. */
    agreeToEdits: (slug: string, these: Change[]) =>
      sign(these.flatMap(c => readChange(slug, c)), 'tick it', () => record<{ agreed: string[] }>(`/api/sessions/${encodeURIComponent(slug)}/changes`, { agreed: these.map(c => ({ id: c.id, seen: seenIn(c) })) })),
    /** Close the session out, Shipped or Dropped. The developer's alone, like confirming. */
    close: (slug: string, outcome: Outcome, note: string, left: Unfinished[], read: Read[]) =>
      sign(read, 'close', () => write<{ session: Session }>(`/api/sessions/${encodeURIComponent(slug)}/close`, { outcome, note, left: left.map(({ ref, hash }) => ({ ref, hash })) }, [slug])),
    reopen: (slug: string) =>
      write<{ session: Session }>(`/api/sessions/${encodeURIComponent(slug)}/reopen`, {}, [slug]),
    /** Write to the agent. It reads this with `drafting-desk inbox`. */
    say: (slug: string, section: string, ref: string | null, body: string) =>
      record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/messages`, { section, ref, body }, words),
    /** "Not yet": an answer that stands until another message or an option chosen there. */
    notYet: (slug: string, section: string, ref: string | null, body: string) =>
      record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/messages`, { section, ref, body, stands: true }, { adds: true }),
    /** The reader has said what to do with words the desk already had: sent now, they are new. */
    answered: (press: string) => presses.done(press),
    /**
     * Answer an open point with one option, bound to the point as shown. This sends the
     * answer to the agent; the agent records the decision, and you confirm that.
     */
    choose: (slug: string, point: string, option: string, hash: string, note = '') =>
      sign(readOf(slug, [{ ref: point, hash }]), 'choose', () => record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/points/${encodeURIComponent(point)}/choose`, { option, hash, note })),
    /** Yes or no to what the agent noted as an answer from the conversation. A yes is the answer. */
    answerHeard: (slug: string, q: Point, agreed: boolean) =>
      sign(readHeard(slug, q), 'answer', () => record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/points/${encodeURIComponent(q.ref)}/heard/${q.heard!.id}`, { agreed })),
    /** Yes or no to withdrawing a question that is answered, beside the answer as shown. */
    answerWithdrawal: (slug: string, q: Point, agreed: boolean, note: string) =>
      sign(readWithdrawal(slug, q), 'answer', () => record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/points/${encodeURIComponent(q.ref)}/withdrawal/${q.withdrawal!.id}`, { agreed, option: q.answer!.option, note })),
    notWhy: (slug: string, decision: string, hash: string, note = '') =>
      sign(readOf(slug, [{ ref: decision, hash }]), 'send', () => record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/decisions/${encodeURIComponent(decision)}/not-why`, { hash, note })),
    reply: (slug: string, id: number, verdict: Verdict, body = '') =>
      record<{ id: number }>(`/api/sessions/${encodeURIComponent(slug)}/messages/${id}/reply`, { verdict, body }),
  }
}
