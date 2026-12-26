import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'

// Words that were typed and not sent (DEV-1698) are there again when the reader comes back:
// from another item, another area, another page, a reload or another tab. The item and the area
// say so. Only sending them, or emptying the box, ends them.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'drafts' })

const WORDS = 'Too long. Say it in one line.'
const project = () => `drafts-${test.info().project.name}`
test.beforeAll(() => {
  // A worker can come through here more than once.
  try { agent('project', 'new', project(), '--title', 'Drafts') }
  catch (e) { if (!String(e).includes('exists')) throw e }
})
function area(name: string): string {
  const slug = JSON.parse(agent('session', 'new', '--title', `Drafts ${name}`, '--project', project(), '--area', name, '--source-text', 'An area.')).slug
  const f = join(desk.dir, `${project()}-${name}.json`)
  const text = (n: number) => `Sentence ${n} of ${name}.`
  writeFileSync(f, JSON.stringify({ requirements: [1, 2, 3].map(n => ({ kind: 'functional', origin: 'ticket', key: `DR:${name}-${n}`, spec_kind: 'fr', spec_text: text(n), text: text(n) })) }))
  agent('import', '--session', slug, '--file', f)
  return slug
}
const url = (name: string) => `/projects/${project()}/areas/${name}`
const at = (page: Page, ref: string) => expect(page.locator('[data-detail]')).toHaveAttribute('data-detail', ref)
const mark = (page: Page, ref: string) => page.locator(`[data-item="${ref}"]`).getByTestId('unsent')
const chip = (page: Page, name: string) => page.getByTestId('area-strip').locator('a', { hasText: name })
const inbox = (slug: string) => (JSON.parse(agent('inbox', '--session', slug)) as { messages: { body: string }[] }).messages.map(m => m.body)

const FORMS = {
  'send back': { opener: 'send-back', box: 'send-back-note' },
  'question': { opener: 'raise', box: 'raise-text' },
} as const

for (const [form, f] of Object.entries(FORMS)) {
  test(`${form}: the words are there again after another item, another area, Back, a link and a reload`, async ({ browser }) => {
    const page = await developerPage(browser)
    const [here, there] = [`${f.opener}-one`, `${f.opener}-two`]
    area(here)
    area(there)
    await page.goto(url(here))
    await at(page, 'R-1')
    await expect(page.getByTestId('unsent')).toHaveCount(0)
    await page.getByTestId(f.opener).click()
    const box = page.getByTestId(f.box)
    await box.fill(WORDS)
    await expect(mark(page, 'R-1')).toHaveText('Not sent')

    // J, once the writer has left the box, and a click on the item.
    await page.locator('h1').first().click()
    await page.keyboard.press('j')
    await at(page, 'R-2')
    await expect(box).toHaveCount(0)
    await expect(mark(page, 'R-1')).toBeVisible()
    await expect(mark(page, 'R-2')).toHaveCount(0)
    await page.locator('[data-item="R-1"]').click()
    await expect(box).toHaveValue(WORDS)

    // Another area, whose first item has the same ref, and Back.
    await chip(page, there).click()
    await expect(page.locator('h1').first()).toContainText(there)
    await at(page, 'R-1')
    await expect(box).toHaveCount(0)
    await expect(chip(page, here).getByTestId('unsent')).toHaveText('Not sent')
    await expect(chip(page, there).getByTestId('unsent')).toHaveCount(0)
    await page.goBack()
    await expect(box).toHaveValue(WORDS)

    // A link to another page, and one that names the item.
    await page.goto(`/projects/${project()}/blockers`)
    await page.goto(`${url(here)}?item=R-1`)
    await expect(box).toHaveValue(WORDS)
    await page.reload()
    await expect(box).toHaveValue(WORDS)

    // Escape puts the form away, not the words; an empty box ends them.
    await expect(mark(page, 'R-1')).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(box).toHaveCount(0)
    await expect(mark(page, 'R-1')).toBeVisible()
    await page.getByTestId(f.opener).click()
    await expect(box).toHaveValue(WORDS)
    await box.fill('')
    await expect(page.getByTestId('unsent')).toHaveCount(0)
    await page.reload()
    await at(page, 'R-1')
    await expect(box).toHaveCount(0)
    await page.context().close()
  })
}

