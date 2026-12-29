import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { call, failed } from '../app/utils/call'
import type { NoAnswer } from '../app/utils/call'

// What Millryte answers in place of the desk, on a Mac that uses the records on another one: a
// sentence as plain text, and a word for it in `Millryte-Says`.
const SAID = [
  ['unreachable', 503, 'Tower cannot be reached right now.'],
  ['unreachable', 502, 'Tower gave an answer for Drafting Desk that cannot be shown here.'],
  ['not_done', 503, 'The link to Tower broke before this arrived. Nothing was done.'],
  ['not_done', 413, 'This is too large to send to Tower: at most 4 MB. Nothing was done.'],
  ['not_done', 400, 'This request cannot be passed on to Tower.'],
  ['done', 502, 'This was done. Load the page again.'],
  ['unknown', 502, 'It is not known whether this was done. Load the page again and look.'],
  ['no_right', 403, 'This Mac may not sign off. You can allow that in Millryte on Tower. Nothing was done.'],
] as const
const from = (word: string | null, status: number, text: string) => new Response(`${text}\n`, {
  status, headers: { 'content-type': 'text/plain; charset=utf-8', ...(word === null ? {} : { 'millryte-says': word }) },
})

// Nuxt hands these to the page's code by itself; here they are given by hand.
const asked = vi.fn()
vi.stubGlobal('ref', (value: unknown) => ({ value }))
vi.stubGlobal('computed', (get: () => unknown) => ({ get value() { return get() } }))
vi.stubGlobal('readonly', (r: unknown) => r)
vi.stubGlobal('spendPress', () => {})
vi.stubGlobal('asRead', () => {})
vi.stubGlobal('readOf', () => [])
vi.stubGlobal('useSignIn', () => ({ askAgain: asked }))
const { useDesk } = await import('../app/composables/useDesk')

/** The error of something that has to fail. */
const failure = (p: Promise<unknown>) => p.then(() => { throw new Error('it did not fail') }, (e: unknown) => e as NoAnswer)

