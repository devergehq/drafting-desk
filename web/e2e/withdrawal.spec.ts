import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'

// The agent asks to withdraw a question that the developer has answered (DEV-1821): it stays, with
// its answer, until they say yes on the desk.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'withdrawal' })

const SOON = { timeout: 15_000 }
interface Q { state: string, content_hash: string, withdrawal: { id: number } | null, withdrawn_reason: string | null, answer: { option: string } | null }
const q1 = (slug: string) => (JSON.parse(agent('session', 'desk', slug)) as { points: Q[] }).points[0]!
const ask = (slug: string, reason: string) => agent('withdraw', '--session', slug, 'Q-1', '--reason', reason)
const choose = async (page: Page, slug: string, option: string) =>
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-1/choose`, { data: { option, hash: q1(slug).content_hash }, headers: { origin: desk.url } })).status()).toBe(200)

/** A question that the developer has answered with B, which the agent has read. */
async function answered(page: Page, name: string): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Tram stops ${name}`, '--source-text', 'New stops.')).slug as string
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The roof', '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  await choose(page, slug, 'B')
  agent('inbox', '--session', slug)
  return slug
}
const talk = (slug: string) => `/sessions/${slug}?view=conversation&point=Q-1`
const thread = (page: Page) => page.locator('[data-thread="Q-1"]')

test('an answered question stays until the developer agrees to withdraw it', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await answered(page, 'yes')
  await page.goto(talk(slug))
  await expect(thread(page).getByTestId('trail-note')).toBeVisible()
  ask(slug, 'Folded into **Q-2**')
  const note = thread(page).getByTestId('withdraw')
  await expect(note.getByTestId('withdraw-text')).toHaveText('The agent asks to withdraw this question: Folded into Q-2', SOON)
  await expect(note.getByTestId('withdraw-stays')).toHaveText('Your answer B stays until you agree.')
  // On a line of its own, whatever the reason ends with.
  const [reason, stays] = [await note.getByTestId('withdraw-text').boundingBox(), await note.getByTestId('withdraw-stays').boundingBox()]
  expect(stays!.y).toBeGreaterThanOrEqual(reason!.y + reason!.height)
  await expect(note).toContainText('Why keep Q-1? The agent reads this. (optional)')
  // Nobody is writing it up while this waits, and it counts as waiting for the developer.
  await expect(thread(page).getByTestId('trail-note')).toHaveCount(0)
  await expect(thread(page).getByTestId('answered')).toHaveText('You chose B.')
  const [yes, no] = [note.getByTestId('withdraw-yes'), note.getByTestId('withdraw-no')]
  await expect(yes).toHaveText('Withdraw Q-1')
  await expect(no).toHaveText('Keep Q-1')
  await page.waitForTimeout(READ)
  for (const b of [yes, no]) await expect(b).not.toHaveAttribute('aria-disabled', 'true')
  const look = (b: typeof yes) => b.evaluate((e) => { const s = getComputedStyle(e); return [s.color, s.backgroundColor, s.borderColor, s.fontWeight, s.fontSize, s.opacity] })
  expect(await look(yes)).toEqual(await look(no))
  await yes.click()
  await expect(page.getByTestId('notice')).toContainText('Q-1 is withdrawn. The agent is told.')
  expect(q1(slug)).toMatchObject({ state: 'withdrawn', withdrawn_reason: 'Folded into **Q-2**' })
  expect(agent('inbox', '--session', slug)).toContain('Q-1 is withdrawn.')
  await page.context().close()
})

test('a no keeps the question with its answer, and the reason reaches the agent once', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await answered(page, 'no')
  ask(slug, 'Out of scope')
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  const note = page.locator('[data-option-table="Q-1"]').getByTestId('withdraw')
  await note.getByTestId('withdraw-note').fill('The stops need it.')
  await page.waitForTimeout(READ)
  await note.getByTestId('withdraw-no').click()
  await expect(page.getByTestId('notice')).toContainText('Q-1 stays, with your answer B. The agent is told.')
  await expect(note).toHaveCount(0)
  expect(q1(slug)).toMatchObject({ state: 'answered', withdrawal: null, answer: { option: 'B' } })
  expect(agent('inbox', '--session', slug)).toContain('Keep Q-1. My answer is still B. The stops need it.')
  // Asked again it is a new question: one press answers it, and the words sent before are gone.
  ask(slug, 'Out of scope')
  await expect(note).toBeVisible(SOON)
  await expect(note.getByTestId('withdraw-note')).toHaveValue('')
  await expect(note.getByTestId('changed-note')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await note.getByTestId('withdraw-no').click()
  await expect.poll(() => q1(slug).withdrawal).toBeNull()
  await page.context().close()
})

test('the request counts as waiting for the developer, and its card in the panel answers it', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await answered(page, 'counts')
  await page.goto(`/sessions/${slug}`)
  await expect(page.getByTestId('chips')).not.toContainText('open point')
  ask(slug, 'Out of scope')
  await expect(page.getByTestId('chips')).toContainText('1 open point to answer', SOON)
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await page.locator('[data-open-point="Q-1"]').click()
  const card = page.locator('[data-point="Q-1"]')
  await expect(card).toContainText('Waiting for you')
  await page.waitForTimeout(READ)
  await card.getByTestId('withdraw-yes').click()
  await expect.poll(() => q1(slug).state).toBe('withdrawn')
  await page.context().close()
})

test('a reason or an answer that changed while the reader looked: the press does nothing and says so', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await answered(page, 'changed')
  ask(slug, 'Out of scope')
  await page.goto(talk(slug))
  const note = thread(page).getByTestId('withdraw')
  await expect(note).toBeVisible()
  await page.waitForTimeout(READ)
  const refused = async () => {
    await expect(note.getByTestId('changed-note')).toContainText('The request to withdraw Q-1 was changed', SOON)
    await page.waitForTimeout(READ)
    await note.getByTestId('withdraw-yes').click()
    await expect(page.getByTestId('notice')).toContainText('was changed')
    expect(q1(slug).state).toBe('answered')
  }
  ask(slug, 'Folded into Q-2')
  await refused()
  await choose(page, slug, 'A')
  await expect(note.getByTestId('withdraw-stays')).toHaveText('Your answer A stays until you agree.', SOON)
  await refused()
  await page.waitForTimeout(READ)
  await note.getByTestId('withdraw-yes').click()
  await expect.poll(() => q1(slug).state).toBe('withdrawn')
  await page.context().close()
})

test('somebody who is not signed in sees the request without its buttons', async ({ browser }) => {
  const mine = await developerPage(browser)
  const slug = await answered(mine, 'visitor')
  await mine.context().close()
  ask(slug, 'Out of scope')
  const page = await (await browser.newContext()).newPage()
  await page.goto(`${desk.url}${talk(slug)}`)
  await expect(thread(page).getByTestId('withdraw-text')).toBeVisible()
  await expect(thread(page).getByTestId('withdraw-yes')).toHaveCount(0)
  await page.context().close()
})