test('an item with kept words is not confirmed by C', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('keyc')
  await page.goto(url('keyc'))
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill(WORDS)
  await page.reload()
  await expect(page.getByTestId('send-back-note')).toHaveValue(WORDS)
  await page.waitForTimeout(READ)
  await page.keyboard.press('c')
  await expect(page.getByTestId('shortcut-note')).toContainText('a form is open')
  expect((JSON.parse(agent('session', 'show', slug)) as { requirements: { status: string }[] }).requirements[0]!.status).not.toBe('confirmed')
  await page.context().close()
})

test('an item that an agent changed after the words were typed says so, in an open form and after a reload', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('changed')
  await page.goto(url('changed'))
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill(WORDS)
  const said = page.getByTestId('changed-since')
  await expect(said).toHaveCount(0)
  agent('req', 'amend', '--session', slug, '--text', 'Something else entirely.', '--reason', 'Rewritten.', '--cause', 'spec', 'R-1')
  await expect(page.locator('[data-detail]')).toContainText('Something else entirely.', { timeout: 15_000 })
  await expect(said).toHaveText('DR:changed-1 was changed after you began to write. Read it again before you send.')
  await page.reload()
  await expect(page.getByTestId('send-back-note')).toHaveValue(WORDS)
  await expect(said).toBeVisible()
  // Begun anew, they are about the item as it is now.
  await page.getByTestId('send-back-note').fill('')
  await page.getByTestId('send-back-note').fill('Better.')
  await expect(said).toHaveCount(0)
  await page.context().close()
})

test('sent words are gone, also in another tab, and an answer that comes late ends only its own', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('sent')
  await page.goto(url('sent'))
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill(WORDS)
  const other = await page.context().newPage()
  await other.goto(url('sent'))
  await expect(other.getByTestId('send-back-note')).toHaveValue(WORDS)

  let release = () => {}
  const gate = new Promise<void>((r) => { release = r })
  await page.route('**/messages', async (r) => { await gate; await r.continue() })
  await page.waitForTimeout(READ)
  await page.getByTestId('send-back-go').click()
  await page.locator('[data-item="R-2"]').click()
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill('About the second.')
  release()
  await expect(mark(page, 'R-1')).toHaveCount(0)
  await at(page, 'R-2')
  await expect(page.getByTestId('send-back-note')).toHaveValue('About the second.')
  await expect(mark(other, 'R-1')).toHaveCount(0)
  await expect(mark(other, 'R-2')).toBeVisible()
  expect(inbox(slug)).toHaveLength(1)
  await page.context().close()
})

test('words about an item that left the list are still shown, until they are deleted', async ({ browser }) => {
  const page = await developerPage(browser)
  area('left')
  await page.goto(url('left'))
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill(WORDS)
  await page.keyboard.press('Escape')
  await page.waitForTimeout(READ)
  await page.getByTestId('confirm').click()
  await at(page, 'R-2')
  const kept = page.getByTestId('kept-words')
  await expect(kept).toContainText('R-1 · Send back')
  await expect(kept).toContainText(WORDS)
  await page.reload()
  await expect(kept).toContainText(WORDS)
  await kept.getByRole('button', { name: 'Delete these words' }).click()
  await expect(kept).toHaveCount(0)
  await page.reload()
  await at(page, 'R-2')
  await expect(kept).toHaveCount(0)
  await page.context().close()
})

test('blockers: a late answer closes its own box, and the words in the other stay', async ({ browser }) => {
  const page = await developerPage(browser)
  area('asks')
  for (const q of ['First?', 'Second?']) {
    await page.goto(url('asks'))
    await page.getByTestId('raise').click()
    await page.getByTestId('raise-text').fill(q)
    await page.getByTestId('raise-owner').fill('e2e-developer')
    await page.waitForTimeout(READ)
    await page.getByTestId('raise-go').click()
    await expect(page.getByTestId('raise-text')).toHaveCount(0)
  }
  await page.goto(`/projects/${project()}/blockers`)
  const box = (n: number) => page.locator(`[data-answer-text="ASKS-Q${n}"]`)
  let release = () => {}
  const gate = new Promise<void>((r) => { release = r })
  await page.route('**/answer', async (r) => { await gate; await r.continue() })
  await page.locator('[data-answer="ASKS-Q1"]').click()
  await box(1).fill('The first answer.')
  await page.waitForTimeout(READ)
  await page.locator('[data-answer-go="ASKS-Q1"]').click()
  await page.locator('[data-answer="ASKS-Q2"]').click()
  await box(2).fill('Half of the second')
  release()
  await expect(page.getByRole('status')).toContainText('Answered ASKS-Q1')
  await expect(box(1)).toHaveCount(0)
  await expect(box(2)).toHaveValue('Half of the second')
  await page.reload()
  await expect(box(2)).toHaveValue('Half of the second')
  await page.context().close()
})

