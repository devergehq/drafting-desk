import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, sayYes, test } from './desk'
import { READ } from './playwright.config'

// A press counts only for what the reader was shown, and what has not changed since (DEV-1711).
// The page reads the desk every few seconds, so an agent's new words can take the place of the
// ones being read. The first press after that confirms nothing and says why; the next one counts.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'changed' })

const NEW = 'New words, not read yet.'
const project = () => `changed-${test.info().project.name}`
const post = { headers: () => ({ origin: desk.url }) }
test.beforeAll(() => {
  // A worker can come through here more than once.
  try { agent('project', 'new', project(), '--title', 'Changed') }
  catch (e) { if (!String(e).includes('exists')) throw e }
})
const file = (name: string, text: string) => {
  const f = join(desk.dir, `${project()}-${name}`)
  writeFileSync(f, text)
  return f
}
function area(name: string): string {
  const slug = JSON.parse(agent('session', 'new', '--title', `Changed ${name}`, '--project', project(), '--area', name, '--source-text', 'An area.')).slug
  const text = (n: number) => `Sentence ${n}.`
  agent('import', '--session', slug, '--file', file(`${name}.json`, JSON.stringify({ requirements: [1, 2, 3].map(n => ({ kind: 'functional', origin: 'ticket', key: `CH:${name}-${n}`, spec_kind: 'fr', spec_text: text(n), text: text(n) })) })))
  return slug
}
interface Item { ref: string, status: string, content_hash: string }
const show = (slug: string) => JSON.parse(agent('session', 'show', slug)) as Record<'requirements' | 'sheets' | 'decisions', Item[]>
const status = (slug: string, ref: string) => { const p = show(slug); return [...p.requirements, ...p.sheets, ...p.decisions].find(i => i.ref === ref)!.status }
const url = (name: string) => `/projects/${project()}/areas/${name}`
const detail = (page: Page, ref: string) => page.locator(`[data-detail="${ref}"]`)
const amend = (slug: string, ref: string) => agent('req', 'amend', '--session', slug, '--text', NEW, '--reason', 'Rewritten.', '--cause', 'spec', ref)
const SOON = { timeout: 15_000 }
const said = (ref: string) => `${ref} was changed while you were looking at it. Read it again, then confirm.`

async function confirmAll(page: Page, slug: string) {
  const items = show(slug).requirements.map(r => ({ ref: r.ref, hash: r.content_hash }))
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: post.headers() })).status()).toBe(200)
}

/** What an agent can change under the reader. `where`: the page, and its Confirm button. */
const KINDS = {
  'a requirement': { ref: 'R-1', view: 'area', add: () => {}, change: (s: string) => amend(s, 'R-1'), now: NEW },
  'a sheet': {
    ref: 'S-1', view: 'area',
    add: (s: string) => agent('sheet', 'add', '--session', s, '--kind', 'workflow', '--title', 'Flow', '--body-file', file(`${s}.md`, 'Old words.'), '--req', 'R-1'),
    change: (s: string) => agent('sheet', 'revise', '--session', s, '--reason', 'It was not right.', 'S-1', '--body-file', file(`${s}.md`, NEW)), now: NEW,
  },
  'a link of a decision': {
    ref: 'D-1', view: 'list',
    add: (s: string) => agent('decision', 'add', '--session', s, '--title', 'Choice', '--chosen', 'This way: Simple', '--rejected', 'That way: Hard :: costs more', '--req', 'R-1'),
    change: (s: string) => agent('link', '--session', s, '--req', 'R-2:a new claim', 'D-1'), now: 'R-2',
  },
} as const

