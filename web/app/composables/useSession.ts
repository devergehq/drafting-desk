// One session on screen: the package, the desk around it, and what the developer can do.
// The page provides it; every view and panel injects it.

import type { InjectionKey, Ref } from 'vue'
import { answeredText } from '~/utils/changes'
import type { Change } from '~/utils/changes'
import type { Unfinished } from '~/utils/close'
import type { Read } from '~/utils/shown'
import type { Closed, Desk, Outcome, Package, Point, SectionKey, Verdict } from '~/utils/types'

const chosenText = (option: string, point: string) => `Sent: ${option} on ${point}. The agent records the decision; you confirm it.`

export interface SessionCtx extends ChangesCtx {
  slug: Ref<string>
  pkg: Ref<Package | null>
  desk: Ref<Desk | null>
  /**
   * Whether the developer can act here: signed in, and the session is not closed. A closed
   * session is read-only until reopened, so every answer, confirm and message hides.
   */
  developer: Readonly<Ref<boolean>>
  /** The same, whether or not the session is closed: for Close and Reopen. */
  signedIn: Readonly<Ref<boolean>>
  /** Whether you can write to the agent here. That needs the sign-in, and no right to sign off. */
  canWrite: Readonly<Ref<boolean>>
  /** How the session ended, while it is closed. */
  closed: Readonly<Ref<Closed | null>>
  /** The Close sheet: open, with the outcome it starts on. */
  closing: Ref<{ outcome: Outcome | null } | null>
  closeSession: (outcome: Outcome, note: string, left: Unfinished[], read: Read[]) => Promise<boolean>
  reopen: () => Promise<void>
  busy: Ref<boolean>
  notice: Ref<string | null>
  reload: () => Promise<void>
  confirm: (items: { ref: string, hash: string }[]) => Promise<boolean>
  choose: (point: string, option: string, hash: string, note?: string) => Promise<void>
  /** Yes or no to the agent's note of an answer. True once it is recorded. */
  answerHeard: (q: Point, agreed: boolean) => Promise<boolean>
  /** Yes or no to withdrawing an answered question. `note` goes to the agent with a no. */
  answerWithdrawal: (q: Point, agreed: boolean, note: string) => Promise<boolean>
  /** `had`: the desk already had these words, under this number. Nothing was sent: ask. */
  say: (section: string, ref: string | null, body: string) => Promise<{ sent: boolean, had?: string }>
  notYet: (section: string, ref: string | null) => Promise<boolean>
  /** True once the agent has it. While it is false, keep what was typed. */
  reply: (id: number, verdict: Verdict, body?: string) => Promise<boolean>
  openSection: (key: SectionKey) => void
  openPoint: (ref: string) => void
  openBoard: () => void
  /** Open the page an item lives on and bring the item into view. */
  openItem: (section: SectionKey, ref: string) => void
  /** Put words in the agent panel's composer for the developer to finish and send. */
  draft: (text: string) => void
  /** What `draft` left for the composer to take. */
  drafted: Ref<string | null>
  /** Where this session's unsent words are kept, by form: see useDrafts. */
  draftKey: (form: string) => string
  /** Focus: the agent panel takes the width and the page folds into a pinned column. */
  focus: Ref<boolean>
  /** The question opened in place in the agent panel, if any. */
  asked: Ref<string | null>
  /** The option picked on that question and not confirmed yet, with the hash of the question it was
   *  picked on. Kept here because the card leaves the page while a message is written, and in Focus. */
  picked: Ref<{ hash: string, option: string } | null>
  /** The newest message id seen on the last visit, read once when the page opens. */
  since: Ref<number | null>
  /** Remember the newest message seen, for the next visit's marker. */
  seen: (id: number) => void
  /** "That's not why": send a write-up back with a note, bound to the hash shown. */
  notWhy: (decision: string, hash: string, note: string) => Promise<boolean>
  /** The trail to bring into view in the agent panel (by its point's ref). */
  trailAt: Ref<string | null>
  /** Show a point's trail in the agent panel. */
  openTrail: (point: string) => void
}

export const SESSION: InjectionKey<SessionCtx> = Symbol('session')

export function useSession(): SessionCtx {
  const ctx = inject(SESSION)
  if (!ctx) throw new Error('useSession outside a session page')
  return ctx
}