test('a box that is there because it held words stays while they are written anew', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('anew')
  await page.goto(url('anew'))
  await page.getByTestId('raise').click()
  await page.getByTestId('raise-text').fill('Which?')
  await page.getByTestId('raise-owner').fill('e2e-developer')
  await page.waitForTimeout(READ)
  await page.getByTestId('raise-go').click()
  await expect(page.getByTestId('raise-text')).toHaveCount(0)
  agent('say', '--session', slug, '--proposal', 'Change the title', 'A shorter one.')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The way', '--question', 'Which way?', '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
  const hash = (JSON.parse(agent('session', 'desk', slug)) as { points: { content_hash: string }[] }).points[0]!.content_hash
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-1/choose`, { data: { option: 'B', hash }, headers: { origin: desk.url } })).status()).toBe(200)
  agent('decision', 'add', '--session', slug, '--title', 'Way', '--resolves', 'Q-1', '--chosen', 'B: Careful', '--rejected', 'A: Simple :: loses notes', '--req', 'R-1')
  const boxes = [
    { at: `/projects/${project()}/blockers`, opener: () => page.locator('[data-answer="ANEW-Q1"]'), box: () => page.locator('[data-answer-text="ANEW-Q1"]') },
    { at: `/sessions/${slug}`, opener: () => page.getByRole('button', { name: 'Change it' }), box: () => page.getByLabel('What should change?') },
    { at: `/sessions/${slug}`, opener: () => page.locator('[data-not-why]'), box: () => page.getByTestId('not-why-note') },
  ]
  for (const b of boxes) {
    await page.goto(b.at)
    await b.opener().click()
    await b.box().fill(WORDS)
    await page.reload()
    await expect(b.box()).toHaveValue(WORDS)
    await b.box().click()
    await page.keyboard.press('ControlOrMeta+a')
    await page.keyboard.press('Backspace')
    await expect(b.box()).toHaveValue('')
    await page.keyboard.type('Better.')
    await expect(b.box()).toHaveValue('Better.')
    // Closed by hand, it is closed.
    await b.opener().click()
    await expect(b.box()).toHaveCount(0)
  }
  await page.context().close()
})

test('a question keeps the keys that were changed by hand, and is sent with them', async ({ browser }) => {
  const page = await developerPage(browser)
  area('keys')
  await page.goto(url('keys'))
  await page.getByTestId('raise').click()
  const [text, keys] = [page.getByTestId('raise-text'), page.getByTestId('raise-keys')]
  await expect(keys).toHaveValue('DR:keys-1')
  await expect(page.getByTestId('unsent')).toHaveCount(0)
  await text.fill('Which?')
  await keys.fill('')
  await expect(keys).toHaveValue('')
  await page.reload()
  await expect(text).toHaveValue('Which?')
  await expect(keys).toHaveValue('')
  await keys.fill('DR:keys-2 DR:keys-3')
  await page.locator('[data-item="R-2"]').click()
  await page.getByTestId('raise').click()
  await expect(keys).toHaveValue('DR:keys-2')
  await page.locator('[data-item="R-1"]').click()
  await expect(keys).toHaveValue('DR:keys-2 DR:keys-3')
  // The address follows the item a moment later, and a reload opens what it names.
  await expect(page).toHaveURL(/item=R-1/)
  await page.reload()
  await expect(keys).toHaveValue('DR:keys-2 DR:keys-3')
  await page.waitForTimeout(READ)
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith('/questions'))
  await page.getByTestId('raise-go').click()
  expect((await sent).postDataJSON()).toMatchObject({ question: 'Which?', keys: ['DR:keys-2', 'DR:keys-3'] })
  await expect(text).toHaveCount(0)
  // What was sent is gone, the keys as well.
  await expect(page.getByTestId('unsent')).toHaveCount(0)
  await page.getByTestId('raise').click()
  await expect(keys).toHaveValue('DR:keys-1')
  await page.context().close()
})

test('keys taken out are kept with a question, and are back when none was asked', async ({ browser }) => {
  const page = await developerPage(browser)
  area('emptied')
  await page.goto(url('emptied'))
  const [form, text, keys] = [page.getByTestId('raise'), page.getByTestId('raise-text'), page.getByTestId('raise-keys')]
  // Closed, gone to another item, or loaded again: the same.
  const leave = {
    Escape: () => page.keyboard.press('Escape'),
    'another item': async () => {
      await page.locator('[data-item="R-2"]').click()
      await at(page, 'R-2')
      await page.locator('[data-item="R-1"]').click()
    },
    'a reload': () => page.reload(),
  }
  for (const [how, go] of Object.entries(leave)) {
    await form.click()
    await expect(keys, how).toHaveValue('DR:emptied-1')
    await keys.fill('')
    await expect(keys, how).toHaveValue('')
    await go()
    await at(page, 'R-1')
    await expect(keys, how).toHaveCount(0)
  }
  await form.click()
  await expect(keys).toHaveValue('DR:emptied-1')
  await keys.fill('')
  await text.fill('Which?')
  await page.keyboard.press('Escape')
  await expect(mark(page, 'R-1')).toBeVisible()
  await page.reload()
  await expect(text).toHaveValue('Which?')
  await expect(keys).toHaveValue('')
  await page.context().close()
})

test('words about an item that left one area do not come up beside the item of another', async ({ browser }) => {
  const page = await developerPage(browser)
  area('crossed')
  area('begun')
  for (const [name, words] of [['crossed', 'About the first of two.'], ['begun', 'About the first of one.']] as const) {
    await page.goto(url(name))
    await page.getByTestId('send-back').click()
    await page.getByTestId('send-back-note').fill(words)
    await page.keyboard.press('Escape')
    if (name === 'begun') continue
    await page.waitForTimeout(READ)
    await page.getByTestId('confirm').click()
    await at(page, 'R-2')
  }
  await page.reload()
  await expect(page.getByTestId('send-back-note')).toHaveValue('About the first of one.')
  await chip(page, 'crossed').click()
  await expect(page.locator('h1').first()).toContainText('crossed')
  await at(page, 'R-2')
  await expect(page.locator('[data-detail]')).toContainText('Sentence 2 of crossed.')
  await expect(page.getByTestId('send-back-note')).toHaveCount(0)
  await expect(page.getByTestId('kept-words')).toContainText('About the first of two.')
  await page.context().close()
})

test('session: a message and a wanted change are there after a reload', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('talk')
  agent('say', '--session', slug, '--proposal', 'Change the title', 'A shorter one.')
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('composer').fill('Half a message')
  await page.getByRole('button', { name: 'Change it' }).click()
  await page.getByLabel('What should change?').fill('Shorter still')
  await page.reload()
  await expect(page.getByTestId('composer')).toHaveValue('Half a message')
  await expect(page.getByLabel('What should change?')).toHaveValue('Shorter still')
  await expect(page.getByTestId('proposal').getByTestId('unsent')).toHaveText('Not sent')
  await page.waitForTimeout(READ)
  await page.getByTestId('composer').press('Enter')
  await expect(page.getByTestId('composer')).toHaveValue('')
  await page.goto(`/sessions/${slug}`)
  await expect(page.getByLabel('What should change?')).toHaveValue('Shorter still')
  await expect(page.getByTestId('composer')).toHaveValue('')
  await page.context().close()
})

test('words sent again after a reload, when nobody heard the first answer: "once is enough" ends the kept words too', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('again')
  /** Sent, and the answer is lost; after a reload the words are there and are sent again. */
  const lostThenAgain = async (address: string, box: string, press: () => Promise<void>) => {
    await page.waitForTimeout(READ)
    await page.route('**/messages', async (r) => { await r.fetch(); await r.abort() })
    await press()
    await expect(page.getByText('It may or may not be saved')).toBeVisible()
    await page.unrouteAll()
    await page.goto(address)
    await expect(page.getByTestId(box)).toHaveValue(WORDS)
    await page.waitForTimeout(READ)
    await press()
    await expect(page.getByTestId('ask-again')).toBeVisible()
    await page.waitForTimeout(READ)
    await page.getByTestId('once-is-enough').click()
    await expect(page.getByTestId('ask-again')).toHaveCount(0)
  }
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('composer').fill(WORDS)
  await lostThenAgain(`/sessions/${slug}`, 'composer', () => page.getByTestId('composer').press('Enter'))
  await page.reload()
  await expect(page.getByTestId('composer')).toHaveValue('')
  expect(inbox(slug)).toEqual([WORDS])

  await page.goto(url('again'))
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill(WORDS)
  await lostThenAgain(url('again'), 'send-back-note', () => page.getByTestId('send-back-go').click())
  await expect(page.getByTestId('unsent')).toHaveCount(0)
  await page.reload()
  await at(page, 'R-1')
  await expect(page.getByTestId('send-back-note')).toHaveCount(0)
  expect(inbox(slug)).toHaveLength(1)
  await page.context().close()
})

test('what the page says stands there once, and the box to write in stays in sight under it', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('room')
  await page.setViewportSize({ width: 1280, height: 700 })
  const error = 'Drafting Desk was updated while it was running. Copy anything you typed, restart Drafting Desk, then sign in with the new link.'
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The way', '--question', 'Which way?', '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
  for (let i = 1; i <= 12; i++) agent('say', '--session', slug, `Note ${i}: something the reader has read already.`)
  for (const view of ['', '?view=workbook', '?view=conversation&point=Q-1']) {
    await page.goto(`/sessions/${slug}${view}`)
    const box = page.getByTestId('composer')
    await box.fill(WORDS)
    await page.waitForTimeout(READ)
    await expect(box).toBeInViewport({ ratio: 1 })
    const bottom = () => box.evaluate(e => Math.round(e.getBoundingClientRect().bottom))
    const was = await bottom()
    // The board's thread: at its end, it stays there. Chromium sees to that by itself here, Safari does not.
    const thread = page.getByTestId('agent-thread')
    const below = () => thread.evaluate(e => Math.round(e.scrollHeight - e.scrollTop - e.clientHeight))
    if (!view) {
      expect(await thread.evaluate(e => e.scrollHeight - e.clientHeight), 'there is something to scroll').toBeGreaterThan(100)
      await expect.poll(below).toBeLessThanOrEqual(1)
    }
    await page.route('**/api/sessions/**', r => r.fulfill({ status: 503, json: { error } }))
    // First the page's own reading says so, then the press as well.
    await expect(page.getByText(error)).toHaveCount(1, { timeout: 10_000 })
    await expect.poll(bottom).toBe(was)
    await box.press('Enter')
    await expect(page.getByTestId('notice')).toHaveText(`Nothing was saved: ${error}`)
    await expect(page.getByText(error)).toHaveCount(1)
    await expect(box).toHaveValue(WORDS)
    await expect.poll(bottom).toBe(was)
    if (!view) await expect.poll(below).toBeLessThanOrEqual(1)
    await page.unrouteAll()
    await box.fill('')
  }
  await page.context().close()
})

// A new item is under the button, and nobody has read it. So the page asks to read, and not to
// press again: also after a slow answer, and for a key, which has no place of its own.
for (const [how, wait] of [['a click', 600], ['a click', 3000], ['Enter', 600]] as const) {
  test(`${how} just after one that acted, answered in ${wait} ms, is told that the page has changed`, async ({ browser }) => {
    const page = await developerPage(browser)
    const name = `told-${how === 'Enter' ? 'key' : 'click'}-${wait}`
    const slug = area(name)
    await page.goto(url(name))
    await at(page, 'R-1')
    await page.waitForTimeout(READ)
    let writes = 0
    await page.route('**/confirm', async (r) => { writes++; await new Promise(done => setTimeout(done, wait)); await r.continue() })
    if (how === 'Enter') await page.getByTestId('confirm').press('Enter')
    else await page.getByTestId('confirm').click()
    // The next item is there for less than half a second when the second press comes, and that is
    // no double click: more than half a second after the first.
    await page.waitForFunction(() => document.querySelector('[data-detail="R-2"]') && document.querySelector('[data-test="confirm"]:not(:disabled, [data-busy])'), null, { polling: 'raf' })
    if (how === 'Enter') await page.keyboard.press('Enter')
    else {
      await page.mouse.down()
      await page.mouse.up()
    }
    await expect(page.getByTestId('press-note')).not.toContainText(/press[^.]* (again|once more)/i)
    await expect(page.getByTestId('press-note')).toHaveText('That press did nothing, because the page had just changed. Read what it shows now.')
    await at(page, 'R-2')
    expect(writes).toBe(1)
    const now = JSON.parse(agent('session', 'show', slug)) as { requirements: { status: string }[] }
    expect(now.requirements.map(r => r.status).slice(0, 2)).toEqual(['confirmed', 'proposed'])
    await page.context().close()
  })
}