for (const [kind, k] of Object.entries(KINDS)) {
  for (const by of ['the button', 'C'] as const) {
    test(`${kind} that changed in front of the reader: the first press of ${by} confirms nothing, the next one does`, async ({ browser }) => {
      const page = await developerPage(browser)
      const name = `${k.ref}-${by === 'C' ? 'c' : 'b'}`.toLowerCase()
      const slug = area(name)
      k.add(slug)
      if (k.ref !== 'R-1') await confirmAll(page, slug)
      await page.goto(k.view === 'area' ? url(name) : `/sessions/${slug}?view=workbook&section=decisions`)
      await expect(detail(page, k.ref)).toBeVisible()
      await expect(detail(page, k.ref)).not.toContainText(k.now)
      await expect(page.getByTestId('changed-note')).toHaveCount(0)
      const label = k.ref === 'R-1' ? `CH:${name}-1` : k.ref
      const go = page.getByTestId(k.view === 'area' ? 'confirm' : 'detail-confirm')
      const press = async () => {
        await page.waitForTimeout(READ)
        if (by === 'C') await page.keyboard.press('c')
        else await go.click()
      }

      k.change(slug)
      await expect(detail(page, k.ref)).toContainText(k.now, SOON)
      await expect(page.getByTestId('changed-note')).toHaveText(said(label))
      await press()
      await expect(k.view === 'area' ? page.getByRole('status') : page.getByTestId('notice')).toContainText(said(label))
      expect(status(slug, k.ref)).toBe('proposed')
      await expect(page.getByTestId('changed-note')).toHaveCount(0)
      await press()
      await expect.poll(() => status(slug, k.ref)).toBe('confirmed')
      await page.context().close()
    })
  }
}

test('a change that comes between pressing the button and letting go is not confirmed', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('held')
  await page.goto(url('held'))
  await expect(detail(page, 'R-1')).toBeVisible()
  await page.getByTestId('confirm').hover()
  await page.waitForTimeout(READ)
  await page.mouse.down()
  amend(slug, 'R-1')
  await expect(detail(page, 'R-1')).toContainText(NEW, SOON)
  await page.waitForTimeout(READ)
  await page.mouse.up()
  await page.waitForTimeout(500)
  expect(status(slug, 'R-1')).toBe('proposed')
  // That press was no answer to the change either.
  await page.getByTestId('confirm').click()
  await expect(page.getByRole('status')).toContainText(said('CH:held-1'))
  expect(status(slug, 'R-1')).toBe('proposed')
  await page.context().close()
})

test('a change the page has not heard of is refused by the desk, and the reader is told once', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('unheard')
  await page.goto(url('unheard'))
  await expect(detail(page, 'R-1')).toBeVisible()
  // As after the Mac slept: the page has asked nothing for a while.
  let asleep = true
  await page.route(`**/api/sessions/${slug}`, r => asleep ? new Promise(() => {}) : r.fallback())
  amend(slug, 'R-1')
  await page.waitForTimeout(READ)
  // Awake again with the refusal: the page reads the desk at once then.
  await page.route('**/confirm', async (r) => {
    const response = await r.fetch()
    asleep = false
    await r.fulfill({ response })
  })
  const refused = page.waitForResponse(/\/confirm$/)
  await page.getByTestId('confirm').click()
  expect((await refused).status()).toBe(409)
  await expect(detail(page, 'R-1')).toContainText(NEW, SOON)
  await expect(page.getByRole('status')).toContainText('changed since you looked at it')
  expect(status(slug, 'R-1')).toBe('proposed')
  await page.context().close()
})

test('an item that changed while the reader was at another one says so, and C counts once all of the change was on the screen', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('away')
  await page.goto(url('away'))
  await expect(detail(page, 'R-1')).toBeVisible()
  await page.keyboard.press('j')
  await expect(detail(page, 'R-2')).toBeVisible()
  const read = page.waitForResponse(async r => r.url().endsWith(`/api/sessions/${slug}`) && (await r.text()).includes(NEW), SOON)
  amend(slug, 'R-1')
  await read
  await expect(page.getByTestId('changed-note')).toHaveCount(0)
  // It is in another pass now: K goes to it from the first one of this pass.
  await expect(page.locator('[data-item="R-1"]')).toHaveCount(0)
  for (let i = 0; i < 4 && !await detail(page, 'R-1').count(); i++) await page.keyboard.press('j')
  await expect(detail(page, 'R-1')).toContainText(NEW)
  const what = detail(page, 'R-1').getByTestId('what-changed')
  await expect(what.getByTestId('what-why')).toHaveText('Rewritten.')
  await expect(what.locator('del').first()).toContainText('Sentence')
  await expect(page.getByTestId('changed-note')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await page.keyboard.press('c')
  await expect.poll(() => status(slug, 'R-1')).toBe('confirmed')
  await page.context().close()
})