describe('an answer of Millryte itself', () => {
  const sent = vi.fn()
  const answer = (make: () => Response) => vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
    sent(path, init.method ?? 'GET', init.body ? JSON.parse(init.body as string) : null)
    return make()
  })
  beforeEach(() => { sent.mockClear(); asked.mockClear() })

  it.each(SAID)('%s (%i) is shown as it is when something is read', async (word, status, text) => {
    answer(() => from(word, status, text))
    for (const read of [() => call('/api/x'), () => useDesk().projects(), () => useDesk().desk('s')]) {
      expect(await failure(read())).toMatchObject({ kind: 'said', says: word, message: text })
    }
  })

  it.each(SAID)('%s (%i) is shown as it is after a change, and nothing is said about it besides', async (word, status, text) => {
    answer(() => from(word, status, text))
    const words = `${word} ${status}`
    const e = await failure(useDesk().say('s', 'board', null, words))
    expect(e).toMatchObject({ says: word, message: text })
    expect(failed('Nothing was saved', e)).toBe(text)
    expect(failed('Your answer on D-1 was not saved', e, 'D-1')).toBe(`Your answer on D-1: ${text}`)
    // Not sent again by itself.
    expect(sent).toHaveBeenCalledTimes(1)
    // The right may have been taken away meanwhile: then the desk says so as well.
    expect(asked).toHaveBeenCalledTimes(word === 'no_right' ? 1 : 0)

    // Pressed again it has the same number, so it is not recorded twice.
    answer(() => Response.json({ id: 1 }))
    await useDesk().say('s', 'board', null, words)
    const [first, second] = sent.mock.calls.map(c => c[2].press)
    expect(first).toMatch(/^[0-9a-f]{32}$/)
    expect(second).toBe(first)
  })

  /** What the page says after each of these answers to the same press, made again and again. */
  async function said(words: string, ...answers: (() => Response)[]) {
    const all: string[] = []
    for (const a of answers) {
      answer(a)
      all.push(await useDesk().say('s', 'board', null, words).then(() => 'saved', (e: unknown) => failed('Nothing was saved', e)))
    }
    return all
  }
  const [NOT_DONE, DONE, UNKNOWN, NO_RIGHT] = [SAID[2], SAID[5], SAID[6], SAID[7]]

  it.each([UNKNOWN, DONE])('%s (%i): the same press, made again and not done, does not take that back', async (word, status, text) => {
    const first = () => from(word, status, text)
    const again = [() => from(...NOT_DONE), () => from(...SAID[0]), () => from(...NO_RIGHT)]
    expect(await said(`first ${text}`, first, ...again)).toEqual([text, text, text, text])
    // The right may have gone all the same.
    expect(asked).toHaveBeenCalledTimes(1)
    // Confirming has no number.
    const confirm = () => failure(useDesk().confirm('s', [{ ref: 'R-1', hash: text }]))
    answer(first)
    expect((await confirm()).message).toBe(text)
    answer(() => from(...NOT_DONE))
    expect((await confirm()).message).toBe(text)
  })
  it('nor does it when the page itself got no answer the first time', async () => {
    const [first, second] = await said('no answer', () => { throw new Error('gone') }, () => from(...NOT_DONE))
    expect(first).toBe('The desk did not answer: gone. It may or may not be saved: check before you press again.')
    expect(second).toBe(first)
  })
  it('what is learned later counts, and is not forgotten for less', async () => {
    const saved = () => Response.json({ id: 1 })
    const refuses = () => Response.json({ error: 'It changed.' }, { status: 409 })
    const [unknown, notDone, done] = [UNKNOWN, NOT_DONE, DONE].map(s => () => from(s[0], s[1], s[2])) as [() => Response, () => Response, () => Response]
    expect(await said('later 1', unknown, done, notDone)).toEqual([UNKNOWN[2], DONE[2], DONE[2]])
    expect(await said('later 2', unknown, saved, notDone)).toEqual([UNKNOWN[2], 'saved', NOT_DONE[2]])
    expect(await said('later 3', done, unknown)).toEqual([DONE[2], DONE[2]])
    // The desk refuses the second one: its reason is shown as well.
    expect(await said('later 4', unknown, refuses, notDone)).toEqual([UNKNOWN[2], `${UNKNOWN[2]} It changed.`, UNKNOWN[2]])
  })
  it('once it is saved, the same change made later stands for itself', async () => {
    const confirm = () => useDesk().confirm('s', [{ ref: 'R-1', hash: 'saved' }])
    answer(() => from(...UNKNOWN))
    expect((await failure(confirm())).message).toBe(UNKNOWN[2])
    answer(() => Response.json({ confirmed: 1 }))
    await confirm()
    answer(() => from(...NOT_DONE))
    expect((await failure(confirm())).message).toBe(NOT_DONE[2])
  })
  describe('without a number: what was said of a press ends when the page sees the thing in a newer state', () => {
    /** The page reads the session: closed or reopened so often, and R-1 as it is by then. */
    async function reads(slug: string, closes: number, item: object = {}) {
      const r = { ref: 'R-1', revision: 1, last_confirmed_at: null, ...item }
      answer(() => Response.json({ requirements: [r], sheets: [], decisions: [], closes: Array(closes).fill({}) }))
      await useDesk().pkg(slug)
      await useDesk().desk(slug)
    }
    const press = (r: () => Response, send: () => Promise<unknown>) => {
      answer(r)
      return send().then(() => 'saved', (e: Error) => e.message)
    }
    const notDone = () => from(...NOT_DONE)
    const saved = () => Response.json({ session: {} })
    const reopen = (slug: string) => () => useDesk().reopen(slug)
    const close = (slug: string) => () => useDesk().close(slug, 'shipped', '', [], [])
    const confirm = (slug: string) => () => useDesk().confirm(slug, [{ ref: 'R-1', hash: 'same' }])

    for (const [word, status, text] of [DONE, UNKNOWN]) {
      const first = () => from(word, status, text)
      it.each([['reopen', reopen, close, 1], ['close', close, reopen, 2]] as const)(`${word}: %s, then the other one, then it again`, async (what, it_, other, closes) => {
        const slug = `${word}-${what}`
        await reads(slug, closes)
        expect(await press(first, it_(slug))).toBe(text)
        // Not seen yet: it is the same press made again.
        expect(await press(notDone, it_(slug))).toBe(text)
        expect(await press(saved, other(slug))).toBe('saved')
        expect(await press(notDone, it_(slug))).toBe(NOT_DONE[2])
      })
      it.each([['reopen', reopen, 1], ['close', close, 2]] as const)(`${word}: %s, and somebody else did the other one`, async (what, it_, closes) => {
        const slug = `${word}-${what}-elsewhere`
        await reads(slug, closes)
        expect(await press(first, it_(slug))).toBe(text)
        await reads(slug, closes + 2)
        expect(await press(notDone, it_(slug))).toBe(NOT_DONE[2])
      })
      it.each([['confirmed since', { last_confirmed_at: '2026-01-02' }], ['written anew', { revision: 3 }]])(`${word}: confirm, and the item was %s`, async (what, item) => {
        const slug = `${word}-${what}`
        await reads(slug, 0)
        expect(await press(first, confirm(slug))).toBe(text)
        await reads(slug, 0, item)
        expect(await press(notDone, confirm(slug))).toBe(NOT_DONE[2])
      })
      it(`${word}: read again and nothing newer, or something else is newer: it still counts`, async () => {
        const slug = `${word}-as-it-was`
        await reads(slug, 1)
        for (const send of [reopen(slug), confirm(slug)]) expect(await press(first, send)).toBe(text)
        await reads(slug, 1)
        for (const send of [reopen(slug), confirm(slug)]) expect(await press(notDone, send)).toBe(text)
        // The item was confirmed; the session is as it was. And another session altogether.
        await reads(slug, 1, { last_confirmed_at: '2026-01-02' })
        await reads('another', 5)
        expect(await press(notDone, reopen(slug))).toBe(text)
      })
    }
  })
  it('a press that did not arrive leaves nothing open', async () => {
    expect(await said('not there', () => from(...SAID[0]), () => from(...NOT_DONE))).toEqual([SAID[0][2], NOT_DONE[2]])
  })
  it('the sign-in is gone at the second press: both are said, and the page asks who is signed in', async () => {
    const gone = 'Only the developer can do that. Open Drafting Desk from the Millryte menu.'
    const refuses = () => Response.json({ error: gone }, { status: 401 })
    expect(await said('signed out', () => from(...UNKNOWN), refuses)).toEqual([UNKNOWN[2], `${UNKNOWN[2]} ${gone}`])
    expect(asked).toHaveBeenCalledTimes(1)
    // Alone, it is as before.
    expect(await said('signed out, first', refuses)).toEqual([`Nothing was saved: ${gone}`])
  })
  it('it holds for that press only, and for a desk that has stopped since', async () => {
    await said('one', () => from(...UNKNOWN))
    expect(await said('two', () => from(...NOT_DONE))).toEqual([NOT_DONE[2]])
    const stopped = 'Drafting Desk is not running. Start it from the Millryte menu.'
    expect((await said('three', () => { throw new Error('gone') }, () => from(null, 503, stopped)))[1]).toBe(`The desk did not answer: gone. It may or may not be saved: check before you press again. ${stopped}`)
    expect(await said('four', () => from(null, 503, stopped))).toEqual([`Nothing was saved: ${stopped}`])
  })

  it.each(['something_new', '', 'DONE', 'done, done'])('with the word "%s" counts as unknown', async (word) => {
    answer(() => from(word, 503, 'A sentence of a newer Millryte.'))
    const e = await failure(useDesk().say('s', 'board', null, `strange ${word}`))
    expect(e).toMatchObject({ says: 'unknown', message: 'A sentence of a newer Millryte.' })
    expect(failed('Nothing was saved', e)).toBe('A sentence of a newer Millryte.')
  })

  it('is not taken for the app\'s answer on a single Mac, whatever it says', async () => {
    answer(() => from('unreachable', 503, 'Drafting Desk is not running on Tower.'))
    expect(await failure(call('/api/x'))).toMatchObject({ kind: 'said', message: 'Drafting Desk is not running on Tower.' })
    answer(() => from('not_done', 503, '{"error":"text, and no JSON of the desk"}'))
    expect(await failure(call('/api/x'))).toMatchObject({ kind: 'said', message: '{"error":"text, and no JSON of the desk"}' })
  })

  it('without the word everything is as on a single Mac', async () => {
    // Each is a press of its own.
    let n = 0
    const say = () => failure(useDesk().say('s', 'board', null, `as before ${++n}`))
    answer(() => from(null, 503, 'Drafting Desk is not running. Start it from the Millryte menu.'))
    let e = await say()
    expect(e).toMatchObject({ kind: 'stopped', says: undefined })
    expect(failed('Nothing was saved', e)).toBe('Nothing was saved: Drafting Desk is not running. Start it from the Millryte menu.')
    answer(() => from(null, 502, 'no server'))
    e = await say()
    expect(e.kind).toBe('unreachable')
    expect(failed('Nothing was saved', e)).toMatch(/^The desk did not answer: 502.*It may or may not be saved: check before you press again\.$/)
    // A header without a sentence is no sentence to show.
    answer(() => from('unknown', 502, ''))
    expect((await say()).kind).toBe('unreachable')
    expect(asked).not.toHaveBeenCalled()
    answer(() => Response.json({ error: 'Only the developer can do that.' }, { status: 401 }))
    expect(failed('Nothing was saved', await say())).toBe('Nothing was saved: Only the developer can do that.')
    expect(asked).toHaveBeenCalledTimes(1)
  })
})

