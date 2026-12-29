import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'

// Many edits of confirmed requirements in one list: a tick for each, only once all of it was on
// the screen, and one press for the ticked ones (DEV-1791).
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'many' })

interface Item { ref: string, status: string, content_hash: string, text?: string }
const project = () => `trams-${test.info().project.name}`
test.beforeAll(() => {
  try { agent('project', 'new', project(), '--title', 'City Tram Timetable') }
  catch (e) { if (!String(e).includes('exists')) throw e }
})
const show = (slug: string) => JSON.parse(agent('session', 'show', slug)) as Record<'requirements' | 'sheets' | 'decisions', Item[]>
const item = (slug: string, ref: string) => { const p = show(slug); return [...p.requirements, ...p.sheets, ...p.decisions].find(i => i.ref === ref)! }
const SOON = { timeout: 15_000 }
const amend = (slug: string, n: number, text: string) => agent('req', 'amend', '--session', slug, `R-${n}`, '--text', text, '--reason', 'Rain')

/** An area with this many confirmed requirements, a sheet and a decision on R-1, and an edit
 *  waiting on each of the first `edits`. */
async function area(page: Page, name: string, edits: number, all = edits + 1): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Stops ${name}`, '--project', project(), '--area', name, '--source-text', 'An area.')).slug as string
  const f = join(desk.dir, `${project()}-${name}.json`)
  writeFileSync(f, JSON.stringify({
    requirements: Array.from({ length: all }, (_, i) => ({ kind: 'functional', origin: 'agent', text: `Stop ${i + 1} has a bench.` })),
    decisions: [{ title: 'Oak bench', context: '', chosen: { label: 'oak' }, rejected: [], req: ['R-1'] }],
    sheets: [{ kind: 'workflow', title: 'At the stop', body: 'People sit.', req: ['R-1'] }],
  }))
  agent('import', '--session', slug, '--file', f)
  const p = show(slug)
  const items = [...p.requirements, ...p.sheets, ...p.decisions].map(r => ({ ref: r.ref, hash: r.content_hash }))
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
  for (let i = 1; i <= edits; i++) amend(slug, i, `Stop ${i} has a shelter.`)
  return slug
}

async function open(page: Page, name: string, n: number) {
  await page.goto(`/projects/${project()}/areas/${name}`)
  const button = page.getByTestId('open-edits')
  await expect(button).toHaveText(`Answer the ${n} changes in one list…`)
  await button.click()
  const list = page.getByTestId('edits')
  await expect(list.getByTestId('edits-title')).toHaveText(`Changes to ${n} requirements you confirmed`)
  return {
    list,
    row: (r: string) => list.locator(`[data-edit-row="${r}"]`),
    tick: (r: string) => list.locator(`[data-tick="${r}"]`),
    go: list.getByTestId('edits-go'),
    said: list.getByTestId('edits-said'),
    count: list.getByTestId('edits-count'),
  }
}

test('each edit is shown with its old and new text, ticked by itself, and only the ticked ones are confirmed', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'ticked', 3)
  const { list, row, tick, go, said, count } = await open(page, 'ticked', 3)
  await expect(row('R-1').getByTestId('edit-was')).toHaveText('Stop 1 has a bench.')
  await expect(row('R-1').getByTestId('edit-now')).toHaveText('Stop 1 has a shelter.')
  await expect(row('R-1').getByTestId('edit-now').locator('ins')).toContainText('shelter')
  await expect(row('R-1').getByTestId('edit-why')).toHaveText('Why: Rain')
  await expect(row('R-1').getByTestId('change-affects')).toHaveText('If you agree, S-1 and D-1 need confirming again, because they are linked to R-1.')
  // Nothing is ticked, and there is no other yes in the list.
  await expect(count).toContainText('0 ticked.')
  await expect(list.locator('input:checked')).toHaveCount(0)
  await expect(list.getByTestId('change-yes')).toHaveCount(0)
  await expect(go).toBeDisabled()
  await expect(go).toHaveText('Tick the changes you agree to')

  await tick('R-1').check()
  await expect(go).toHaveText('Confirm the ticked change')
  await tick('R-3').scrollIntoViewIfNeeded()
  await tick('R-3').check()
  await expect(list.getByTestId('edits-affect')).toHaveText('If you confirm these, S-1 and D-1 need confirming again, because they are linked to them.')
  await expect(count).toHaveText('2 ticked. 1 not ticked: it keeps waiting.')
  // C is for the page behind it, and does nothing here.
  await page.waitForTimeout(READ)
  await page.keyboard.press('c')
  await page.waitForTimeout(READ)
  expect(item(slug, 'R-1').text).toBe('Stop 1 has a bench.')
  await go.click()
  await expect(said).toHaveText('Confirmed the changes to R-1 and R-3. 1 change still waits.')
  await expect(list.getByTestId('edits-title')).toHaveText('A change to a requirement you confirmed')
  expect([1, 2, 3].map(n => item(slug, `R-${n}`).text)).toEqual(['Stop 1 has a shelter.', 'Stop 2 has a bench.', 'Stop 3 has a shelter.'])
  expect(['R-1', 'R-2', 'R-3', 'S-1'].map(r => item(slug, r).status)).toEqual(['confirmed', 'confirmed', 'confirmed', 'needs_reconfirm'])

  // The last one: the list closes, and the page says it.
  await tick('R-2').check()
  await page.waitForTimeout(READ)
  await go.click()
  await expect(list).toHaveCount(0)
  await expect(page.getByTestId('your-call').locator('.status')).toHaveText('Confirmed the change to R-2.')
  await page.context().close()
})

test('an edit that was not on the screen cannot be ticked, nor one of which a part was not', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'unseen', 12)
  // Several screens long.
  amend(slug, 12, Array.from({ length: 160 }, (_, i) => `Line ${i + 1} of the rule about shelters.`).join('\n'))
  const { list, row, tick, count } = await open(page, 'unseen', 12)
  await expect(tick('R-1')).toBeEnabled()
  await expect(tick('R-11')).toBeDisabled()
  await expect(row('R-11')).toContainText('You can tick this once all of it has been on the screen.')
  await expect(count).toHaveText(/ \d+ not shown yet\.$/)
  // Its start, then straight to its end: the middle was not there.
  await row('R-12').evaluate(e => e.scrollIntoView({ block: 'start' }))
  await page.waitForTimeout(READ + 200)
  await row('R-12').getByTestId('change-edit').evaluate(e => e.scrollIntoView({ block: 'end' }))
  await page.waitForTimeout(READ + 200)
  await expect(tick('R-12')).toBeDisabled()
  // All of it, screen by screen.
  await row('R-12').evaluate(e => e.scrollIntoView({ block: 'start' }))
  for (let i = 0; i < 20 && !(await tick('R-12').isEnabled()); i++) {
    await page.waitForTimeout(READ + 100)
    await list.getByTestId('edits-rows').evaluate(e => e.scrollBy(0, e.clientHeight - 60))
  }
  await expect(tick('R-12')).toBeEnabled()
  await page.context().close()
})

test('an edit that the agent changes loses its tick, and has to be shown again', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'moved', 12)
  const { list, row, tick, go, count } = await open(page, 'moved', 12)
  await tick('R-1').check()
  await tick('R-2').check()
  // Out of sight, so that the new words are not shown at once.
  await list.getByTestId('edits-rows').evaluate(e => e.scrollTo(0, e.scrollHeight))
  amend(slug, 1, 'Stop 1 has a roof.')
  await expect(row('R-1').getByTestId('edit-now')).toHaveText('Stop 1 has a roof.', SOON)
  await expect(tick('R-1')).not.toBeChecked()
  await expect(tick('R-1')).toBeDisabled()
  await expect(tick('R-2')).toBeChecked()
  await expect(count).toContainText('1 ticked.')
  await expect(row('R-1').getByTestId('changed-note')).toHaveText('The agent changed this edit while you were looking at it. Read it again, then tick it.')
  await row('R-1').evaluate(e => e.scrollIntoView({ block: 'start' }))
  await tick('R-1').check()
  await expect(row('R-1').getByTestId('changed-note')).toHaveCount(0)
  // One that arrives meanwhile joins at the end.
  amend(slug, 13, 'Stop 13 has a roof.')
  await expect(list.getByTestId('edits-title')).toHaveText('Changes to 13 requirements you confirmed', SOON)
  await expect(list.locator('[data-edit-row]').last()).toHaveAttribute('data-edit-row', 'R-13')
  await expect(go).toHaveText('Confirm the 2 ticked changes')
  await page.waitForTimeout(READ)
  await go.click()
  await expect(list.getByTestId('edits-said')).toHaveText('Confirmed the changes to R-1 and R-2. 11 changes still wait.')
  expect(item(slug, 'R-1').text).toBe('Stop 1 has a roof.')
  await page.context().close()
})

test('a press before the page heard of the change confirms none of them, and names the edit', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'late', 2)
  const { row, tick, go, said } = await open(page, 'late', 2)
  await tick('R-1').check()
  await tick('R-2').check()
  await page.waitForTimeout(READ)
  // The page asks again every few seconds: it hears nothing before the press.
  let quiet = true
  await page.route(`**/api/sessions/${slug}`, r => quiet ? r.abort() : r.continue())
  page.on('request', (r) => { if (r.method() === 'POST') quiet = false })
  amend(slug, 2, 'Stop 2 has a roof.')
  await go.click()
  await expect(said).toHaveText('Nothing was saved: the agent changed the edit of R-2. Read it again, then tick it.')
  await expect(tick('R-1')).toBeChecked()
  await expect(tick('R-2')).not.toBeChecked()
  await expect(row('R-2').getByTestId('edit-now')).toHaveText('Stop 2 has a roof.')
  expect([1, 2].map(n => item(slug, `R-${n}`).text)).toEqual(['Stop 1 has a bench.', 'Stop 2 has a bench.'])
  await page.context().close()
})

test('a no in the list is for that edit alone, and other questions are named', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'no', 3, 5)
  agent('withdraw', '--session', slug, 'R-5', '--reason', 'Not needed')
  agent('link', '--session', slug, 'S-1', '--req', 'R-4')
  const { list, row, tick, count } = await open(page, 'no', 3)
  await expect(list.getByTestId('edits-others')).toHaveText('Not in this list, answer each by itself: the withdrawal of R-5, the change to S-1.')
  await tick('R-1').check()
  await row('R-3').getByTestId('change-note').fill('Benches stay.')
  await page.waitForTimeout(READ)
  await row('R-3').getByTestId('change-no').click()
  await expect(row('R-3')).toHaveCount(0)
  await expect(tick('R-1')).toBeChecked()
  await expect(count).toContainText('1 ticked.')
  expect(item(slug, 'R-3')).toMatchObject({ status: 'confirmed', text: 'Stop 3 has a bench.' })
  const inbox = JSON.parse(agent('inbox', '--session', slug)) as { messages: { body: string }[] }
  expect(inbox.messages.map(m => m.body)).toEqual(['Keep R-3 as it is. Your edit is not used. Benches stay.'])
  // Closing it saves nothing and forgets the ticks.
  await page.keyboard.press('Escape')
  await expect(list).toHaveCount(0)
  expect(item(slug, 'R-1').text).toBe('Stop 1 has a bench.')
  // The page behind it stayed where it was.
  await expect(page.getByTestId('your-call').getByTestId('change')).toHaveAttribute('data-change', 'R-1')
  await page.getByTestId('open-edits').click()
  await expect(tick('R-1')).toBeEnabled()
  await expect(tick('R-1')).not.toBeChecked()
  await page.context().close()
})

test('when the desk does not save them, the list says so, or the page if the list was closed', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'silent', 2)
  const { list, tick, go, said } = await open(page, 'silent', 2)
  await tick('R-1').check()
  await tick('R-2').check()
  const to = `**/api/sessions/${slug}/changes`
  const full = { status: 500, contentType: 'application/json', body: JSON.stringify({ error: 'The disk is full.' }) }
  await page.route(to, r => r.fulfill(full))
  await page.waitForTimeout(READ)
  await go.click()
  await expect(said).toHaveText('Nothing was saved: The disk is full.')
  await page.unroute(to)
  await page.route(to, r => r.abort())
  await page.waitForTimeout(READ)
  await go.click()
  await expect(said).toHaveText(/^Your answer on R-1 and R-2: The desk did not answer.*It may or may not be saved: check before you press again\.$/)
  await expect(tick('R-1')).toBeChecked()
  // Closed before the answer is there. The one before it may have been recorded all the same.
  await page.unroute(to)
  let fail = () => {}
  const wait = new Promise<void>((r) => { fail = r })
  await page.route(to, async (r) => { await wait; await r.fulfill(full) })
  await page.waitForTimeout(READ)
  await go.click()
  await page.keyboard.press('Escape')
  await expect(list).toHaveCount(0)
  fail()
  await expect(page.getByTestId('your-call').locator('.status')).toHaveText(/^Your answer on R-1 and R-2: The desk did not answer.*It may or may not be saved: check before you press again\. The disk is full\.$/)
  await page.context().close()
})

test('one edit alone is not offered as a list', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'single', 1)
  await page.goto(`/projects/${project()}/areas/single`)
  await expect(page.getByTestId('your-call').getByTestId('change-yes')).toBeVisible()
  await expect(page.getByTestId('open-edits')).toHaveCount(0)
  amend(slug, 2, 'Stop 2 has a roof.')
  await expect(page.getByTestId('open-edits')).toHaveText('Answer the 2 changes in one list…', SOON)
  await page.context().close()
})

test('after the last edits of an area the page still says what became of them', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await area(page, 'last', 2, 4)
  // Nothing linked to R-1, so nothing else waits afterwards.
  amend(slug, 3, 'Stop 3 has a roof.')
  agent('req', 'amend', '--session', slug, 'R-1', '--text', 'Stop 1 has a bench.', '--reason', 'As it was')
  const { list, tick, go } = await open(page, 'last', 2)
  await tick('R-2').check()
  await tick('R-3').check()
  await page.waitForTimeout(READ)
  await go.click()
  await expect(list).toHaveCount(0)
  await expect(page.getByText('Nothing in last waits on you.')).toBeVisible()
  await expect(page.locator('.status')).toHaveText('Confirmed the changes to R-2 and R-3.')

  // Saved, but the answer is lost on its way back.
  amend(slug, 2, 'Stop 2 has a lamp.')
  amend(slug, 3, 'Stop 3 has a lamp.')
  await page.getByTestId('open-edits').click(SOON)
  await tick('R-2').check()
  await tick('R-3').check()
  await page.route(`**/api/sessions/${slug}/changes`, async (r) => { await r.fetch(); await r.abort() })
  await page.waitForTimeout(READ)
  await go.click()
  await expect(list).toHaveCount(0)
  await expect(page.locator('.status')).toHaveText(/^Your answer on R-2 and R-3: The desk did not answer.*It may or may not be saved: check before you press again\.$/)
  expect([2, 3].map(n => item(slug, `R-${n}`).text)).toEqual(['Stop 2 has a lamp.', 'Stop 3 has a lamp.'])

  // A single answer, too.
  amend(slug, 4, 'Stop 4 has a clock.')
  await page.unroute(`**/api/sessions/${slug}/changes`)
  await expect(page.getByTestId('your-call').getByTestId('change-yes')).toBeVisible(SOON)
  await page.waitForTimeout(READ)
  await page.getByTestId('change-yes').click()
  await expect(page.locator('.status')).toHaveText('Confirmed the change to R-4.')
  await page.context().close()
})