test('a change while the page was hidden waits for the reader', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('hidden')
  await page.goto(url('hidden'))
  await expect(detail(page, 'R-1')).toBeVisible()
  const hide = (hidden: boolean) => page.evaluate((h) => {
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => h })
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => h ? 'hidden' : 'visible' })
    document.dispatchEvent(new Event('visibilitychange'))
  }, hidden)
  await hide(true)
  amend(slug, 'R-1')
  await page.waitForTimeout(9000)
  await hide(false)
  await expect(detail(page, 'R-1')).toContainText(NEW, SOON)
  await page.waitForTimeout(READ)
  await page.keyboard.press('c')
  await expect(page.getByRole('status')).toContainText(said('CH:hidden-1'))
  expect(status(slug, 'R-1')).toBe('proposed')
  await page.context().close()
})

for (const how of ['withdrawn', 'replaced'] as const) {
  for (const heard of [true, false]) {
    test(`a decision that was ${how} on the screen is not confirmed, nor is the new one, ${heard ? 'and the page knows' : 'before the page knows'}`, async ({ browser }) => {
      const page = await developerPage(browser)
      const slug = area(`${how}-${heard ? 'heard' : 'unheard'}`)
      const add = (...more: string[]) => agent('decision', 'add', '--session', slug, '--title', 'Choice', '--chosen', 'This way: Simple', '--rejected', 'That way: Hard :: costs more', '--req', 'R-1', ...more)
      add()
      await confirmAll(page, slug)
      await page.goto(`/sessions/${slug}?view=workbook&section=decisions`)
      await expect(detail(page, 'D-1')).toBeVisible()
      await page.waitForTimeout(READ)
      if (!heard) await page.route(`**/api/sessions/${slug}`, () => new Promise(() => {}))
      if (how === 'replaced') add('--supersedes', 'D-1', '--reason', 'It is better.')
      else agent('withdraw', '--session', slug, '--reason', 'Not needed.', 'D-1')
      if (heard) {
        await expect(page.locator('main, body').first()).toContainText(how === 'replaced' ? /superseded/i : /withdrawn/i, SOON)
        await page.waitForTimeout(READ)
      }
      await page.keyboard.press('c')
      await page.waitForTimeout(1000)
      expect(show(slug).decisions.map(d => d.status)).toEqual(how === 'replaced' ? ['superseded', 'proposed'] : ['withdrawn'])
      await page.context().close()
    })
  }
}

test('"Confirm N as written": one that changed is enough to confirm none, and the list stays open with what changed', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('batch')
  await page.goto(url('batch'))
  await page.getByTestId('open-batch').click()
  const dialog = page.getByTestId('batch')
  await expect(dialog).toContainText('Confirm 3 as written')
  // Behind the dialog R-1 is shown; the one that changes is not.
  amend(slug, 'R-2')
  await expect(page.getByTestId('changed-note').first()).toHaveText(said('CH:batch-2'), SOON)
  await page.waitForTimeout(READ)
  await page.getByTestId('batch-go').click()
  await expect(page.getByTestId('batch-said')).toHaveText(`Not confirmed: ${said('CH:batch-2')} No longer as written, so not in this list: CH:batch-2.`)
  expect(show(slug).requirements.map(r => r.status)).toEqual(['proposed', 'proposed', 'proposed'])
  await expect(dialog.locator('li')).toHaveCount(2)
  await page.waitForTimeout(READ)
  await page.getByTestId('batch-go').click()
  await expect(dialog).toHaveCount(0)
  await expect.poll(() => show(slug).requirements.map(r => r.status)).toEqual(['confirmed', 'proposed', 'confirmed'])
  await page.context().close()
})

test('"Review and confirm": a row that changed is not confirmed, alone or with all, until it was shown', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('review')
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('review-all').first().click()
  const panel = page.getByTestId('review-panel')
  await expect(panel).toContainText('Sentence 1.')
  amend(slug, 'R-1')
  amend(slug, 'R-2')
  await expect(panel.locator('[data-review-item="R-1"]').getByTestId('changed-note')).toHaveText(said('R-1'), SOON)
  await expect(panel).not.toContainText(NEW)
  await page.waitForTimeout(READ)
  await page.getByTestId('confirm-all').click()
  await expect(page.getByTestId('review-refused')).toContainText('2 of these were changed while you were looking at them. Read them again, then confirm.')
  await expect(panel.locator('[data-review-item="R-1"]')).toContainText(NEW)
  await expect(panel.getByTestId('row-changed')).toHaveCount(2)
  expect(show(slug).requirements.map(r => r.status)).toEqual(['proposed', 'proposed', 'proposed'])
  await page.waitForTimeout(READ)
  await panel.locator('[data-review-confirm="R-1"]').click()
  await expect.poll(() => status(slug, 'R-1')).toBe('confirmed')
  await page.context().close()
})

