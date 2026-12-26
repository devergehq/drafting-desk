import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'

// A decision that replaces another one can choose another option than the developer did (DEV-1822).
// The page says so wherever they confirm it, and never that it was written from their choice.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'choice' })

interface Point { content_hash: string }
interface Item { ref: string, status: string, content_hash: string }
const show = (slug: string) => JSON.parse(agent('session', 'show', slug)) as Record<'requirements' | 'decisions', Item[]>
const decide = (slug: string, title: string, chosen: string, ...more: string[]) =>
  agent('decision', 'add', '--session', slug, '--title', title, '--chosen', chosen, '--rejected', 'C: wood :: it rots', '--req', 'R-1', ...more)
const confirm = async (page: Page, slug: string, items: Item[]) =>
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items: items.map(i => ({ ref: i.ref, hash: i.content_hash })) }, headers: { origin: desk.url } })).status()).toBe(200)

/** The developer chose B on a question, and D-1 settles it with B. */
async function settled(page: Page, name: string, ...area: string[]): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Tram stops ${name}`, '--source-text', 'New stops.', ...area)).slug as string
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The roof', '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  const { content_hash: hash } = (JSON.parse(agent('session', 'desk', slug)) as { points: Point[] }).points[0]!
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-1/choose`, { data: { option: 'B', hash }, headers: { origin: desk.url } })).status()).toBe(200)
  decide(slug, 'Steel roofs', 'B: it lasts', '--resolves', 'Q-1')
  await confirm(page, slug, show(slug).requirements)
  return slug
}
const decisions = (slug: string, ref: string) => `/sessions/${slug}?view=workbook&section=decisions&item=${ref}`
const OTHER = 'You chose B on point 1. This decision chooses A. Confirm it only if you agree with the change.'
const UNCLEAR = 'You chose B on point 1. This decision doesn\'t say which option it chooses. Confirm it only if it says what you meant.'
const SAME = 'The agent wrote this up from your choice of B on point 1. Confirm it if it says what you meant.'

test('a decision that replaces the one for your choice says which option it chooses instead', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'other')
  const why = (ref: string) => page.locator(`[data-detail="${ref}"]`).getByTestId('detail-why')
  await page.goto(decisions(slug, 'D-1'))
  await expect(why('D-1')).toContainText(SAME)
  await expect(page.getByTestId('other-choice')).toHaveCount(0)

  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1')
  await page.goto(decisions(slug, 'D-2'))
  await expect(why('D-2')).toBeVisible()
  if (process.env.SEE) await page.screenshot({ path: process.env.SEE })
  await expect(why('D-2')).not.toContainText('from your choice of B')
  await expect(why('D-2').getByTestId('other-choice')).toHaveText(OTHER)
  if (process.env.PICS) await page.screenshot({ path: `${process.env.PICS}/6-other-option.png` })
  // Neither the list nor the write-up beside it says that it came from the choice.
  await expect(page.locator('[data-group="agent"]')).toContainText('Proposed by the agent')
  await expect(page.locator('[data-decision-row="D-2"]')).not.toContainText('your choice')
  await expect(page.getByTestId('trail-writeup').getByTestId('other-choice')).toHaveText(OTHER)
  await expect(page.getByTestId('trail-writeup')).not.toContainText('written from your choice')
  await page.goto(`/sessions/${slug}?view=board`)
  await page.getByTestId('review-all').click()
  await expect(page.locator('[data-review-item="D-2"]').getByTestId('other-choice')).toHaveText(OTHER)
  await page.getByTestId('review-close').click()

  // Back to the choice, or to no option at all.
  decide(slug, 'Wooden roofs', 'Wood', '--supersedes', 'D-2')
  await page.goto(decisions(slug, 'D-3'))
  await expect(why('D-3').getByTestId('other-choice')).toHaveText(UNCLEAR)
  if (process.env.PICS) await page.screenshot({ path: `${process.env.PICS}/7-no-option-named.png` })
  decide(slug, 'Steel roofs again', 'Steel', '--supersedes', 'D-3')
  await page.goto(decisions(slug, 'D-4'))
  await expect(why('D-4')).toContainText(SAME)
  await expect(page.getByTestId('other-choice')).toHaveCount(0)
  await page.context().close()
})

test('one that would replace a confirmed decision says it beside the yes and the no', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'asked')
  await confirm(page, slug, show(slug).decisions)
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1')
  await page.goto(decisions(slug, 'D-2'))
  const d2 = page.locator('[data-detail="D-2"]')
  await expect(d2.getByTestId('change-yes')).toBeVisible()
  await expect(d2.getByTestId('other-choice')).toHaveText(OTHER)
  if (process.env.PICS) await page.screenshot({ path: `${process.env.PICS}/8-replaces-a-confirmed-one.png` })
  await page.goto(`/sessions/${slug}?view=board`)
  await page.getByTestId('review-all').click()
  await expect(page.locator('[data-review-item="D-2"]').getByTestId('other-choice')).toHaveText(OTHER)
  await page.context().close()
})

test('the page of an area in a project says it, too', async ({ browser }) => {
  const page = await developerPage(browser)
  agent('project', 'new', 'trams', '--title', 'City Tram Timetable')
  const slug = await settled(page, 'area', '--project', 'trams', '--area', 'stops')
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1')
  await page.goto('/projects/trams/areas/stops')
  await expect(page.getByTestId('confirm')).toContainText('D-2')
  await expect(page.getByTestId('your-call').getByTestId('other-choice')).toHaveText(OTHER)
  await page.context().close()
})
