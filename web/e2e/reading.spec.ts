import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import type { Browser, Page } from '@playwright/test'

import { agent, desk, developerPage, expect, sayYes, test } from './desk'
import { READ } from './playwright.config'

// A confirmation must be the reader's own (DEV-1685): what the page does late never undoes a
// move the reader made since, the item shown stays until they move, and C and the buttons act
// only on an item that was there to read. Each test has an area of its own, in a project of its
// own, made here so no other test's counts change: so they run side by side, in any order.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'reading' })
const engine = () => test.info().project.name
const PROJECT = () => `reading-${engine()}`

function load(slug: string, name: string, body: object) {
  const f = join(desk.dir, `${engine()}-${name}.json`)
  writeFileSync(f, JSON.stringify(body))
  agent('import', '--session', slug, '--file', f)
}
const req = (key: string, text: string, spec = text) => ({ kind: 'functional', origin: 'ticket', key, spec_kind: 'fr', spec_text: spec, text })
const dec = (title: string, key: string) => ({
  title, context: 'Why it came up.', chosen: { label: 'This way', summary: 'Simple' },
  rejected: [{ label: 'That way', summary: 'Hard', reason: 'costs more' }], req: [`${key}:states it`],
})
/** An area with four requirements as written, R-1 to R-4, and four decisions, D-1 to D-4. */
function area(name: string): string {
  const project = PROJECT()
  const slug = JSON.parse(agent('session', 'new', '--title', `Reading ${name} ${engine()}`, '--project', project, '--area', name, '--source-text', 'An area.')).slug
  const keys = [1, 2, 3, 4].map(n => `RD:${name}-${n}`)
  load(slug, name, { requirements: keys.map((k, i) => req(k, `Sentence ${i + 1} of ${name}.`)), decisions: keys.map((k, i) => dec(`Choice ${i + 1}`, k)) })
  return slug
}
const areaUrl = (name: string) => `/projects/${PROJECT()}/areas/${name}`
const listUrl = (slug: string) => `/sessions/${slug}?view=workbook&section=decisions`

/** What each confirm asked the desk to record. */
function confirms(page: Page): string[][] {
  const sent: string[][] = []
  page.on('request', (r) => { if (r.method() === 'POST' && r.url().endsWith('/confirm')) sent.push(r.postDataJSON().items.map((i: { ref: string }) => i.ref)) })
  return sent
}
/** Hold back every answer to a read, or to a post, until released. */
async function hold(page: Page, method: 'GET' | 'POST') {
  let release = () => {}
  let held = 0
  const gate = new Promise<void>((r) => { release = r })
  await page.route('**/api/**', async (r) => {
    if (r.request().method() === method) { held++; await gate }
    await r.continue()
  })
  return { release: () => release(), held: () => held }
}
const at = (page: Page, ref: string) => expect(page.locator('[data-detail]')).toHaveAttribute('data-detail', ref)

/** This item is there to confirm. Looks at every frame: expect() looks up to a second later, and
 *  then the second of two quick presses counts, as it should. */
const thereNow = (page: Page, ref: string, view: string) => page.waitForFunction(([ref, id]) =>
  !!document.querySelector(`[data-detail="${ref}"]`) && document.querySelector(`[data-test="${id}"]`)?.matches(':not(:disabled, [data-busy])'), [ref, view === 'area' ? 'confirm' : 'detail-confirm'] as const, { polling: 'raf' })

/** What must be quick, tried until it was: `attempt` starts afresh, also in what the desk
 *  holds, and says how many milliseconds passed, by the page's own clock. After five tries it fails: it never passes without a test. */
async function inTime(attempt: () => Promise<number>) {
  const tries: number[] = []
  while (tries.length < 5) {
    const gap = await attempt()
    if (gap > 0 && gap < 450) return
    tries.push(Math.round(gap))
    await new Promise(r => setTimeout(r, READ))
  }
  throw new Error(`This machine was never fast enough for two quick presses, so nothing was tested. The second came ${tries.join(', ')} ms after the first or after the item.`)
}
/** From now on the page notes when a button of the mouse or a key goes down. */
const notePresses = (page: Page) => page.addInitScript(() => {
  const w = window as unknown as { downs: number[] }
  w.downs = []
  for (const type of ['pointerdown', 'keydown']) window.addEventListener(type, (e) => { if (e.isTrusted) w.downs.push(e.timeStamp) }, true)
})
/** The time between the last two of them. */
const lastGap = (page: Page) => page.evaluate(() => {
  const [a, b] = (window as unknown as { downs: number[] }).downs.slice(-2)
  return b! - a!
})

/** Two presses that must be quick: the second within half a second of the item it meets, by the
 *  page's own clock. A machine that stood still between them has pressed twice, slowly, which is
 *  something else: then again, with `again` for a fresh start. */
async function quickly(page: Page, ref: string, view: string, press: () => Promise<unknown>, again: () => Promise<unknown>) {
  await inTime(async () => {
    await again()
    await page.evaluate(([ref]) => {
      const w = window as unknown as { quick: { shown: number, last: number } }
      const q = w.quick = { shown: 0, last: 0 }
      const down = (e: Event) => { q.last = e.timeStamp }
      window.addEventListener('pointerdown', down, true)
      window.addEventListener('keydown', down, true)
      // At the change itself: the next frame can come after the second press.
      const look = new MutationObserver(() => {
        if (!document.querySelector(`[data-detail="${ref}"]`)) return
        q.shown = performance.now()
        look.disconnect()
      })
      look.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-detail'] })
    }, [ref] as const)
    await press()
    await thereNow(page, ref, view)
    await press()
    const { shown, last } = await page.evaluate(() => (window as unknown as { quick: { shown: number, last: number } }).quick)
    return shown ? last - shown : NaN
  })
}

