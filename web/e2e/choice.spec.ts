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

  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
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
  decide(slug, 'Wooden roofs', 'Wood', '--supersedes', 'D-2', '--reason', 'It is better.')
  await page.goto(decisions(slug, 'D-3'))
  await expect(why('D-3').getByTestId('other-choice')).toHaveText(UNCLEAR)
  if (process.env.PICS) await page.screenshot({ path: `${process.env.PICS}/7-no-option-named.png` })
  decide(slug, 'Steel roofs again', 'Steel', '--supersedes', 'D-3', '--reason', 'It is better.')
  await page.goto(decisions(slug, 'D-4'))
  await expect(why('D-4')).toContainText(SAME)
  await expect(page.getByTestId('other-choice')).toHaveCount(0)
  await page.context().close()
})

test('one that would replace a confirmed decision says it beside the yes and the no', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'asked')
  await confirm(page, slug, show(slug).decisions)
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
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
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
  await page.goto('/projects/trams/areas/stops')
  await expect(page.getByTestId('confirm')).toContainText('D-2')
  await expect(page.getByTestId('your-call').getByTestId('other-choice')).toHaveText(OTHER)
  await page.context().close()
})

// A press is for the notes that were on the screen, as for the words of the decision.
const picture = (page: Page, name: string) => process.env.PICTURES ? page.screenshot({ path: `${process.env.PICTURES}/${name}.png` }) : null
const statusOf = (slug: string, ref: string) => show(slug).decisions.find(d => d.ref === ref)!.status
/** The page keeps what it has: the desk answers its questions as it did before. */
async function hold(page: Page, slug: string, without = false) {
  const now = await (await page.request.get(`/api/sessions/${slug}`)).json()
  if (without) for (const d of now.decisions) { delete d.other_choice; delete d.noted_hash }
  await page.route(url => url.pathname === `/api/sessions/${slug}`, r => r.request().method() === 'GET' ? r.fulfill({ json: now }) : r.continue())
}

for (const late of [true, false]) {
  test(`a note that was not on the screen stops the yes to a replacement, ${late ? 'also while the page has not heard of it' : 'and the page says that something changed'}`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = await settled(page, `yes ${late}`)
    await confirm(page, slug, show(slug).decisions)
    decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
    await hold(page, slug, true)
    await page.goto(decisions(slug, 'D-2'))
    const d2 = page.locator('[data-detail="D-2"]')
    await expect(d2.getByTestId('change-yes')).toBeVisible()
    await expect(d2.getByTestId('other-choice')).toHaveCount(0)
    await page.waitForTimeout(600)
    if (!late) {
      await page.unrouteAll()
      await expect(d2.getByTestId('other-choice')).toHaveText(OTHER, { timeout: 15_000 })
    }
    await d2.getByTestId('change-yes').click()
    const said = page.getByText(late ? /D-2 changed since you looked at it/ : /D-2 was changed while you were looking at it/).first()
    await expect(said).toBeVisible()
    await picture(page, late ? 'refused' : 'told')
    expect(statusOf(slug, 'D-1')).toBe('confirmed')
    expect(statusOf(slug, 'D-2')).toBe('proposed')

    // With the note on the screen, the yes counts.
    if (late) await page.unrouteAll()
    await expect(d2.getByTestId('other-choice')).toHaveText(OTHER, { timeout: 15_000 })
    await expect(async () => {
      if (statusOf(slug, 'D-2') === 'confirmed') return
      await d2.getByTestId('change-yes').click({ timeout: 1000 })
      await expect.poll(() => statusOf(slug, 'D-2'), { timeout: 1500 }).toBe('confirmed')
    }).toPass({ timeout: 15_000 })
    await page.context().close()
  })
}

test('a page without the note confirms neither the decision nor all at once', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'unnoted')
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
  await hold(page, slug, true)
  await page.goto(decisions(slug, 'D-2'))
  await expect(page.locator('[data-detail="D-2"]')).toBeVisible()
  await page.waitForTimeout(600)
  await page.getByTestId('detail-confirm').click()
  await expect(page.getByTestId('notice')).toContainText('D-2 changed since you looked at it')
  expect(statusOf(slug, 'D-2')).toBe('proposed')

  await page.goto(`/sessions/${slug}?view=board`)
  await page.getByTestId('review-all').click()
  await page.waitForTimeout(600)
  const sent = page.waitForResponse(r => r.url().endsWith('/confirm'))
  await page.getByTestId('confirm-all').click()
  expect((await sent).status()).toBe(409)
  expect(statusOf(slug, 'D-2')).toBe('proposed')

  // With the note, all at once works.
  await page.unrouteAll()
  await page.goto(`/sessions/${slug}?view=board`)
  await page.getByTestId('review-all').click()
  await expect(page.locator('[data-review-item="D-2"]').getByTestId('other-choice')).toHaveText(OTHER)
  await page.waitForTimeout(600)
  await page.getByTestId('confirm-all').click()
  await expect.poll(() => statusOf(slug, 'D-2')).toBe('confirmed')
  await page.context().close()
})