for (const [was, how, name] of [['waiting', 'R-1 amended', 'wa'], ['waiting', 'a link added', 'wl'], ['confirmed', 'R-1 amended', 'ca']] as const) {
  test(`a decision that was ${was}, on the screen, with ${how}: the first press of C confirms nothing`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = area(`rests-${name}`)
    await confirmAll(page, slug)
    agent('decision', 'add', '--session', slug, '--title', 'Choice', '--chosen', 'This way: Simple', '--rejected', 'That way: Hard :: costs more', '--req', 'R-1')
    if (was === 'confirmed') {
      const d = show(slug).decisions[0]!
      expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items: [{ ref: 'D-1', hash: d.content_hash }] }, headers: post.headers() })).status()).toBe(200)
    }
    await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=D-1`)
    await page.getByRole('tab', { name: 'All' }).click()
    await expect(detail(page, 'D-1')).toBeVisible()
    await expect(page.getByTestId('detail-confirm')).toHaveCount(was === 'confirmed' ? 0 : 1)
    // R-1 is confirmed, so its new text counts once the developer agreed to it.
    if (how === 'R-1 amended') { amend(slug, 'R-1'); await sayYes(page, slug, 'R-1') }
    else agent('link', '--session', slug, '--req', 'R-2:a new claim', 'D-1')
    // D-1 names the wording of R-1 that it answers, so then both have changed.
    const text = how === 'R-1 amended' ? '2 of these were changed while you were looking at them. Read them again, then confirm.' : said('D-1')
    await expect(page.getByTestId('detail-confirm')).toContainText('Confirm D-1', SOON)
    await expect(page.getByTestId('changed-note')).toHaveText(text, SOON)
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect(page.getByTestId('notice')).toContainText(text)
    expect(status(slug, 'D-1')).not.toBe('confirmed')
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect.poll(() => status(slug, 'D-1')).toBe('confirmed')
    await page.context().close()
  })
}

test('a confirmed sheet on a page of its own, which has no button until it changes: the first press confirms nothing', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('card')
  await confirmAll(page, slug)
  agent('sheet', 'add', '--session', slug, '--kind', 'workflow', '--title', 'Flow', '--section', 'workflows', '--body-file', file(`${slug}.md`, 'Old words.'), '--req', 'R-1')
  const s = show(slug).sheets[0]!
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items: [{ ref: 'S-1', hash: s.content_hash }] }, headers: post.headers() })).status()).toBe(200)
  await page.goto(`/sessions/${slug}?view=workbook&section=workflows`)
  await expect(page.locator('article[data-ref="S-1"]')).toContainText('Old words.')
  await expect(page.locator('[data-confirm="S-1"]')).toHaveCount(0)
  amend(slug, 'R-1')
  await sayYes(page, slug, 'R-1')
  const go = page.locator('[data-confirm="S-1"]')
  await expect(go).toBeEnabled(SOON)
  await go.click()
  // S-1 names the wording of R-1 that it answers, so both have changed.
  await expect(page.getByTestId('notice')).toContainText('2 of these were changed while you were looking at them. Read them again, then confirm.')
  expect(status(slug, 'S-1')).not.toBe('confirmed')
  await page.waitForTimeout(READ)
  await go.click()
  await expect.poll(() => status(slug, 'S-1')).toBe('confirmed')
  await page.context().close()
})

test('whatever shows an item says so, so that its words are remembered before it has a button', () => {
  const app = resolve(import.meta.dirname, '../app')
  const files = readdirSync(app, { recursive: true, encoding: 'utf8' }).filter(f => f.endsWith('.vue'))
  const count = (re: RegExp) => files.filter(f => re.test(readFileSync(join(app, f), 'utf8'))).map(f => f.split('/').pop()).sort()
  // The panel has its items in rows, and the Close dialog's list is there only with its button.
  // In the list of many edits, each row's question (ItemChange) says it.
  const own = ['CloseSheet.vue', 'EditsList.vue', 'ReviewPanel.vue']
  expect(count(/v-signs:[a-z-]+="\{[^"]*\bitems\b/).filter(f => !own.includes(f!))).toEqual(count(/v-shows="/).filter(f => f !== 'RequirementsTable.vue'))
})

test('a question that changed before "Answer" was opened is not answered at the first press', async ({ browser }) => {
  const page = await developerPage(browser)
  area('row')
  expect((await page.request.post(`/api/projects/${project()}/questions`, { data: { area: 'row', question: 'Lock it?', owner: 'e2e-developer', keys: [] }, headers: post.headers() })).status()).toBe(200)
  await page.goto(`/projects/${project()}/blockers`)
  const row = page.locator('tr[data-question="ROW-Q1"]')
  await expect(row).toContainText('Lock it?')
  agent('question', 'set', '--project', project(), '--question', 'Unlock it?', 'ROW-Q1')
  await expect(row).toContainText('Unlock it?', SOON)
  await page.locator('[data-answer="ROW-Q1"]').click()
  await page.locator('[data-answer-text="ROW-Q1"]').fill('Yes.')
  await expect(page.getByTestId('changed-note')).toHaveText('ROW-Q1 was changed while you were looking at it. Read it again, then answer.')
  await page.waitForTimeout(READ)
  await page.locator('[data-answer-go="ROW-Q1"]').click()
  await expect(page.getByRole('status')).toContainText('Not recorded: ROW-Q1 was changed')
  await page.waitForTimeout(READ)
  await page.locator('[data-answer-go="ROW-Q1"]').click()
  await expect(page.getByRole('status')).toContainText('Answered ROW-Q1')
  await page.context().close()
})

test('a question that changed is not answered with an answer to its old words', async ({ browser }) => {
  const page = await developerPage(browser)
  area('ask')
  const raised = await page.request.post(`/api/projects/${project()}/questions`, { data: { area: 'ask', question: 'Lock it?', owner: 'e2e-developer', keys: [] }, headers: post.headers() })
  expect(raised.status()).toBe(200)
  await page.goto(`/projects/${project()}/blockers`)
  await page.locator('[data-answer="ASK-Q1"]').click()
  await page.locator('[data-answer-text="ASK-Q1"]').fill('Yes.')
  agent('question', 'set', '--project', project(), '--question', 'Unlock it?', 'ASK-Q1')
  await expect(page.getByTestId('changed-note')).toHaveText('ASK-Q1 was changed while you were looking at it. Read it again, then answer.', SOON)
  await page.waitForTimeout(READ)
  await page.locator('[data-answer-go="ASK-Q1"]').click()
  await expect(page.getByRole('status')).toContainText('Not recorded: ASK-Q1 was changed while you were looking at it.')
  await expect(page.locator('[data-answer-text="ASK-Q1"]')).toHaveValue('Yes.')
  await page.waitForTimeout(READ)
  await page.locator('[data-answer-go="ASK-Q1"]').click()
  await expect(page.getByRole('status')).toContainText('Answered ASK-Q1')
  await page.context().close()
})

test('the list of what is unfinished is part of closing: when it grew, the first press closes nothing', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('close')
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('close-open').click()
  const go = page.getByTestId('close-submit')
  await page.getByTestId('close-sheet').getByText('Shipped', { exact: true }).click()
  await expect(go).toContainText('3 unconfirmed')
  agent('req', 'add', '--session', slug, '--kind', 'functional', '--origin', 'agent', '--text', 'One more.')
  const text = 'The list of what is unfinished was changed while you were looking at it. Read it again, then close.'
  await expect(page.getByTestId('changed-note')).toHaveText(text, SOON)
  await page.waitForTimeout(READ)
  await go.click()
  await expect(page.getByTestId('changed-note')).toHaveCount(0)
  expect(JSON.parse(agent('session', 'show', slug)).session.closed).toBeFalsy()
  await page.waitForTimeout(READ)
  await go.click()
  await expect.poll(() => !!JSON.parse(agent('session', 'show', slug)).session.closed).toBe(true)
  await page.context().close()
})

test('closing is refused by the desk when the page has not heard that the list grew', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('close-unheard')
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('close-open').click()
  await page.getByTestId('close-sheet').getByText('Shipped', { exact: true }).click()
  const go = page.getByTestId('close-submit')
  await expect(go).toContainText('3 unconfirmed')
  let asleep = true
  await page.route(`**/api/sessions/${slug}`, r => asleep ? new Promise(() => {}) : r.fallback())
  agent('req', 'add', '--session', slug, '--kind', 'functional', '--origin', 'agent', '--text', 'One more.')
  await page.waitForTimeout(READ)
  // Awake again with the refusal: the page reads the desk at once then.
  await page.route('**/close', async (r) => {
    const response = await r.fetch()
    asleep = false
    await r.fulfill({ response })
  })
  const refused = page.waitForResponse(/\/close$/)
  await go.click()
  expect((await refused).status()).toBe(409)
  await expect(page.getByTestId('close-refused')).toContainText('The list of what is unfinished changed since you looked at it', SOON)
  await expect(go).toContainText('4 unconfirmed', SOON)
  expect(JSON.parse(agent('session', 'show', slug)).session.closed).toBeFalsy()
  await page.waitForTimeout(READ)
  await go.click()
  await expect.poll(() => !!JSON.parse(agent('session', 'show', slug)).session.closed).toBe(true)
  await page.context().close()
})

/** What was sent to the desk for `path`, and how it answered. */
function sentTo(page: Page, path: RegExp) {
  const all: { hash: string, status: number }[] = []
  page.on('response', (r) => { if (r.request().method() === 'POST' && path.test(r.url())) all.push({ hash: r.request().postDataJSON().hash, status: r.status() }) })
  return all
}

test('"Choose": a question that changed in front of the reader takes no answer at the first press', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('choose')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'Way', '--question', 'Which way?', '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
  // No command changes an open question yet, so the desk's answer is changed on its way to the page.
  let changed = false
  await page.route(`**/api/sessions/${slug}/desk`, async (r) => {
    const res = await r.fetch()
    const d = await res.json() as { points: { question: string, content_hash: string }[] }
    if (changed) Object.assign(d.points[0]!, { question: NEW, content_hash: 'another' })
    await r.fulfill({ response: res, json: d })
  })
  await page.route(`**/api/sessions/${slug}/points/*/choose`, r => r.fulfill({ json: { id: 1 } }))
  const sent = sentTo(page, /\/choose$/)
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await page.locator('[data-open-point="Q-1"]').click()
  const card = page.locator('[data-point="Q-1"]')
  await expect(card).toContainText('Which way?')
  await card.locator('input').first().check()
  changed = true
  await expect(card).toContainText(NEW, SOON)
  await page.waitForTimeout(READ)
  await card.getByTestId('choose-confirm').click()
  await expect(page.getByTestId('notice')).toContainText('Q-1 was changed while you were looking at it. Read it again, then choose.')
  expect(sent).toEqual([])
  await page.waitForTimeout(READ)
  await card.getByTestId('choose-confirm').click()
  await expect.poll(() => sent).toEqual([{ hash: 'another', status: 200 }])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
  await page.context().close()
})

test('"That\'s not why": a decision that changed in front of the reader is not sent back at the first press', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('not-why')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'Way', '--question', 'Which way?', '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
  const hash = (JSON.parse(agent('session', 'desk', slug)) as { points: { content_hash: string }[] }).points[0]!.content_hash
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-1/choose`, { data: { option: 'B', hash }, headers: post.headers() })).status()).toBe(200)
  agent('decision', 'add', '--session', slug, '--title', 'Way', '--resolves', 'Q-1', '--chosen', 'B: Careful', '--rejected', 'A: Simple :: loses notes', '--req', 'R-1')
  const sent = sentTo(page, /\/not-why$/)
  await page.goto(`/sessions/${slug}`)
  await page.locator('[data-not-why="D-1"]').click()
  const words = page.getByTestId('trail-writeup')
  await expect(words).not.toContainText('R-2')
  agent('link', '--session', slug, '--req', 'R-2:a new claim', 'D-1')
  await expect(words).toContainText('R-2', SOON)
  await page.waitForTimeout(READ)
  await page.getByTestId('not-why-send').click()
  await expect(page.getByTestId('notice')).toContainText('D-1 was changed while you were looking at it. Read it again, then send.')
  expect(sent).toEqual([])
  await page.waitForTimeout(READ)
  await page.getByTestId('not-why-send').click()
  await expect.poll(() => sent).toEqual([{ hash: show(slug).decisions[0]!.content_hash, status: 200 }])
  await page.context().close()
})