test.describe('a confirmation is the reader\'s own', () => {
  // A worker can come through here more than once.
  test.beforeAll(() => {
    try { agent('project', 'new', PROJECT(), '--title', 'Reading', '--spec', 'A spec', '--scope', 'One page') }
    catch (e) { if (!String(e).includes('exists')) throw e }
  })

  for (const view of ['area', 'list'] as const) {
    const P = view === 'area' ? 'R' : 'D'
    const url = (name: string, slug: string) => view === 'area' ? areaUrl(name) : listUrl(slug)

    test(`${view}: C, J, C with a slow reload confirms what the reader went to`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      await page.goto(url(`late-${view}`, area(`late-${view}`)))
      await at(page, `${P}-1`)
      await page.waitForTimeout(READ)
      const h = await hold(page, 'GET')
      await page.keyboard.press('c')
      await expect.poll(h.held).toBeGreaterThan(0)
      await page.keyboard.press('j')
      await at(page, `${P}-2`)
      await page.keyboard.press('j')
      await at(page, `${P}-3`)
      h.release()
      await expect(page.locator(view === 'area' ? '[data-item="R-1"]' : '[data-decision-row="D-1"]')).toHaveCount(0)
      await page.waitForTimeout(READ)
      await at(page, `${P}-3`)
      await page.keyboard.press('c')
      await expect.poll(() => sent.length).toBe(2)
      expect(sent[1]!.at(-1)).toBe(`${P}-3`)
      await page.context().close()
    })

    test(`${view}: the item being read stays when the agent adds and changes others`, async ({ browser }) => {
      const page = await developerPage(browser)
      const name = `stays-${view}`
      const slug = area(name)
      await page.goto(url(name, slug))
      await at(page, `${P}-1`)
      if (view === 'area') {
        // Two more decisions lean on R-4, so it goes to the top of the list, above the item shown.
        load(slug, `${name}-more`, { decisions: [dec('Choice 5', `RD:${name}-4`), dec('Choice 6', `RD:${name}-4`)] })
        await expect(page.locator('[data-item]').first()).toHaveAttribute('data-item', 'R-4', { timeout: 15_000 })
      }
      else {
        // D-1 is agreed and D-2 opens first; then a change sends D-1 back, above it.
        await page.waitForTimeout(READ)
        await page.keyboard.press('c')
        await at(page, 'D-2')
        await page.goto(url(name, slug))
        await at(page, 'D-2')
        agent('req', 'amend', '--session', slug, `RD:${name}-1`, '--text', 'Sentence 1, said anew.', '--reason', 'The spec moved', '--cause', 'spec')
        await sayYes(page, slug, 'R-1')
        await expect(page.locator('[data-decision-row]').first()).toHaveAttribute('data-decision-row', 'D-1', { timeout: 15_000 })
      }
      await at(page, view === 'area' ? 'R-1' : 'D-2')
      await page.context().close()
    })

    test(`${view}: C waits until the item has been there to read, and a held C confirms one`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      // Two quick presses: the second meets an item that has only just appeared.
      let n = 0
      await quickly(page, `${P}-2`, view, () => page.keyboard.press('c'), async () => {
        const name = `quick-${view}-${++n}`
        await page.goto(url(name, area(name)))
        await at(page, `${P}-1`)
        await page.waitForTimeout(READ)
        sent.length = 0
      })
      await page.waitForTimeout(READ)
      expect(sent).toHaveLength(1)
      await at(page, `${P}-2`)
      // Held down: the browser repeats the key; only the first press counts.
      await page.keyboard.down('c')
      for (let i = 0; i < 20; i++) { await page.waitForTimeout(100); await page.keyboard.down('c') }
      await page.keyboard.up('c')
      expect(sent).toHaveLength(2)
      await at(page, `${P}-3`)
      // The same key counts again once the item has been there.
      await page.waitForTimeout(READ)
      await page.keyboard.press('c')
      await expect.poll(() => sent.length).toBe(3)
      await page.context().close()
    })

    test(`${view}: a double click, or Enter held down, on Confirm confirms one`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      const button = page.getByTestId(view === 'area' ? 'confirm' : 'detail-confirm')
      let n = 0
      let b = { x: 0, y: 0, height: 0 }
      await quickly(page, `${P}-2`, view, () => page.mouse.click(b.x + 20, b.y + b.height / 2), async () => {
        const name = `double-${view}-${++n}`
        await page.goto(url(name, area(name)))
        await at(page, `${P}-1`)
        await page.waitForTimeout(READ)
        b = (await button.boundingBox())!
        sent.length = 0
      })
      await at(page, `${P}-2`)
      await page.waitForTimeout(READ)
      expect(sent).toHaveLength(1)
      // The system counts clicks too, at the speed its owner has set: a slow second half is one still.
      await page.mouse.down({ clickCount: 2 })
      await page.mouse.up({ clickCount: 2 })
      await page.waitForTimeout(300)
      expect(sent).toHaveLength(1)
      await button.focus()
      await page.keyboard.down('Enter')
      for (let i = 0; i < 20; i++) { await page.waitForTimeout(100); await page.keyboard.down('Enter') }
      await page.keyboard.up('Enter')
      expect(sent).toHaveLength(2)
      await at(page, `${P}-3`)
      await page.context().close()
    })
  }

  test('Send back that answers late leaves the reader and their new words alone', async ({ browser }) => {
    const page = await developerPage(browser)
    area('sendback')
    await page.goto(areaUrl('sendback'))
    await at(page, 'R-1')
    const words = page.locator('textarea').first()
    await page.getByTestId('send-back').click()
    await words.fill('Too vague.')
    const h = await hold(page, 'POST')
    await page.getByTestId('send-back-go').click()
    await expect.poll(h.held).toBe(1)
    await page.locator('[data-item="R-3"]').click()
    await at(page, 'R-3')
    await page.getByTestId('send-back').click()
    await words.fill('This one is wrong too.')
    h.release()
    await expect(page.getByRole('status')).toContainText('back to the sendback agent')
    await at(page, 'R-3')
    await expect(words).toHaveValue('This one is wrong too.')
    await page.context().close()
  })

  test('the open batch lists what it was opened with; what the agent adds waits outside it', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    const slug = area('batch')
    await page.goto(areaUrl('batch'))
    await page.getByTestId('open-batch').click()
    const batch = page.getByTestId('batch')
    await expect(batch.locator('[data-batch-item]')).toHaveCount(4)
    load(slug, 'batch-more', { requirements: [req('RD:batch-5', 'A late sentence.')] })
    await expect(page.locator('[data-pass="as_written"] .pc')).toHaveText('5', { timeout: 15_000 })
    await expect(batch.locator('[data-batch-item]')).toHaveCount(4)
    await batch.getByTestId('batch-go').click()
    await expect.poll(() => sent.length).toBe(1)
    expect(sent[0]).toEqual(['R-1', 'R-2', 'R-3', 'R-4'])
    await page.context().close()
  })

  // Words with every key in them that acts on the page.
  const WORDS = 'Does this hold for a change we act on, back or quick?'
  const PAUSE = WORDS.indexOf('change')

  for (const [key, box] of [['q', 'raise-text'], ['b', 'send-back-note']] as const) {
    for (const slow of [false, true]) {
      test(`words begun after C, with ${key.toUpperCase()}${slow ? ' and a slow reload' : ''}, stay and act on nothing`, async ({ browser }) => {
        const page = await developerPage(browser)
        const sent = confirms(page)
        const name = `words-${key}${slow ? '-slow' : ''}`
        area(name)
        await page.goto(areaUrl(name))
        await at(page, 'R-1')
        await page.waitForTimeout(READ)
        const h = slow ? await hold(page, 'GET') : null
        await page.keyboard.press('c')
        await page.keyboard.press(key)
        await expect(page.getByTestId(box)).toBeVisible()
        // At full speed the page may have gone on to R-2 before the box opened. It stays on that one, then.
        const on = slow ? 'R-1' : (await page.locator('[data-detail]').getAttribute('data-detail'))!
        await page.keyboard.type(WORDS.slice(0, PAUSE), { delay: 60 })
        h?.release()
        // A pause to think, longer than any wait, and then a word that starts with a C.
        await page.waitForTimeout(READ * 2)
        await page.keyboard.type(WORDS.slice(PAUSE), { delay: 60 })
        await expect(page.locator('[data-item="R-1"]')).toHaveCount(0)
        await page.waitForTimeout(READ)
        await expect(page.getByTestId(box)).toHaveValue(WORDS)
        await at(page, on)
        expect(sent).toEqual([['R-1']])
        if (slow) {
          // It has been confirmed, so there is nothing to confirm while it is written about.
          await expect(page.getByTestId('confirm')).toBeDisabled()
          // Done writing: on to the one after it.
          await page.keyboard.press('Escape')
          await at(page, 'R-2')
        }
        await page.context().close()
      })
    }
  }

  for (const late of ['send-back', 'raise'] as const) {
    test(`a late ${late} closes its own form, not the one being written in`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      const name = `other-${late}`
      area(name)
      await page.goto(areaUrl(name))
      await at(page, 'R-1')
      const other = late === 'raise' ? 'send-back' : 'raise'
      const box = { 'send-back': page.getByTestId('send-back-note'), 'raise': page.getByTestId('raise-text') }
      await page.getByTestId(late).click()
      await box[late].fill('The first words.')
      const h = await hold(page, 'POST')
      await page.getByTestId(`${late}-go`).click()
      await expect.poll(h.held).toBe(1)
      await page.getByTestId(other).click()
      await page.keyboard.type(WORDS.slice(0, PAUSE), { delay: 60 })
      h.release()
      await page.waitForTimeout(READ * 2)
      await page.keyboard.type(WORDS.slice(PAUSE), { delay: 60 })
      await expect(page.locator('.status')).toBeVisible()
      await page.waitForTimeout(READ)
      await expect(box[other]).toHaveValue(WORDS)
      await at(page, 'R-1')
      expect(sent).toEqual([])
      // The words that were sent are not offered again.
      await page.getByTestId(late).click()
      await expect(box[late]).toHaveValue('')
      await page.context().close()
    })
  }

  for (const view of ['area', 'list'] as const) {
    test(`${view}: an item that left does not come back over the one on the screen`, async ({ browser }) => {
      const page = await developerPage(browser)
      const name = `spent-${view}`
      const slug = area(name)
      const P = view === 'area' ? 'R' : 'D'
      const row = (n: number) => page.locator(view === 'area' ? `[data-item="R-${n}"]` : `[data-decision-row="D-${n}"]`)
      await page.goto(view === 'area' ? areaUrl(name) : listUrl(slug))
      await row(2).click()
      await at(page, `${P}-2`)
      // Confirmed in another tab.
      const pkg = await (await page.request.get(`/api/sessions/${slug}`)).json()
      const hash = (list: { ref: string, content_hash: string }[], ref: string) => ({ ref, hash: list.find(x => x.ref === ref)!.content_hash })
      const items = [hash(pkg.requirements, 'R-2'), ...(view === 'list' ? [hash(pkg.decisions, 'D-2')] : [])]
      const r = await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })
      expect(r.status()).toBe(200)
      await at(page, `${P}-1`)
      agent('req', 'amend', '--session', slug, `RD:${name}-2`, '--text', 'Sentence 2, said anew.', '--reason', 'The spec moved', '--cause', 'spec')
      // In the area it comes back under another pass, so the count tells.
      if (view === 'area') await expect(page.getByText('8 wait on you')).toBeVisible({ timeout: 15_000 })
      else {
        await sayYes(page, slug, 'R-2')
        await expect(row(2)).toBeVisible({ timeout: 15_000 })
      }
      await page.waitForTimeout(300)
      await at(page, `${P}-1`)
      await page.context().close()
    })
  }

  test('area: the next item follows at once, though the project is slow to answer', async ({ browser }) => {
    const page = await developerPage(browser)
    area('order')
    await page.goto(areaUrl('order'))
    await page.locator('[data-item="R-3"]').click()
    await at(page, 'R-3')
    await page.waitForTimeout(READ)
    let release = () => {}
    const gate = new Promise<void>((r) => { release = r })
    await page.route(`**/api/projects/${PROJECT()}`, async (r) => { await gate; await r.continue() })
    await page.keyboard.press('c')
    await expect(page.locator('[data-item="R-3"]')).toHaveCount(0)
    await at(page, 'R-4')
    await page.keyboard.press('j')
    await at(page, 'D-1')
    release()
    await page.waitForTimeout(READ)
    await at(page, 'D-1')
    await page.context().close()
  })

  test('list: what is typed on after a message was sent acts on nothing', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    await page.goto(listUrl(area('composer')))
    await at(page, 'D-1')
    await page.waitForTimeout(READ)
    const composer = page.getByTestId('composer')
    await composer.fill('First.')
    const h = await hold(page, 'POST')
    await page.keyboard.press('Enter')
    await expect.poll(h.held).toBe(1)
    await page.keyboard.type(WORDS.slice(0, PAUSE), { delay: 60 })
    h.release()
    await page.waitForTimeout(READ * 2)
    await page.keyboard.type(WORDS.slice(PAUSE), { delay: 60 })
    await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
    await expect(composer).toHaveValue(`First.${WORDS}`)
    await at(page, 'D-1')
    // And should the focus be lost all the same: a C on the heels of another key is a letter.
    await page.evaluate(() => (document.activeElement as HTMLElement).blur())
    await page.keyboard.type('a card', { delay: 60 })
    await page.waitForTimeout(READ)
    expect(sent).toEqual([])
    await page.context().close()
  })

  // The rule for all of it: a sentence full of letters c, typed into every box beside a list of
  // items to confirm, while the page's questions, its actions or both get no answer until the
  // middle of it. Nothing is confirmed, and the reader and the item stay together.
  const LONG = 'Can each client check a card, or could a close cancel it because of cost? Back to K, J and Q.'
  const boxes = {
    'send back': { view: 'area', open: (p: Page) => p.getByTestId('send-back').click(), box: (p: Page) => p.getByTestId('send-back-note'), send: (p: Page) => p.getByTestId('send-back-go').click() },
    'raise': { view: 'area', open: (p: Page) => p.getByTestId('raise').click(), box: (p: Page) => p.getByTestId('raise-text'), send: (p: Page) => p.getByTestId('raise-go').click() },
    'composer': { view: 'list', open: async () => {}, box: (p: Page) => p.getByTestId('composer'), send: (p: Page) => p.keyboard.press('Enter') },
    'change': { view: 'list', open: (p: Page) => p.getByRole('button', { name: 'Change it' }).click(), box: (p: Page) => p.getByLabel('What should change?'), send: (p: Page) => p.keyboard.press('Enter') },
    'not why': { view: 'list', open: (p: Page) => p.locator('[data-not-why]').click(), box: (p: Page) => p.getByTestId('not-why-note'), send: (p: Page) => p.keyboard.press('Enter') },
    'close note': { view: 'list', open: (p: Page) => p.getByTestId('close-open').click(), box: (p: Page) => p.getByTestId('close-note'), send: async () => {} },
  }
  for (const [name, b] of Object.entries(boxes)) {
    for (const held of ['GET', 'POST'] as const) {
      test(`${name}: a long sentence with ${held} held back confirms nothing`, async ({ browser }) => {
        const page = await developerPage(browser)
        const sent = confirms(page)
        const key = `long-${name.replace(' ', '')}-${held.toLowerCase()}`
        const slug = area(key)
        if (name === 'change') agent('say', '--session', slug, '--section', 'decisions', '--proposal', 'Change the title', 'A shorter one.')
        if (name === 'not why') {
          agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'Trigger', '--question', 'When does it sync?', '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
          const point = (JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, content_hash: string }[] }).points[0]!
          const chose = await page.request.post(`/api/sessions/${slug}/points/${point.ref}/choose`, { data: { option: 'B', hash: point.content_hash }, headers: { origin: desk.url } })
          expect(chose.status()).toBe(200)
          agent('decision', 'add', '--session', slug, '--title', 'Sync with care', '--resolves', point.ref, '--chosen', 'B: Careful', '--rejected', 'A: Simple :: loses notes', '--req', 'R-1')
        }
        await page.goto(b.view === 'area' ? areaUrl(key) : listUrl(slug))
        // A write-up of the reader's own choice comes first in the list.
        const first = b.view === 'area' ? 'R-1' : name === 'not why' ? 'D-5' : 'D-1'
        await at(page, first)
        await b.open(page)
        await b.box(page).click()
        await page.keyboard.type('First words.')
        const h = await hold(page, held)
        await b.send(page)
        // A click on Send leaves the box, so there the reader goes back into it, or opens it again.
        // Where Enter sends, the hands just type on, whether the box is still there or not.
        if (b.view === 'area') {
          await page.waitForTimeout(300)
          if (!await b.box(page).isVisible()) await b.open(page)
          await b.box(page).click()
        }
        await page.keyboard.type(LONG.slice(0, 30), { delay: 20 })
        h.release()
        await page.waitForTimeout(READ * 2)
        await page.keyboard.type(LONG.slice(30), { delay: 20 })
        await page.waitForTimeout(READ * 2)
        await page.keyboard.type('c', { delay: 20 })
        await page.waitForTimeout(READ)
        expect(sent).toEqual([])
        // The box was there all along, so every word of it still is. Not for "That's not why": its
        // write-up goes back to the agent with the note, and the box with it.
        if (held === 'POST' && name !== 'not why') expect((await b.box(page).inputValue()).endsWith(`${LONG}c`)).toBe(true)
        await page.context().close()
      })
    }
  }

  for (const view of ['area', 'list'] as const) {
    test(`${view}: a box that the page takes away leaves the keys off until the reader leaves it`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      const P = view === 'area' ? 'R' : 'D'
      const lose = async (how: 'remove' | 'disable') => {
        const slug = area(`lost-${view}-${how}`)
        await page.goto(view === 'area' ? areaUrl(`lost-${view}-${how}`) : listUrl(slug))
        await at(page, `${P}-1`)
        if (view === 'area') await page.keyboard.press('b')
        else await page.getByTestId('composer').click()
        await page.keyboard.type('Half a ')
        await page.evaluate((how) => {
          const e = document.activeElement as HTMLTextAreaElement
          if (how === 'remove') e.remove()
          else e.disabled = true
        }, how)
        for (const key of ['c', 'j', 'k', 'q', 'b', 'Shift', 'Backspace', 'c']) {
          await page.waitForTimeout(READ)
          await page.keyboard.press(key)
          await expect(page.getByTestId('shortcut-note')).toHaveText('Shortcuts are off. Press Escape to turn them on.')
        }
        await page.waitForTimeout(300)
        expect(sent).toEqual([])
        await at(page, `${P}-1`)
        await expect(page.getByTestId('raise-text')).toHaveCount(0)
      }
      await lose('remove')
      await page.keyboard.press('Escape')
      await expect(page.getByTestId('shortcut-note')).toBeEmpty()
      await page.keyboard.press('j')
      await at(page, `${P}-2`)
      await lose('disable')
      await page.locator('h1').first().click()
      await page.keyboard.press('j')
      await at(page, `${P}-2`)
      await page.context().close()
    })
  }

  test('list: a dialog over the page keeps the keys to itself', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    await page.goto(listUrl(area('dialog')))
    await at(page, 'D-1')
    await page.getByTestId('close-open').click()
    await page.getByTestId('close-sheet').getByRole('heading').first().click()
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await page.keyboard.press('j')
    await page.waitForTimeout(300)
    expect(sent).toEqual([])
    await at(page, 'D-1')
    await page.context().close()
  })

  test('area: C does nothing while a form is open beside the item', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    area('open-form')
    await page.goto(areaUrl('open-form'))
    await at(page, 'R-1')
    await page.getByTestId('send-back').click()
    await page.getByTestId('send-back-note').fill('Not done yet')
    await page.locator('h1').first().click()
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await page.waitForTimeout(300)
    expect(sent).toEqual([])
    await expect(page.getByTestId('send-back-note')).toHaveValue('Not done yet')
    await page.context().close()
  })

  // A quick reader: J, then C at once. The item on the screen is confirmed, or the page says it was not.
  for (const view of ['area', 'list'] as const) {
    for (const ms of [100, 300]) {
      test(`${view}: C ${ms} ms after J says that it was not taken, and C again takes it`, async ({ browser }) => {
        const page = await developerPage(browser)
        const sent = confirms(page)
        const P = view === 'area' ? 'R' : 'D'
        await notePresses(page)
        let n = 0
        let name = ''
        await inTime(async () => {
          // An area for each try: a C that came late enough was taken, and its item is gone.
          name = `after-j-${view}-${ms}-${++n}`
          const slug = area(name)
          sent.length = 0
          await page.goto(view === 'area' ? areaUrl(name) : listUrl(slug))
          await at(page, `${P}-1`)
          await page.waitForTimeout(READ)
          await page.keyboard.press('j')
          await page.waitForTimeout(ms)
          await page.keyboard.press('c')
          return lastGap(page)
        })
        await at(page, `${P}-2`)
        await expect(page.getByTestId('shortcut-note')).toContainText(`${view === 'area' ? `RD:${name}-2` : 'D-2'} is not confirmed, because the page had just changed. Read it, then press C.`)
        expect(sent).toEqual([])
        // Pressed again and again, impatiently: it is taken as soon as the item has been there, once.
        for (let i = 0; i < 6 && !sent.length; i++) {
          await page.waitForTimeout(150)
          await page.keyboard.press('c')
        }
        await expect.poll(() => sent.length).toBe(1)
        expect(sent[0]).toContain(`${P}-2`)
        await expect(page.getByTestId('shortcut-note')).toBeEmpty()
        await page.context().close()
      })
    }
  }

  test('area: C beside an open form says why it was not taken', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    area('says-form')
    await page.goto(areaUrl('says-form'))
    await at(page, 'R-1')
    await page.getByTestId('raise').click()
    await page.locator('h1').first().click()
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect(page.getByTestId('shortcut-note')).toContainText('a form is open')
    expect(sent).toEqual([])
    await page.context().close()
  })

  for (const [key, box] of [['b', 'send-back-note'], ['q', 'raise-text']] as const) {
    test(`one Escape closes the form of ${key.toUpperCase()}, and the keys work again`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      area(`escape-${key}`)
      await page.goto(areaUrl(`escape-${key}`))
      await at(page, 'R-1')
      for (const [words, next] of [['', 'R-2'], ['Half a thought', 'R-3']] as const) {
        await page.keyboard.press(key)
        await expect(page.getByTestId(box)).toBeFocused()
        await page.keyboard.type(words)
        await page.keyboard.press('Escape')
        await expect(page.getByTestId(box)).toHaveCount(0)
        await page.keyboard.press('j')
        await at(page, next)
        await expect(page.getByTestId('shortcut-note')).toBeEmpty()
      }
      await page.waitForTimeout(READ)
      await page.keyboard.press('c')
      await expect.poll(() => sent).toEqual([['R-3']])
      await page.context().close()
    })
  }

  test('after Escape in a box that stays, words typed on are words again', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    await page.goto(listUrl(area('escape-stays')))
    await at(page, 'D-1')
    await page.getByTestId('composer').click()
    await page.keyboard.press('Escape')
    await page.keyboard.type('Half a ')
    await page.evaluate(() => { (document.activeElement as HTMLTextAreaElement).disabled = true })
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect(page.getByTestId('shortcut-note')).toContainText('Shortcuts are off')
    expect(sent).toEqual([])
    await page.context().close()
  })

  // One item: on the screen, marked in the list, in the address, and under Confirm.
  for (const view of ['area', 'list'] as const) {
    test(`${view}: screen, list, address and Confirm name one item, however it changes, and a click or J opens the one it points at`, async ({ browser }) => {
      test.setTimeout(120_000)
      const page = await developerPage(browser)
      const sent = confirms(page)
      const name = `one-${view}`
      const slug = area(name)
      const target = (item?: string) => `${view === 'area' ? `${areaUrl(name)}?pass=rules` : listUrl(slug)}${item ? `&item=${item}` : ''}`
      const row = (ref: string) => page.locator(view === 'area' ? `[data-item="${ref}"]` : `[data-decision-row="${ref}"]`)
      const rows = async () => {
        await expect(page.locator('[data-detail]')).toBeVisible()
        return page.locator(view === 'area' ? '[data-item]' : '[data-decision-row]').evaluateAll(es => es.map(e => e.getAttribute('data-item') ?? e.getAttribute('data-decision-row')!))
      }
      const one = async (ref: string) => {
        await expect.poll(() => page.evaluate(() => {
          const button = document.querySelector('[data-test="confirm"], [data-test="detail-confirm"]')?.textContent ?? ''
          return {
            screen: [...document.querySelectorAll('[data-detail]')].map(e => e.getAttribute('data-detail')),
            marked: [...document.querySelectorAll('.on[data-item], .on[data-decision-row]')].map(e => e.getAttribute('data-item') ?? e.getAttribute('data-decision-row')),
            address: new URL(location.href).searchParams.getAll('item'),
            confirm: button.match(/D-\d+/g),
          }
        }), { message: `everything names ${ref}`, timeout: 15_000 }).toEqual({ screen: [ref], marked: [ref], address: [ref], confirm: [ref] })
      }
      /** Every row opens by a click, and J and K go through them all, in order. */
      const opens = async () => {
        const all = await rows()
        for (const ref of [...all].reverse()) { await row(ref).click(); await one(ref) }
        for (const ref of all.slice(1)) { await page.keyboard.press('j'); await one(ref) }
        for (const ref of [...all].reverse().slice(1)) { await page.keyboard.press('k'); await one(ref) }
      }
      const elsewhere = async (...ns: number[]) => {
        const pkg = await (await page.request.get(`/api/sessions/${slug}`)).json()
        const items = ns.flatMap(n => [[pkg.requirements, `R-${n}`], [pkg.decisions, `D-${n}`]] as const).map(([list, ref]) => ({ ref, hash: list.find((x: { ref: string }) => x.ref === ref).content_hash }))
        expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
      }
      const changed = async (n: number, text: string) => {
        agent('req', 'amend', '--session', slug, `RD:${name}-${n}`, '--text', text, '--reason', 'The spec moved', '--cause', 'spec')
        await sayYes(page, slug, `R-${n}`)
      }

      // Asked for by nobody, then by the address.
      await page.goto(target())
      await one('D-1')
      await page.goto(target('D-3'))
      await one('D-3')

      // Confirmed elsewhere: another is shown.
      await elsewhere(2, 3)
      await expect(row('D-3')).toHaveCount(0, { timeout: 15_000 })
      const shown = (await page.locator('[data-detail]').getAttribute('data-detail'))!
      expect(shown).not.toBe('D-3')
      await one(shown)

      // Changed, and so come back: they wait in the list, and open when asked.
      await changed(2, 'Sentence 2, said anew.')
      await changed(3, 'Sentence 3, said anew.')
      await expect(row('D-2')).toBeVisible({ timeout: 15_000 })
      await expect(row('D-3')).toBeVisible({ timeout: 15_000 })
      await one(shown)
      await row('D-3').click()
      await one('D-3')
      await opens()

      // Changed while it is shown.
      await row('D-2').click()
      await changed(2, 'Sentence 2, said once more.')
      await page.waitForTimeout(view === 'area' ? 9000 : 4000)
      await one('D-2')

      // Replaced by another while it is shown. It was never confirmed: one that was stays until the
      // developer answers (replace.spec.ts).
      await row('D-4').click()
      await one('D-4')
      agent('decision', 'add', '--session', slug, '--title', 'A better choice', '--supersedes', 'D-4', '--reason', 'It is better.', '--chosen', 'New way: Better', '--rejected', 'This way: Simple :: did not hold', '--req', `R-4`)
      await expect(row('D-4')).toHaveCount(0, { timeout: 15_000 })
      await one((await page.locator('[data-detail]').getAttribute('data-detail'))!)
      await opens()

      // An address that names an item that is not there.
      await page.goto(target('D-99'))
      await one((await rows())[0]!)
      await opens()
      if (view === 'area') {
        await page.goto(target('D-4'))
        await one((await rows())[0]!)
        await opens()
      }
      expect(sent).toEqual([])

      // And what Confirm records is that item.
      if (view === 'list') {
        const on = await page.locator('[data-detail]').getAttribute('data-detail')
        await page.getByTestId('detail-confirm').click()
        await expect.poll(() => sent.length).toBe(1)
        expect(sent[0]!.at(-1)).toBe(on)
      }
      await page.context().close()
    })
  }

  test('area: Back and a link inside the page open the item they name', async ({ browser }) => {
    const page = await developerPage(browser)
    area('links')
    await page.goto(`${areaUrl('links')}?pass=rules&item=D-2`)
    await at(page, 'D-2')
    await page.keyboard.press('b')
    await expect(page.getByTestId('send-back-note')).toBeFocused()
    await page.evaluate(() => { (window as unknown as { useNuxtApp: () => { $router: { push: (to: object) => void } } }).useNuxtApp().$router.push({ query: { pass: 'rules', item: 'D-4' } }) })
    await at(page, 'D-4')
    await expect(page.getByTestId('send-back-note')).toHaveCount(0)
    await page.locator('[data-item="D-3"]').click()
    await at(page, 'D-3')
    await expect(page).toHaveURL(/item=D-3/)
    await page.goBack()
    await at(page, 'D-2')
    await expect(page).toHaveURL(/item=D-2/)
    // A pass opens on its first item, and the address follows.
    await page.locator('[data-pass="as_written"]').click()
    await at(page, 'R-1')
    await expect(page).toHaveURL(/pass=as_written&item=R-1/)
    // One with nothing in it shows nothing, and stays.
    await page.locator('[data-pass="sheets"]').click()
    await expect(page.locator('[data-detail]')).toHaveCount(0)
    await expect(page).toHaveURL(/pass=sheets$/)
    await page.context().close()
  })

  /** Each change of address takes this long, as on a busy machine. */
  const slowAddress = (page: Page, ms: number) => page.evaluate((ms) => {
    (window as unknown as { useNuxtApp: () => { $router: { beforeEach: (g: () => Promise<void>) => void } } }).useNuxtApp().$router.beforeEach(() => new Promise(r => setTimeout(r, ms)))
  }, ms)

  for (const view of ['area', 'list'] as const) {
    test(`${view}: quick J presses count from the item just opened, and add nothing to the history`, async ({ browser }) => {
      const page = await developerPage(browser)
      const P = view === 'area' ? 'R' : 'D'
      const slug = area(`fast-${view}`)
      // The page to go back to.
      await page.goto('/')
      await page.goto(view === 'area' ? areaUrl(`fast-${view}`) : listUrl(slug))
      await at(page, `${P}-1`)
      await expect(page).toHaveURL(/item=/)
      const before = await page.evaluate(() => history.length)
      await slowAddress(page, 300)
      await page.evaluate(() => { for (let i = 0; i < 2; i++) document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true })) })
      await at(page, `${P}-3`)
      await page.keyboard.press('j')
      await at(page, `${P}-4`)
      await expect(page).toHaveURL(new RegExp(`item=${P}-4`))
      await at(page, `${P}-4`)
      expect(await page.evaluate(() => history.length)).toBe(before)
      await page.goBack()
      await expect(page).toHaveURL(/\/$/)
      await page.context().close()
    })
  }

  test('area: words about an item stay when it is confirmed elsewhere, also when they were begun before the address had followed', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    const slug = area('begun')
    await page.goto(areaUrl('begun'))
    await at(page, 'R-1')
    await expect(page).toHaveURL(/item=R-1/)
    await slowAddress(page, 500)
    await page.keyboard.press('j')
    await page.keyboard.press('q')
    await expect(page.getByTestId('raise-text')).toBeFocused()
    await page.keyboard.type(WORDS.slice(0, PAUSE))
    await expect(page).toHaveURL(/item=R-2/)
    const pkg = await (await page.request.get(`/api/sessions/${slug}`)).json()
    const items = [{ ref: 'R-2', hash: pkg.requirements.find((x: { ref: string }) => x.ref === 'R-2').content_hash }]
    expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
    await expect(page.locator('[data-item="R-2"]')).toHaveCount(0, { timeout: 15_000 })
    await page.keyboard.type(WORDS.slice(PAUSE))
    await expect(page.getByTestId('raise-text')).toHaveValue(WORDS)
    await at(page, 'R-2')
    expect(sent).toEqual([])
    await page.context().close()
  })

  // One press, one item. Without the browser's help: here no repeated key is marked as one.
  for (const view of ['area', 'list'] as const) {
    const P = view === 'area' ? 'R' : 'D'
    const button = (page: Page) => page.getByTestId(view === 'area' ? 'confirm' : 'detail-confirm')
    const start = async (browser: Browser, name: string) => {
      const page = await developerPage(browser)
      await page.addInitScript(() => Object.defineProperty(KeyboardEvent.prototype, 'repeat', { get: () => false }))
      const slug = area(`${name}-${view}`)
      await page.goto(view === 'area' ? areaUrl(`${name}-${view}`) : listUrl(slug))
      await at(page, `${P}-1`)
      await page.waitForTimeout(READ)
      return { page, sent: confirms(page) }
    }
    /** The page is done with the last action, however long that took, and the item is there to read. */
    const ready = async (page: Page) => {
      await expect(button(page)).toBeEnabled({ timeout: 30_000 })
      await page.waitForTimeout(READ)
    }
    const holdDown = async (page: Page, key: string) => {
      await page.keyboard.down(key)
      for (let i = 0; i < 20; i++) {
        await page.waitForTimeout(100)
        // A button that was switched off for a moment may lose the focus, or may not. Here it has it.
        if (key === 'Enter') await button(page).focus()
        await page.keyboard.down(key)
      }
    }

    for (const key of ['c', 'Enter']) {
      test(`${view}: ${key} held down confirms one item, though no repeat is marked`, async ({ browser }) => {
        const { page, sent } = await start(browser, `unmarked-${key.toLowerCase()}`)
        if (key === 'Enter') await button(page).focus()
        await holdDown(page, key)
        // The key goes on repeating until the page is ready: one not heard from for long was let go.
        await expect(async () => {
          await page.keyboard.down(key)
          await expect(button(page)).toBeEnabled({ timeout: 100 })
        }).toPass({ intervals: [100] })
        expect(sent).toHaveLength(1)
        await at(page, `${P}-2`)
        // Nor does anything else, until the key is let go.
        await button(page).click()
        await expect(page.getByTestId('press-note')).toHaveText('That press did nothing, because the page had just changed. Read what it shows now.')
        expect(sent).toHaveLength(1)
        await page.keyboard.up(key)
        // Any sooner, and it would be the second half of a double click.
        await page.waitForTimeout(READ)
        await button(page).click()
        await expect.poll(() => sent.length).toBe(2)
        await at(page, `${P}-3`)
        await ready(page)
        if (key === 'Enter') await button(page).focus()
        await page.keyboard.press(key)
        await expect.poll(() => sent.length).toBe(3)
        await page.context().close()
      })
    }

    test(`${view}: a press while the page is busy says so, keeps the focus, and never counts later`, async ({ browser }) => {
      const { page, sent } = await start(browser, 'busy')
      // After a confirmation the page reads everything again. Here the last of it takes its time.
      let wait: Promise<void> | null = null
      let done = () => {}
      const slow = () => { wait = new Promise((r) => { done = r }) }
      await page.route(view === 'area' ? `**/api/projects/${PROJECT()}` : '**/desk', async (r) => { await wait; await r.continue() })
      const note = page.getByTestId('press-note')
      const BUSY = 'That press did nothing, because the page is still busy with the last action.'
      let n = 0
      const act = {
        'a click': async () => { const b = (await button(page).boundingBox())!; await page.mouse.click(b.x + 20, b.y + b.height / 2) },
        'Enter': async () => { await page.keyboard.press('Enter') },
        'assistive technology': async () => { await button(page).evaluate(e => (e as HTMLElement).click()) },
      }
      // Four decisions, so four confirmations: the list tries the ways that the page itself can tell apart.
      for (const [how, press] of Object.entries(act).filter(([how]) => view === 'area' || how !== 'Enter')) {
        await ready(page)
        slow()
        await button(page).focus()
        await page.keyboard.press('Enter')
        await expect.poll(() => sent.length).toBe(++n)
        await expect(page.getByRole('button', { name: /Confirm [A-Z]/, disabled: true }).and(button(page))).toBeVisible()
        await page.waitForTimeout(READ)
        await expect(button(page), how).toBeFocused()
        await press()
        await expect(note, how).toHaveText(BUSY)
        // In Safari a click on a button takes the focus from it, whatever its state.
        if (how !== 'a click' || engine() === 'desk') await expect(button(page), how).toBeFocused()
        // The page is ready, and the press that was refused stays refused. Its line goes.
        done()
        await expect(button(page)).toBeEnabled()
        await expect(note, how).toHaveText('', { timeout: 3500 })
        expect(sent, how).toHaveLength(n)
      }
      // Held from before the page was ready until after it.
      for (const key of view === 'area' ? ['Enter', 'c'] : ['c']) {
        await ready(page)
        slow()
        await button(page).focus()
        await page.keyboard.press('Enter')
        await expect.poll(() => sent.length).toBe(++n)
        await page.waitForTimeout(READ)
        for (let i = 0; i < 20; i++) {
          if (i === 5) done()
          await page.keyboard.down(key)
          await page.waitForTimeout(100)
        }
        await page.keyboard.up(key)
        expect(sent, `${key} held`).toHaveLength(n)
      }
      await page.context().close()
    })

    test(`${view}: a key whose release the page never heard does not lock it`, async ({ browser }) => {
      const { page, sent } = await start(browser, 'lost-keyup')
      const key = (type: string, init: object) => page.evaluate(([type, init]) => { document.body.dispatchEvent(new KeyboardEvent(type, { bubbles: true, ...init })) }, [type, init] as const)
      // The window loses the focus while C is down.
      await key('keydown', { key: 'c' })
      await at(page, `${P}-2`)
      await page.evaluate(() => { window.dispatchEvent(new Event('blur')) })
      await page.waitForTimeout(READ)
      await key('keydown', { key: 'c' })
      await expect.poll(() => sent.length).toBe(2)
      await key('keyup', { key: 'c' })
      await at(page, `${P}-3`)
      // Copying: a Mac never says that the C of Cmd-C was let go.
      await key('keydown', { key: 'Meta', metaKey: true })
      await key('keydown', { key: 'c', metaKey: true })
      await key('keyup', { key: 'Meta' })
      await page.waitForTimeout(READ)
      await key('keydown', { key: 'c' })
      await expect.poll(() => sent.length).toBe(3)
      await page.context().close()
    })

    test(`${view}: a key that repeats late, after two seconds, is still held; after three, it was let go`, { tag: '@alone' }, async ({ browser }) => {
      const { page, sent } = await start(browser, 'late-repeat')
      // The page draws the line at two and a half seconds, so this runs with next to nothing beside it.
      // The slowest first repeat a Mac can be set to. Nothing else in between: it would add to the two seconds.
      await page.keyboard.down('c')
      // Two of them: the second is four seconds after the press, and only two after the first.
      for (let n = 0; n < 2; n++) {
        await page.waitForTimeout(2000)
        await page.keyboard.down('c')
      }
      await page.waitForTimeout(300)
      expect(sent).toHaveLength(1)
      await at(page, `${P}-2`)
      // Its release was never heard, and this is a new press.
      await page.waitForTimeout(3000)
      await page.keyboard.down('c')
      await expect.poll(() => sent.length).toBe(2)
      await page.keyboard.up('c')
      await page.context().close()
    })

    test(`${view}: a click from assistive technology, with no press before it, confirms one`, async ({ browser }) => {
      const { page, sent } = await start(browser, 'assistive')
      const click = (detail: number) => button(page).evaluate((b, detail) => { b.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail })) }, detail)
      // After a real press elsewhere, which is not the one it comes from.
      await page.locator('h1').first().click()
      for (const [n, detail] of [[1, 0], [2, 1], [3, 0]] as const) {
        await ready(page)
        await click(detail)
        await click(detail)
        await at(page, `${P}-${n + 1}`)
        expect(sent).toHaveLength(n)
      }
      await page.context().close()
    })

    test(`${view}: a press that began before the item was there does not confirm it`, async ({ browser }) => {
      const { page, sent } = await start(browser, 'began')
      const box = (await button(page).boundingBox())!
      await page.mouse.move(box.x + 20, box.y + box.height / 2)
      await page.mouse.down()
      await page.keyboard.press('j')
      await at(page, `${P}-2`)
      await page.waitForTimeout(READ)
      await page.mouse.up()
      await page.waitForTimeout(300)
      expect(sent).toEqual([])
      await page.mouse.down()
      await page.mouse.up()
      await expect.poll(() => sent.length).toBe(1)
      expect(sent[0]).toContain(`${P}-2`)
      // Space presses its button when it is let go.
      await at(page, view === 'area' ? 'R-3' : 'D-1')
      await page.waitForTimeout(READ)
      await button(page).focus()
      await page.keyboard.down(' ')
      await page.keyboard.press('j')
      await at(page, view === 'area' ? 'R-4' : 'D-3')
      await page.waitForTimeout(READ)
      await page.keyboard.up(' ')
      await page.waitForTimeout(300)
      expect(sent).toHaveLength(1)
      await button(page).focus()
      await page.keyboard.press(' ')
      await expect.poll(() => sent.length).toBe(2)
      await page.context().close()
    })
  }

  test('area: C counts half a second after the item appeared, however late the reload ended', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    area('late-end')
    await page.goto(areaUrl('late-end'))
    await at(page, 'R-1')
    await page.waitForTimeout(READ)
    // The project answers 500 ms after the area's items, as a big one does.
    await page.route(`**/api/projects/${PROJECT()}`, async (r) => { await new Promise(x => setTimeout(x, 500)); await r.continue() })
    for (const [n, next] of [[1, 'R-2'], [2, 'R-3'], [3, 'R-4']] as const) {
      await page.keyboard.press('c')
      await expect.poll(() => sent.length).toBe(n)
      await thereNow(page, next, 'area')
      await page.waitForTimeout(100)
    }
    await page.context().close()
  })
})

