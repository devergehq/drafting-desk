import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'

// A question that the developer has open in the agent's panel stays open, with the option they
// picked, while the agent works on the same page (DEV-1922) and while they write or switch Focus (DEV-1925).
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'asked' })

interface Point { ref: string, content_hash: string }
const panel = (page: Page) => page.getByTestId('agent-panel')
const row = (page: Page, ref: string) => panel(page).locator(`[data-open-point="${ref}"]`)
const card = (page: Page, ref: string) => panel(page).locator(`[data-point="${ref}"]`)
const option = (page: Page, ref: string, label: string) => card(page, ref).locator(`input[value="${label}"]`)
const ask = (slug: string, title: string) =>
  agent('point', 'add', '--session', slug, '--section', 'backend', '--title', title, '--question', `Which ${title}?`, '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
const settle = (slug: string, ref: string) =>
  agent('decision', 'add', '--session', slug, '--title', `Steel for ${ref}`, '--resolves', ref, '--chosen', 'B: Steel', '--rejected', 'A: Glass :: breaks', '--req', 'R-1')

/** A page with two questions. The developer answered Q-2, and has Q-1 open with B picked. */
async function picking(page: Page, name: string): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Tram stops ${name}`, '--source-text', 'New stops.')).slug as string
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  for (const title of ['roof', 'bench']) ask(slug, title)
  for (let i = 1; i <= 30; i++) agent('say', '--session', slug, '--section', 'backend', `Stop ${i} is drawn.`)
  const { points } = JSON.parse(agent('session', 'desk', slug)) as { points: Point[] }
  const hash = points.find(p => p.ref === 'Q-2')!.content_hash
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-2/choose`, { data: { option: 'B', hash }, headers: { origin: desk.url } })).status()).toBe(200)
  await page.setViewportSize({ width: 1440, height: 1000 })
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await row(page, 'Q-1').click()
  await option(page, 'Q-1', 'B').check()
  return slug
}

test('a write-up for another question leaves the open one, its picked option and the conversation as they are', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await picking(page, 'write-up')
  const line = page.getByTestId('in-flight-fold')
  const thread = page.getByTestId('agent-thread')
  await expect(line).toHaveText('In flight · 1 · show')
  await thread.evaluate((e) => { e.scrollTop = 120 })
  settle(slug, 'Q-2')
  // The line says so once the page has it. It stays folded.
  await expect(line).toHaveText('In flight · 1 · 1 waiting on you · show')
  await expect(option(page, 'Q-1', 'B')).toBeChecked()
  expect(await thread.evaluate(e => e.scrollTop), 'where the reader was').toBe(120)

  ask(slug, 'lamp')
  await expect(row(page, 'Q-3')).toBeVisible()
  await expect(option(page, 'Q-1', 'B')).toBeChecked()

  // And what is confirmed is what was picked.
  await card(page, 'Q-1').getByTestId('choose-confirm').click()
  await expect(card(page, 'Q-1')).toHaveCount(0)
  const { points } = JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, answer: { option: string } | null }[] }
  expect(points.find(p => p.ref === 'Q-1')!.answer?.option).toBe('B')
  await page.context().close()
})

test('another page closes the question', async ({ browser }) => {
  const page = await developerPage(browser)
  await picking(page, 'another-page')
  const go = (name: string) => page.getByTestId('sections').getByText(name, { exact: true }).click()
  await go('Front end')
  await expect(page.getByTestId('tied-to')).toHaveText('Front end')
  await go('Back end')
  await expect(row(page, 'Q-1')).toBeVisible()
  await expect(card(page, 'Q-1')).toHaveCount(0)
  await row(page, 'Q-1').click()
  await expect(option(page, 'Q-1', 'B')).not.toBeChecked()
  await page.context().close()
})

test('the picked option stays while a message is written, and that is the one confirmed', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await picking(page, 'writing')
  await page.getByTestId('composer').fill('Is steel dearer?')
  await expect(card(page, 'Q-1')).toHaveCount(0)
  await page.getByTestId('asks-folded').click()
  await expect(option(page, 'Q-1', 'B')).toBeChecked()
  // The card is new on the screen: a press counts once it has been there for half a second.
  const confirm = card(page, 'Q-1').getByTestId('choose-confirm')
  await expect(confirm).not.toHaveAttribute('aria-disabled', 'true')
  await confirm.click()
  await expect(card(page, 'Q-1')).toHaveCount(0)
  const { points } = JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, answer: { option: string } | null }[] }
  expect(points.find(p => p.ref === 'Q-1')!.answer?.option).toBe('B')
  await page.context().close()
})

test('the picked option stays when Focus is switched on and off, and goes when the question is closed', async ({ browser }) => {
  const page = await developerPage(browser)
  await picking(page, 'focus')
  await page.getByTestId('focus').click()
  await expect(page.getByTestId('rail')).toBeVisible()
  await expect(option(page, 'Q-1', 'B')).toBeChecked()
  await option(page, 'Q-1', 'A').check()
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('asks')).toBeVisible()
  await expect(option(page, 'Q-1', 'A')).toBeChecked()

  await row(page, 'Q-1').click()
  await expect(card(page, 'Q-1')).toHaveCount(0)
  await row(page, 'Q-1').click()
  await expect(option(page, 'Q-1', 'A')).not.toBeChecked()
  await expect(option(page, 'Q-1', 'B')).not.toBeChecked()
  await page.context().close()
})

test('the picked option goes when the question reads differently by the time it is back', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await picking(page, 'reads-differently')
  await page.getByTestId('composer').fill('Is steel dearer?')
  await expect(page.getByTestId('asks-folded')).toBeVisible()
  // No command changes a question today, so the page is told that one did.
  let told = false
  await page.route(`**/api/sessions/${slug}/desk`, async (r) => {
    const response = await r.fetch()
    const body = await response.json() as { points: { ref: string, question: string, content_hash: string }[] }
    for (const p of body.points.filter(p => p.ref === 'Q-1')) Object.assign(p, { question: 'Which wall?', content_hash: 'another' })
    await r.fulfill({ response, json: body })
    told = true
  })
  await expect.poll(() => told, { timeout: 15_000 }).toBe(true)
  await page.getByTestId('asks-folded').click()
  await expect(card(page, 'Q-1')).toContainText('Which wall?')
  await expect(option(page, 'Q-1', 'B')).not.toBeChecked()
  await page.context().close()
})