describe('a sign-in that Millryte answered', () => {
  const S1 = 'You are not signed in. Open Drafting Desk from the Millryte menu again.'
  const TOKEN = 'a'.repeat(32)
  /** The pages share one window here: each one's listeners go before the next one opens. */
  let gone: (() => void)[] = []
  const leave = () => { vi.restoreAllMocks(); gone.forEach(f => f()); gone = [] }
  afterEach(leave)
  /** A page of its own that a link is opened on, and what the desk says after that about who is
   *  signed in. `before`: the page was open already, and the desk said this. */
  async function opened(link: Response, who: () => Response, before?: () => Response, meanwhile?: (s: { lookAgain: () => void }) => void) {
    leave()
    vi.resetModules()
    const listen = window.addEventListener.bind(window)
    vi.spyOn(window, 'addEventListener').mockImplementation((type: string, f: EventListenerOrEventListenerObject | null) => {
      listen(type, f!)
      gone.push(() => window.removeEventListener(type, f!))
    })
    let traded = !before
    let s!: ReturnType<typeof import('../app/composables/useSignIn').useSignIn>
    vi.stubGlobal('fetch', async (path: string) => {
      if (path !== '/api/auth') {
        const r = (traded ? who : before!)()
        // Without an answer it takes longer to know that there is none.
        if (meanwhile && r.headers.has('millryte-says')) {
          meanwhile(s)
          await new Promise(done => setTimeout(done, 5))
        }
        return r
      }
      traded = true
      return link.clone()
    })
    const page = await import('../app/composables/useSignIn')
    s = page.useSignIn()
    history.replaceState(null, '', before ? '/' : `/#auth=${TOKEN}`)
    page.watchForLinks()
    await s.signIn()
    if (before) {
      expect(s.known.value).toBe(true)
      history.replaceState(null, '', `/#auth=${TOKEN}`)
      window.dispatchEvent(new Event('hashchange'))
    }
    await vi.waitFor(() => expect(traded).toBe(true))
    await new Promise(done => setTimeout(done, 20))
    return s
  }
  const developer = (yes: boolean) => () => Response.json({ developer: yes, name: 'e2e', app: true })
  const away = () => from('unreachable', 503, 'Tower cannot be reached right now.')

  it.each(SAID.filter(([w]) => w !== 'no_right'))('%s (%i): it says what to do', async (word, status, text) => {
    expect((await opened(from(word, status, text), developer(false))).linkNotice.value).toBe(S1)
    // The desk cannot be asked now, whether or not it said so earlier: then only what is known.
    expect((await opened(from(word, status, text), away, developer(false))).linkNotice.value).toBe(text)
    expect((await opened(from(word, status, text), away)).linkNotice.value).toBe(text)
  })
  it('a word it does not know: the same', async () => {
    expect((await opened(from('something_new', 503, 'A sentence.'), developer(false))).linkNotice.value).toBe(S1)
  })
  it('no right: the sentence itself', async () => {
    const text = SAID.at(-1)![2]
    expect((await opened(from('no_right', 403, text), developer(false))).linkNotice.value).toBe(text)
  })
  it('a browser that is signed in already is not told that it is not', async () => {
    const lost = SAID[6]
    expect(lost[0]).toBe('unknown')
    const s = await opened(from(...lost), developer(true), developer(true))
    expect(s.signed.value).toBe(true)
    expect(s.linkNotice.value).toBeNull()
    // The desk cannot be asked: the page still says "Signed in", so it shows Millryte's sentence.
    const t = await opened(from(...lost), away, developer(true))
    expect(t.signed.value).toBe(true)
    expect(t.linkNotice.value).toBe(lost[2])
  })
  it('looking again, the page hears that the right to sign off was switched, off and on', async () => {
    const why = 'Laptop may not confirm, choose or answer.'
    let may = true
    const who = () => Response.json({ developer: true, name: 'e2e', app: true, ...(may ? {} : { no_sign_off: why }) })
    const s = await opened(Response.json({ developer: true }), who)
    expect(s.developer.value).toBe(true)
    for (may of [false, true]) {
      s.lookAgain()
      await vi.waitFor(() => expect(s.noSignOff.value).toBe(may ? null : why))
      expect([s.developer.value, s.signed.value]).toEqual([may, true])
    }
  })
  it('is not told that it is not, when only another question at the same time was answered with yes', async () => {
    let asks = 0
    // Signed in; then the link's question gets no answer, and the one from the focus gets a yes.
    const who = () => ++asks === 1 ? away() : developer(true)()
    const lost = SAID[6]
    const s = await opened(from(...lost), who, developer(true), page => page.lookAgain())
    expect(asks).toBe(2)
    expect(s.signed.value).toBe(true)
    expect(s.linkNotice.value).toBeNull()
  })
  it.each([true, false])('the desk answers later (signed in: %s): that takes the place of the sentence', async (yes) => {
    let there = false
    const lost = SAID[2]
    const s = await opened(from(...lost), () => there ? developer(yes)() : away(), developer(yes))
    expect(s.linkNotice.value).toBe(lost[2])
    s.lookAgain()
    await new Promise(done => setTimeout(done, 20))
    expect(s.linkNotice.value).toBe(lost[2])
    there = true
    s.lookAgain()
    await vi.waitFor(() => expect(s.linkNotice.value).toBe(yes ? null : S1))
    expect(s.signed.value).toBe(yes)
  })
  it('a sentence that was closed does not come back when the desk answers', async () => {
    let there = false
    const s = await opened(from(...SAID[2]), () => there ? developer(false)() : away(), developer(false))
    s.linkNotice.value = null
    there = true
    s.lookAgain()
    await new Promise(done => setTimeout(done, 20))
    expect(s.linkNotice.value).toBeNull()
  })
  it('without the word: as on a single Mac', async () => {
    expect((await opened(from(null, 503, 'no server'), developer(false))).linkNotice.value).toBe('The sign-in did not reach Drafting Desk. Open a new link.')
  })
})