/** The controls that sign something or cannot be taken back, by the name each has in the page's
 *  source (`v-signs:name`). `opener` is what puts it on the screen; `ready` is what it needs then.
 *  `covered`: in a narrow window the top bar lies over the opener, so only a key reaches it.
 *  `quiet`: it sends nothing, and has a test of its own. */
interface Control { at: (d: Signs) => string, opener?: (p: Page) => ReturnType<Page['locator']>, ready?: (p: Page) => Promise<unknown>, before?: (p: Page) => Promise<unknown>, covered?: boolean, quiet?: boolean }
interface Signs { slug: string, calm: string, shut: string, area: string, asks: string, edits: string }
const board = (d: Signs) => `/sessions/${d.slug}`
const calm = (d: Signs) => `/sessions/${d.calm}`
const section = (k: string) => (d: Signs) => `/sessions/${d.slug}?view=workbook&section=${k}`
const talk = (q: string) => (d: Signs) => `/sessions/${d.slug}?view=conversation&point=${q}`
const inArea = (d: Signs) => areaUrl(d.area)
const asked = (d: Signs) => `/sessions/${d.asks}?view=workbook&section=decisions`
const noted = (d: Signs) => `/sessions/${d.asks}?view=conversation&point=Q-1`
const unwanted = (d: Signs) => `/sessions/${d.asks}?view=conversation&point=Q-2`
const pick = (p: Page) => p.locator('[data-outcome="dropped"]').check()
/** The desk says that it has these words already, so the page asks. */
async function askedAgain(p: Page) {
  await p.route('**/messages', r => r.fulfill({ json: { id: 1, again: true } }), { times: 1 })
  await p.getByTestId('composer').fill('A word.')
  await p.waitForTimeout(READ)
  await p.getByTestId('composer').press('Enter')
  await p.getByTestId('ask-again').waitFor()
}
const CONTROLS: Record<string, Control> = {
  'confirm': { at: inArea },
  'send-back': { at: inArea, opener: p => p.getByTestId('send-back'), ready: p => p.getByTestId('send-back-note').fill('Wrong.') },
  'raise': { at: inArea, opener: p => p.getByTestId('raise'), ready: p => p.getByTestId('raise-text').fill('Which?') },
  'batch': { at: inArea, opener: p => p.getByTestId('open-batch') },
  'decision-confirm': { at: section('decisions') },
  'sheet-confirm': { at: section('workflows') },
  'choose-option': { at: section('backend') },
  'card-confirm': { at: talk('Q-3') },
  'choose-here': { at: talk('Q-1') },
  'not-yet': { at: talk('Q-1') },
  'send': { at: board, ready: p => p.getByTestId('composer').fill('A word.') },
  'send-again': { at: board, ready: askedAgain },
  'once-is-enough': { at: board, ready: askedAgain, quiet: true },
  'choose': { at: section('backend'), opener: p => p.locator('[data-open-point="Q-1"]'), ready: p => p.locator('[data-point="Q-1"] input').first().check() },
  'switch': { at: board },
  'trail-confirm': { at: board, opener: p => p.locator('[data-read]').first() },
  'not-why': { at: board, before: p => p.locator('[data-read]').first().click(), opener: p => p.locator('[data-not-why]') },
  'accept': { at: calm },
  'not-now': { at: calm },
  'change': { at: calm, opener: p => p.getByRole('button', { name: 'Change it' }), ready: p => p.getByLabel('What should change?').fill('Shorter.') },
  'review-one': { at: board, opener: p => p.getByTestId('review-all') },
  'review-all': { at: board, opener: p => p.getByTestId('review-all') },
  'change-yes': { at: asked },
  'change-no': { at: asked },
  'heard-yes': { at: noted },
  'heard-no': { at: noted },
  'withdraw-yes': { at: unwanted },
  'withdraw-no': { at: unwanted },
  'edits': { at: d => areaUrl(d.edits), opener: p => p.getByTestId('open-edits'), ready: p => p.locator('[data-tick="R-1"]').check() },
  'close': { at: board, opener: p => p.getByTestId('close-open'), ready: pick, covered: true },
  'reopen': { at: d => `/sessions/${d.shut}` },
  'answer': { at: () => `/projects/${PROJECT()}/blockers`, opener: p => p.locator('[data-answer]').first(), ready: p => p.locator('[data-answer-text]').fill('This one.') },
}
/** Where what opens it is double clicked; in the first two the control itself is pressed too. */
const WINDOWS = [[1280, 720], [700, 600], [760, 640], [640, 620]] as const