/** Build the context for the session page. */
export function makeSession(slug: Ref<string>, nav: { openSection: (k: SectionKey) => void, openPoint: (r: string) => void, openBoard: () => void, openItem: (k: SectionKey, r: string) => void, openTrail: () => void }): SessionCtx {
  const api = useDesk()
  const pkg = ref<Package | null>(null)
  const desk = ref<Desk | null>(null)
  const busy = ref(false)
  const notice = ref<string | null>(null)
  const unsaved = makeUnsaved(slug, (text) => { notice.value = text })
  const drafted = ref<string | null>(null)
  const draftKey = (form: string) => `session:${slug.value}:${form}`
  // Also while the panel is folded away.
  useUnsent(() => useDrafts().has(draftKey('panel')))
  const focus = ref(false)
  const asked = ref<string | null>(null)
  const picked = ref<{ hash: string, option: string } | null>(null)
  watch(asked, () => { picked.value = null }, { flush: 'sync' })
  const trailAt = ref<string | null>(null)
  // "New since you looked": the marker sits where the last visit left off, and stays put
  // for this visit, whatever the panel's mode.
  const seenKey = computed(() => `dd:seen:${slug.value}`)
  const since = ref<number | null>(null)
  if (import.meta.client) {
    const v = Number(localStorage.getItem(seenKey.value))
    since.value = Number.isFinite(v) && v > 0 ? v : null
  }

  async function reload() {
    const [p, d] = await Promise.all([api.pkg(slug.value), api.desk(slug.value)])
    knowNow(slug.value, p, d)
    pkg.value = p
    desk.value = d
  }

  /** `signs`: what the reader was shown and signs with it. `answers`: the question it
   *  answers, which then says itself that nothing was saved. */
  async function act<T extends object>(fn: () => Promise<T>, ok: (r: T) => string | null, signs: { ref: string, hash: string }[] = [], read = readOf(slug.value, signs), answers?: Change): Promise<boolean> {
    busy.value = true
    const question = answers && unsaved.of(answers)
    try {
      const r = await fn()
      notice.value = ok(r)
      unsaved.clear()
      // It is saved. A page that cannot be read again just now does not undo that.
      await reload().catch(() => {})
      return true
    }
    catch (e) {
      const say = () => {
        if (question) unsaved.say(question, e)
        else notice.value = failed('Nothing was saved', e)
      }
      unsaved.clear()
      say()
      if (read.length) await readAgain(e, read, reload).catch(() => {})
      // The question may be gone by now.
      say()
      return false
    }
    finally {
      busy.value = false
    }
  }

  const closed = computed(() => pkg.value?.session.closed ?? null)
  const closing = ref<{ outcome: Outcome | null } | null>(null)
  return {
    slug,
    pkg,
    desk,
    developer: computed(() => api.developer.value && !closed.value),
    signedIn: api.developer,
    canWrite: computed(() => api.signed.value && !closed.value),
    closed,
    closing,
    closeSession: async (outcome, note, left, read) => {
      // The closed banner says it all; no second notice under it.
      const ok = await act(() => api.close(slug.value, outcome, note, left, read), () => '', undefined, read)
      if (ok) {
        closing.value = null
        notice.value = null
      }
      return ok
    },
    reopen: async () => {
      await act(() => api.reopen(slug.value), () => 'Reopened. The agent can write to it again.')
    },
    busy,
    notice,
    unsaved,
    reload,
    // The hash sent is the one on screen, so an item an agent changed while the page was
    // open is refused (409) instead of confirmed unseen.
    confirm: items => act(() => api.confirm(slug.value, items), r => confirmedText(items.map(i => i.ref), r.confirmed.length), items),
    answerChange: (c, agreed, note) =>
      act(() => api.answerChange(slug.value, c, agreed, note), r => saved(r, answeredText(c, agreed)), undefined, readChange(slug.value, c), c),
    keepKey: ref => draftKey(`keep:${ref}`),
    choose: async (point, option, hash, note = '') => {
      await act(() => api.choose(slug.value, point, option, hash, note), r => saved(r, chosenText(option, point)), [{ ref: point, hash }])
    },
    answerHeard: (q, agreed) =>
      act(() => api.answerHeard(slug.value, q, agreed), r => saved(r, agreed ? chosenText(q.heard!.option, q.ref) : `${q.ref} is open again. The agent is told.`), undefined, readHeard(slug.value, q)),
    answerWithdrawal: (q, agreed, note) =>
      act(() => api.answerWithdrawal(slug.value, q, agreed, note), r => saved(r, agreed ? `${q.ref} is withdrawn. The agent is told.` : `${q.ref} stays, with your answer ${q.answer!.option}. The agent is told.`), undefined, readWithdrawal(slug.value, q)),
    say: async (section, ref, body) => {
      let had: string | undefined
      const ok = await act(() => api.say(slug.value, section, ref, body), (r) => {
        if (r.again) had = r.press
        return had ? null : 'Sent to the agent.'
      })
      return { sent: ok && !had, had }
    },
    notYet: (section, ref) =>
      act(() => api.notYet(slug.value, section, ref, 'Not yet: leave this open for now.'), r => saved(r, 'Sent to the agent.')),
    reply: (id, verdict, body = '') =>
      act(() => api.reply(slug.value, id, verdict, body), r => saved(r, verdict === 'accept' ? 'Accepted. The agent makes the change.' : 'Sent to the agent.')),
    openSection: nav.openSection,
    openPoint: nav.openPoint,
    openBoard: nav.openBoard,
    openItem: nav.openItem,
    draft: (text) => { drafted.value = text },
    drafted,
    draftKey,
    focus,
    asked,
    picked,
    since,
    notWhy: (decision, hash, note) =>
      act(() => api.notWhy(slug.value, decision, hash, note), r => saved(r, `Sent ${decision} back to the agent. Your choice stands.`), [{ ref: decision, hash }]),
    trailAt,
    openTrail: (point) => {
      trailAt.value = null
      nav.openTrail()
      nextTick(() => { trailAt.value = point })
    },
    seen: (id) => {
      if (!import.meta.client) return
      const was = Number(localStorage.getItem(seenKey.value)) || 0
      if (id > was) localStorage.setItem(seenKey.value, String(id))
    },
  }
}