// The note goes with the yes. Nobody changed the decision by that, and the page must not say so.
interface Noted extends Item { noted_hash?: string }
/** The developer agrees to it in another tab, with the note on the screen there. */
async function elsewhere(page: Page, slug: string, ref: string) {
  const d = (show(slug).decisions as Noted[]).find(x => x.ref === ref)!
  const r = await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items: [{ ref, hash: d.noted_hash }] }, headers: { origin: desk.url } })
  expect(r.status()).toBe(200)
  return { noted: d.noted_hash!, confirmed: (await r.json()).confirmed as string[] }
}
const heard = (page: Page, slug: string) => page.waitForResponse(r => new URL(r.url()).pathname === `/api/sessions/${slug}` && r.request().method() === 'GET')

test('once it is confirmed, the first yes to what replaces it counts', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'then replaced')
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
  await page.goto(decisions(slug, 'D-2'))
  await expect(page.locator('[data-detail="D-2"]').getByTestId('other-choice').first()).toHaveText(OTHER)
  await page.waitForTimeout(600)
  await page.getByTestId('detail-confirm').click()
  await expect.poll(() => statusOf(slug, 'D-2')).toBe('confirmed')
  // The same page, and nothing loaded anew.
  decide(slug, 'Steel roofs again', 'B: it lasts', '--supersedes', 'D-2', '--reason', 'It is better.')
  await page.locator('[data-decision-row="D-3"]').click({ timeout: 15_000 })
  const yes = page.locator('[data-detail="D-3"]').getByTestId('change-yes')
  await expect(yes).toBeVisible()
  await page.waitForTimeout(600)
  await yes.click()
  await expect(page.getByText('Confirmed D-3. It replaces D-2.').first()).toBeVisible()
  expect(statusOf(slug, 'D-3')).toBe('confirmed')
  await page.context().close()
})

test('all at once counts when one of them was confirmed in another tab', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'two tabs')
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
  decide(slug, 'Benches', 'Oak')
  await page.goto(`/sessions/${slug}?view=board`)
  await page.getByTestId('review-all').click()
  await expect(page.locator('[data-review-item="D-2"]').getByTestId('other-choice')).toHaveText(OTHER)
  await elsewhere(page, slug, 'D-2')
  // The page has heard of it, twice to be sure that the answer is not an older one.
  await heard(page, slug)
  await heard(page, slug)
  await page.waitForTimeout(600)
  await page.getByTestId('confirm-all').click()
  await expect(page.getByText('All 2 are confirmed. 1 of them already was before this press.').first()).toBeVisible()
  expect(statusOf(slug, 'D-3')).toBe('confirmed')
  await page.context().close()
})

test('a press whose answer was lost says so when it is made again, and records nothing twice', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await settled(page, 'lost')
  decide(slug, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
  decide(slug, 'Benches', 'Oak')
  await page.goto(`/sessions/${slug}?view=board`)
  await page.getByTestId('review-all').click()
  await expect(page.locator('[data-review-item="D-2"]').getByTestId('other-choice')).toHaveText(OTHER)
  await page.route(/\/confirm$/, async (r) => { await r.fetch(); await r.abort() }, { times: 1 })
  await page.waitForTimeout(600)
  await page.getByTestId('confirm-all').click()
  await expect.poll(() => statusOf(slug, 'D-3')).toBe('confirmed')
  await heard(page, slug)
  await page.waitForTimeout(600)
  await page.getByTestId('confirm-all').click()
  await expect(page.getByText('All 2 are confirmed. They already were before this press.').first()).toBeVisible()
  await page.context().close()

  // And straight to the desk.
  const again = await developerPage(browser)
  const other = await settled(again, 'twice')
  decide(other, 'Glass roofs', 'A: it is bright', '--supersedes', 'D-1', '--reason', 'It is better.')
  const { noted, confirmed } = await elsewhere(again, other, 'D-2')
  expect(confirmed).toEqual(['D-2'])
  const r = await again.request.post(`/api/sessions/${other}/confirm`, { data: { items: [{ ref: 'D-2', hash: noted }] }, headers: { origin: desk.url } })
  expect([r.status(), await r.json()]).toEqual([200, { confirmed: [] }])
  await again.context().close()
})