test.describe('one press, one act, on every control that signs or cannot be taken back', () => {
  let d: Signs
  let made = 0
  test.beforeAll(async ({ browser }) => {
    try { agent('project', 'new', PROJECT(), '--title', 'Reading', '--spec', 'A spec', '--scope', 'One page') }
    catch (e) { if (!String(e).includes('exists')) throw e }
    const name = `signs-${++made}`
    const slug = area(name)
    const point = (n: number) => agent('point', 'add', '--session', slug, '--section', 'backend', '--label', String(n), '--title', `Point ${n}`, '--question', `Which way, ${n}?`, '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
    const decide = (n: number) => agent('decision', 'add', '--session', slug, '--title', `Way ${n}`, '--resolves', `Q-${n}`, '--chosen', 'B: Careful', '--rejected', 'A: Simple :: loses notes', '--req', 'R-1')
    for (const n of [1, 2, 3, 4]) point(n)
    const page = await developerPage(browser)
    for (const n of [2, 3, 4]) {
      const p = (JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, content_hash: string }[] }).points.find(p => p.ref === `Q-${n}`)!
      const r = await page.request.post(`/api/sessions/${slug}/points/${p.ref}/choose`, { data: { option: 'B', hash: p.content_hash }, headers: { origin: desk.url } })
      expect(r.status()).toBe(200)
    }
    // Q-1 is open, Q-2 waits on the agent's write-up, Q-3 and Q-4 wait on a confirm.
    decide(3)
    decide(4)
    const body = join(desk.dir, `${engine()}-sheet.md`)
    writeFileSync(body, 'One step after the other.')
    agent('sheet', 'add', '--session', slug, '--kind', 'workflow', '--title', 'The way through', '--body-file', body, '--section', 'workflows', '--req', 'R-1')
    const quiet = JSON.parse(agent('session', 'new', '--title', `Quiet ${engine()}`, '--source-text', 'One proposal.')).slug
    agent('say', '--session', quiet, '--proposal', 'Change the title', 'A shorter one.')
    agent('question', 'add', `SIGNS-${engine().toUpperCase()}-Q${made}`, '--project', PROJECT(), '--question', 'Which one wins?', '--owner', 'e2e-developer', '--state', 'draft')
    const shut = JSON.parse(agent('session', 'new', '--title', `Shut ${engine()}`, '--source-text', 'Closed.')).slug
    const r = await page.request.post(`/api/sessions/${shut}/close`, { data: { outcome: 'dropped', note: '' }, headers: { origin: desk.url } })
    expect(r.status()).toBe(200)
    // Here an agent wants to replace a confirmed decision.
    const asks = JSON.parse(agent('session', 'new', '--title', `Asks ${engine()}`, '--source-text', 'One question.')).slug
    agent('req', 'add', '--session', asks, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
    const way = (title: string, ...more: string[]) => agent('decision', 'add', '--session', asks, '--title', title, '--chosen', 'B: Careful', '--rejected', 'A: Simple :: rusts', '--req', 'R-1', ...more)
    way('Glass')
    const all = JSON.parse(agent('session', 'show', asks)) as Record<'requirements' | 'decisions', { ref: string, content_hash: string }[]>
    const items = [...all.requirements, ...all.decisions].map(i => ({ ref: i.ref, hash: i.content_hash }))
    expect((await page.request.post(`/api/sessions/${asks}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
    way('Steel', '--supersedes', 'D-1', '--reason', 'It is better.')
    // And has noted an answer from the conversation.
    agent('point', 'add', '--session', asks, '--section', 'backend', '--label', '1', '--title', 'The bench', '--question', 'Which bench?', '--option', 'A: Oak', '--option', 'B: Steel', '--req', 'R-1')
    agent('point', 'heard', '--session', asks, 'Q-1', '--option', 'B', '--said', 'Steel, please.')
    // And asks to withdraw a question that is answered.
    agent('point', 'add', '--session', asks, '--section', 'backend', '--label', '2', '--title', 'The lamp', '--question', 'Which lamp?', '--option', 'A: Round', '--option', 'B: Long', '--req', 'R-1')
    const lamp = (JSON.parse(agent('session', 'desk', asks)) as { points: { ref: string, content_hash: string }[] }).points.find(p => p.ref === 'Q-2')!
    expect((await page.request.post(`/api/sessions/${asks}/points/Q-2/choose`, { data: { option: 'B', hash: lamp.content_hash }, headers: { origin: desk.url } })).status()).toBe(200)
    agent('withdraw', '--session', asks, 'Q-2', '--reason', 'Not in this ticket.')
    // And here two edits of confirmed requirements wait.
    const edits = `edits-${made}`
    const two = area(edits)
    const reqs = (JSON.parse(agent('session', 'show', two)) as { requirements: { ref: string, content_hash: string }[] }).requirements
    expect((await page.request.post(`/api/sessions/${two}/confirm`, { data: { items: reqs.map(i => ({ ref: i.ref, hash: i.content_hash })) }, headers: { origin: desk.url } })).status()).toBe(200)
    for (const r of ['R-1', 'R-2']) agent('req', 'amend', '--session', two, r, '--text', `Other words for ${r}.`, '--reason', 'Rain', '--cause', 'spec')
    d = { slug, calm: quiet, shut, area: name, asks, edits }
    await page.context().close()
  })

  test('every one in the source is tested here, and nothing else writes to the desk', () => {
    const app = resolve(import.meta.dirname, '../app')
    const files = readdirSync(app, { recursive: true, encoding: 'utf8' }).filter(f => /\.(vue|ts)$/.test(f)).map(f => [f, readFileSync(join(app, f), 'utf8')] as const)
    const marked = files.filter(([f]) => f.endsWith('.vue')).flatMap(([, s]) => [...s.matchAll(/v-signs:([a-z-]+)/g)].map(m => m[1]!))
    expect(marked.sort()).toEqual(Object.keys(CONTROLS).sort())
    // One way out (`write`, which asks for a press), beside signing in and the page's own use count.
    const posts = files.flatMap(([f, s]) => [...s.matchAll(/method: '(POST|PUT|PATCH|DELETE)'/g)].map(() => f.split('/').pop()))
    expect(posts.sort()).toEqual(['useDesk.ts', 'usePageUse.ts', 'useSignIn.ts'])
  })

  /** A page on which one control can be pressed in every way, on a desk that only counts. */
  async function pressing(page: Page, name: string) {
    const c = CONTROLS[name]!
    await notePresses(page)
    // A press that reached a handler past the rule. The last safeguard stops it, and says this.
    const past: string[] = []
    page.on('console', (m) => { if (m.text().includes('This button has a fault')) past.push(m.text()) })
    // Whatever presses such a control as soon as it is there (not one that is only busy again), and again a quarter of a second
    // later, with no key or mouse: too soon each time. Until `still`: what the page says after a
    // real press must be about that one.
    await page.addInitScript(() => {
      const early = (el: HTMLElement) => {
        const w = window as unknown as { still?: boolean, early?: number }
        if (w.still) return
        const t = performance.now()
        w.early = (w.early ?? 0) + 1
        el.click()
        setTimeout(() => {
          // Not one that has gone since: the rule listens on the window, and never hears of that.
          if (!w.still && el.isConnected && performance.now() - t < 450) el.click()
          w.early!--
        }, 250)
      }
      new MutationObserver((all) => {
        for (const m of all) if ((m.target as HTMLElement).matches('[aria-disabled="true"]:not([data-busy])')) early(m.target as HTMLElement)
        for (const m of all) for (const n of m.addedNodes) if (n instanceof HTMLElement) for (const el of [n, ...n.querySelectorAll<HTMLElement>('[data-signs]')]) if (el.dataset.signs) early(el)
      }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['aria-disabled'] })
    })
    // The desk refuses, so the control stays as it was, for the next press and the next window.
    let writes = 0
    await page.route('**/api/**', (r) => {
      if (r.request().method() !== 'POST') return r.continue()
      writes++
      return r.fulfill({ status: 409, json: { error: 'Not in this test.' } })
    })
    const it = page.locator(`[data-signs="${name}"]`).first()
    const twice = async (l: typeof it) => {
      // Goes there, and waits until nothing lies over it.
      await l.hover()
      for (const clickCount of [1, 2]) {
        await page.mouse.down({ clickCount })
        await page.mouse.up({ clickCount })
        await page.waitForTimeout(120)
      }
      return lastGap(page)
    }
    const byKey = () => !!c.covered && page.viewportSize()!.width < 1280
    const open = async (opens = true) => {
      await page.goto(c.at(d))
      await c.before?.(page)
      if (c.opener) await expect(c.opener(page)).toBeEnabled()
      if (!opens) return
      if (byKey()) await c.opener!(page).press('Enter')
      else await c.opener?.(page).click()
      await c.ready?.(page)
      await expect(it).toBeEnabled()
    }
    const enterHeld = async (ms: number) => {
      for (let i = 0; i < ms / 100; i++) {
        await it.evaluateAll(all => (all[0] as HTMLElement | undefined)?.focus())
        await page.keyboard.down('Enter')
        await page.waitForTimeout(100)
      }
      await page.keyboard.up('Enter')
    }
    const note = page.getByTestId('press-note')
    /** No more early presses, once the second of each was made: a control that is disabled when it
     *  appears takes no notice of the first. */
    const still = async () => {
      await page.waitForFunction(() => !(window as unknown as { early?: number }).early)
      await page.evaluate(() => { (window as unknown as { still: boolean }).still = true })
    }
    return { it, note, past, still, twice, open, enterHeld, byKey, writes: () => writes }
  }
  /** What opens it, double clicked and with Enter held: the rest of that press meets the control. */
  async function onOpener(page: Page, name: string, p: Awaited<ReturnType<typeof pressing>>, where: string, ways: ('click' | 'Enter')[]) {
    const c = CONTROLS[name]!
    if (!c.opener) return
    // Counted from before the page opens: what is there at once is pressed at once.
    let before = p.writes()
    if (ways.includes('click') && !p.byKey()) {
      await inTime(async () => {
        before = p.writes()
        await p.open(false)
        return p.twice(c.opener!(page))
      })
      await page.waitForTimeout(300)
      expect(p.writes() - before, `${where}: a double click on what opens it`).toBe(0)
    }
    if (ways.includes('Enter')) {
      before = p.writes()
      await p.open(false)
      await c.opener(page).focus()
      await page.keyboard.down('Enter')
      await p.it.waitFor()
      await p.enterHeld(900)
      expect(p.writes() - before, `${where}: Enter held on what opens it`).toBe(0)
    }
  }
  /** The control itself, in every way there is. The desk refuses, so it stays for the next press. */
  async function onItself(page: Page, p: Awaited<ReturnType<typeof pressing>>, where: string) {
    // Counted from before the page opens, with the presses made as the control appears.
    let before = 0
    const again = async () => {
      await page.waitForTimeout(READ)
      // A dialog closes also when the desk refuses.
      if (!await p.it.count()) await p.open()
      await expect(p.it).toBeEnabled()
      await p.still()
    }
    await inTime(async () => {
      before = p.writes()
      await p.open()
      await p.still()
      return p.twice(p.it)
    })
    await expect.poll(() => p.writes() - before, `${where}: a double click`).toBe(1)
    // The rest of a press that acted is no news. Looked at once: a message goes away by itself.
    await page.waitForTimeout(300)
    expect(await p.note.textContent(), 'the page says nothing').toBe('')
    // Any sooner, and Enter would be one more press of the double click.
    await again()
    await p.it.focus()
    await p.enterHeld(1200)
    expect(p.writes() - before, `${where}: a held Enter`).toBe(2)
    expect(await p.note.textContent(), 'the page says nothing').toBe('')
    // VoiceOver presses with neither.
    await again()
    await p.it.evaluate(e => (e as HTMLElement).click())
    await expect.poll(() => p.writes() - before, `${where}: assistive technology`).toBe(3)
  }

  /** Those that sign words the reader was shown. The others send the reader's own. Not `edits`: when its words change, the tick
   *  goes and there is nothing to press (many.spec.ts). */
  const SIGNED = ['confirm', 'batch', 'decision-confirm', 'sheet-confirm', 'choose-option', 'card-confirm', 'choose-here', 'choose', 'switch', 'trail-confirm', 'not-why', 'review-one', 'review-all', 'change-yes', 'change-no', 'heard-yes', 'heard-no', 'withdraw-yes', 'withdraw-no', 'close', 'answer']
  /** A page on which the desk's answers can change under one control, or a write can hang. */
  async function counted(page: Page, name: string) {
    const c = CONTROLS[name]!
    let changed = false
    let served = 0
    let writes = 0
    let gate: Promise<void> | null = null
    const alter = (x: unknown): void => {
      if (Array.isArray(x)) return x.forEach(alter)
      if (!x || typeof x !== 'object') return
      const o = x as Record<string, unknown>
      if (typeof o.content_hash === 'string') o.content_hash += '-new'
      // A project's question has no hash: its words stand for it.
      if (typeof o.question === 'string' && Array.isArray(o.keys)) o.question += ' Changed.'
      Object.values(o).forEach(alter)
    }
    await page.route('**/api/**', async (r) => {
      if (r.request().method() === 'POST') {
        writes++
        await gate
        return r.fulfill({ status: 409, json: { error: 'Not in this test.' } })
      }
      if (!changed) return r.continue()
      const res = await r.fetch()
      const body = await res.json()
      alter(body)
      if (/-new"| Changed\./.test(JSON.stringify(body))) served++
      return r.fulfill({ response: res, json: body })
    })
    await page.goto(c.at(d))
    await c.before?.(page)
    await c.opener?.(page).click()
    await c.ready?.(page)
    const it = page.locator(`[data-signs="${name}"]`).first()
    await expect(it).toBeEnabled()
    await page.waitForTimeout(READ)
    return {
      it, writes: () => writes, change: () => { changed = true }, served: () => served,
      hold: () => {
        let go = () => {}
        gate = new Promise((r) => { go = r })
        return () => go()
      },
    }
  }
  for (const name of SIGNED) {
    test(`${name}: what it signs changed in front of the reader, so the first press sends nothing and the next one does`, async ({ browser }) => {
      const page = await developerPage(browser)
      const p = await counted(page, name)
      p.change()
      await expect.poll(p.served, { timeout: 20_000 }).toBeGreaterThan(1)
      await page.waitForTimeout(READ + 200)
      await p.it.click()
      await page.waitForTimeout(900)
      expect(p.writes(), 'the first press').toBe(0)
      await expect(p.it).toBeEnabled()
      await p.it.click()
      await expect.poll(p.writes, 'the next press').toBe(1)
      // An answer may be on its way through the test just now.
      await page.unrouteAll({ behavior: 'ignoreErrors' })
      await page.context().close()
    })
  }
  const SENDS = Object.keys(CONTROLS).filter(name => !CONTROLS[name]!.quiet)
  for (const name of SENDS) {
    test(`${name}: pressed while the page is busy, it sends nothing and says so`, async ({ browser }) => {
      const page = await developerPage(browser)
      const p = await counted(page, name)
      const go = p.hold()
      await p.it.click()
      await expect.poll(p.writes).toBe(1)
      await expect(p.it).toHaveAttribute('data-busy', /./)
      // Sooner, and in the same place, it is taken for the rest of the press that acted: see SILENT_MS.
      await page.waitForTimeout(3000)
      // Where it is, as a reader would: it is announced as not to be pressed, and `click` waits for that.
      await p.it.scrollIntoViewIfNeeded()
      const b = (await p.it.boundingBox())!
      await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2)
      await expect(page.getByTestId('press-note')).toContainText('the page is still busy')
      go()
      // Ready again, or gone with its window: a batch with nothing left to say closes.
      await expect(page.locator(`[data-signs="${name}"][data-busy]`)).toHaveCount(0)
      await page.waitForTimeout(500)
      expect(p.writes()).toBe(1)
      // An answer may be on its way through the test just now.
      await page.unrouteAll({ behavior: 'ignoreErrors' })
      await page.context().close()
    })
  }

  // The rule is in one place (usePresses.ts). Every control has to be connected to it: that is
  // tried with every press, in one window.
  for (const name of SENDS) {
    test(`${name}: a double click and a held Enter act once, and not at all on what they opened`, async ({ browser }) => {
      test.skip(engine() !== 'desk', 'Which engine it is makes no difference to the connection.')
      const page = await developerPage(browser)
      const p = await pressing(page, name)
      await onOpener(page, name, p, 'connected', ['click', 'Enter'])
      await onItself(page, p, 'connected')
      expect(p.past, 'no press went past the rule').toEqual([])
      await page.context().close()
    })
  }

  test('once-is-enough: a press as it appears, or while the page is busy, takes no words away', async ({ browser }) => {
    const page = await developerPage(browser)
    // Pressed at once, and again a quarter of a second later.
    await page.addInitScript(() => {
      new MutationObserver(() => {
        const b = document.querySelector<HTMLElement>('[data-test="once-is-enough"]')
        if (!b || b.dataset.early) return
        b.dataset.early = '1'
        b.click()
        setTimeout(() => b.click(), 250)
      }).observe(document, { subtree: true, childList: true })
    })
    const p = await counted(page, 'once-is-enough')
    const box = page.getByTestId('composer')
    await expect(p.it).toHaveAttribute('data-early', '1')
    await expect(box).toHaveValue('A word.')
    await expect(page.getByTestId('press-note')).toContainText('That press did nothing, because the page had just changed. Read what it shows now.')
    const go = p.hold()
    await page.getByTestId('send-again').click()
    await expect.poll(p.writes).toBe(1)
    await p.it.evaluate(e => (e as HTMLElement).click())
    await expect(page.getByTestId('press-note')).toContainText('the page is still busy')
    await expect(box).toHaveValue('A word.')
    go()
    await expect(page.locator('[data-signs="once-is-enough"][data-busy]')).toHaveCount(0)
    await expect(box).toHaveValue('A word.')
    await page.waitForTimeout(READ)
    await p.it.click()
    await expect(box).toHaveValue('')
    expect(p.writes()).toBe(1)
    await page.unrouteAll({ behavior: 'ignoreErrors' })
    await page.context().close()
  })

  // A press between the button's arrival in the page and the end of the drawing.
  test('a press in the very moment a control arrives is judged by the rule', async ({ browser }) => {
    const page = await developerPage(browser)
    const faults: string[] = []
    page.on('console', m => { if (m.text().includes('This button has a fault')) faults.push(m.text()) })
    await page.addInitScript(() => {
      const w = window as unknown as { pressed: number }
      w.pressed = 0
      const insert = Node.prototype.insertBefore
      Node.prototype.insertBefore = function <T extends Node>(this: Node, node: T, before: Node | null): T {
        const r = insert.call(this, node, before) as T
        const go = node.isConnected && node instanceof HTMLElement && node.querySelector<HTMLElement>('[data-test="batch-go"]')
        if (go) {
          w.pressed++
          go.click()
        }
        return r
      }
    })
    let writes = 0
    await page.route('**/confirm', (r) => { writes++; return r.fulfill({ status: 409, json: { error: 'Not in this test.' } }) })
    await page.goto(CONTROLS.batch!.at(d))
    await page.getByTestId('open-batch').click()
    await expect(page.getByTestId('batch-go')).toBeVisible()
    await expect(page.getByTestId('press-note')).toContainText('That press did nothing, because the page had just changed. Read what it shows now.')
    expect(await page.evaluate(() => (window as unknown as { pressed: number }).pressed)).toBeGreaterThan(0)
    expect(faults).toEqual([])
    expect(writes).toBe(0)
    await page.context().close()
  })

  // The rule itself, in every window and in both engines, on one control of each kind: there from
  // the start, in a form, in a dialog, and behind an opener that only a key reaches.
  for (const name of ['confirm', 'send-back', 'batch', 'close']) {
    for (const [i, [width, height]] of WINDOWS.entries()) {
      if (i > 1 && !CONTROLS[name]!.opener) continue
      test(`the rule on ${name} at ${width}x${height}`, async ({ browser }) => {
        const page = await developerPage(browser)
        await page.setViewportSize({ width, height })
        const p = await pressing(page, name)
        await onOpener(page, name, p, `${width}x${height}`, i > 1 && !p.byKey() ? ['click'] : ['click', 'Enter'])
        if (i < 2) await onItself(page, p, `${width}x${height}`)
        expect(p.past, 'no press went past the rule').toEqual([])
        await page.context().close()
      })
    }
  }

  test('a press that came too soon says so, and the next one counts', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    const slug = area('soon')
    await page.goto(areaUrl('soon'))
    await page.setViewportSize({ width: 700, height: 600 })
    // The button inside the dialog, with a click at the moment it is there.
    await page.evaluate(() => {
      const o = new MutationObserver(() => {
        const go = document.querySelector<HTMLElement>('[data-test="batch-go"]')
        if (!go) return
        o.disconnect()
        go.click()
      })
      o.observe(document, { subtree: true, childList: true })
    })
    await page.getByTestId('open-batch').click()
    await expect(page.getByTestId('press-note')).toHaveText('That press did nothing, because the page had just changed. Read what it shows now.')
    expect(sent).toEqual([])
    await page.getByTestId('batch-go').click()
    await expect.poll(() => sent).toEqual([['R-1', 'R-2', 'R-3', 'R-4']])
    expect(await page.getByTestId('press-note').textContent(), 'the page says nothing').toBe('')
    expect((JSON.parse(agent('session', 'show', slug)) as { requirements: { status: string }[] }).requirements.map(r => r.status)).toEqual(Array(4).fill('confirmed'))
    await page.context().close()
  })

  test('a control without the rule sends nothing, and says that it has a fault', async ({ browser }) => {
    const page = await developerPage(browser)
    const sent = confirms(page)
    const errors: string[] = []
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()) })
    area('unmarked')
    await page.goto(areaUrl('unmarked'))
    await expect(page.getByTestId('confirm')).toBeEnabled()
    await page.getByTestId('confirm').evaluate(e => e.removeAttribute('data-signs'))
    await page.getByTestId('confirm').click()
    await expect(page.getByRole('status')).toContainText('Nothing was saved. This button has a fault')
    expect(sent).toEqual([])
    expect(errors.join()).toContain('v-signs')
    await page.context().close()
  })

  // What a press sends goes out once, whatever becomes of it, and the page says what did.
  for (const view of ['area', 'list'] as const) {
    test(`${view}: a slow, a silent, a signed-out and a stopped desk each get one request, and the page says what became of it`, async ({ browser }) => {
      const page = await developerPage(browser)
      const sent = confirms(page)
      const name = `late-answer-${view}`
      const slug = area(name)
      const go = page.getByTestId(view === 'area' ? 'confirm' : 'detail-confirm')
      const said = view === 'area' ? page.getByRole('status') : page.getByTestId('notice')
      await page.goto(view === 'area' ? areaUrl(name) : listUrl(slug))
      const path = '**/api/sessions/*/confirm'
      const cases = [
        ['signed out', (r: import('@playwright/test').Route) => r.fulfill({ status: 403, json: { error: 'Sign in again.' } }), view === 'area' ? `RD:${name}-1 was not confirmed: Sign in again.` : 'Nothing was saved: Sign in again.'],
        ['no answer', (r: import('@playwright/test').Route) => r.abort(), 'It may or may not be saved: check before you press again.'],
        ['stopped', (r: import('@playwright/test').Route) => r.fulfill({ status: 503, body: 'Drafting Desk is not running.' }), 'It may or may not be saved: check before you press again. Drafting Desk is not running. Start it from the Millryte menu.'],
        // The press before the last one may have been recorded: no refusal takes that back.
        ['signed out later', (r: import('@playwright/test').Route) => r.fulfill({ status: 403, json: { error: 'Sign in again.' } }), 'It may or may not be saved: check before you press again. Sign in again.'],
      ] as const
      for (const [i, [what, answer, words]] of cases.entries()) {
        await page.route(path, answer)
        await go.click()
        await expect(said, what).toContainText(words)
        await page.waitForTimeout(1500)
        expect(sent, what).toHaveLength(i + 1)
        await page.unroute(path)
      }
      // Slow: pressed once more meanwhile, by hand and by key.
      await page.route(path, async (r) => { await new Promise(done => setTimeout(done, 3000)); await r.continue() })
      await go.click()
      await page.keyboard.press('c')
      await page.waitForTimeout(700)
      await page.keyboard.press('c')
      await expect(said).toContainText('Confirmed', { timeout: 15_000 })
      expect(sent).toHaveLength(cases.length + 1)
      await page.context().close()
    })
  }

  test('what was saved is not called unsaved when the page cannot be read again, so nobody sends it twice', async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = area('unread')
    await page.goto(listUrl(slug))
    await at(page, 'D-1')
    await page.getByTestId('composer').fill('Only once.')
    await page.route('**/api/**', r => r.request().method() === 'GET' ? r.abort() : r.continue())
    await page.waitForTimeout(READ)
    await page.keyboard.press('Enter')
    await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
    await expect(page.getByTestId('composer')).toHaveValue('')
    expect((JSON.parse(agent('inbox', '--session', slug)) as { messages: { body: string }[] }).messages.map(m => m.body)).toEqual(['Only once.'])
    await page.context().close()
  })
})
