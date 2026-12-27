import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'

// Every button in the top bar can be reached with the mouse, however narrow the window (DEV-1701).
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'narrow' })

const WIDTHS = [390, 520, 640, 700, 760, 820, 880, 940, 1000, 1040, 1100, 1160, 1220, 1241, 1280, 1440, 1501]

/** What of the bar the mouse does not reach: covered by something else, or out of the window. */
const unreachable = (page: Page) => page.locator('header.top').evaluate(bar =>
  [...bar.querySelectorAll('a, button')].flatMap((el) => {
    const r = el.getBoundingClientRect()
    const name = el.textContent!.trim().slice(0, 24)
    return [r.left + 3, (r.left + r.right) / 2, r.right - 3].flatMap((x) => {
      const hit = document.elementFromPoint(x, (r.top + r.bottom) / 2)
      return hit && el.contains(hit) ? [] : [`${name} at ${Math.round(x)}`]
    })
  }))

/** Look at a page in every width. Nothing in the bar may lie over something else. */
async function look(page: Page, path: string, there: string, name: string) {
  const bad: Record<string, string[]> = {}
  const errors: string[] = []
  page.on('pageerror', e => errors.push(e.message))
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 600 })
    await page.goto(path)
    await expect(page.getByTestId(there)).toBeVisible()
    const out = await unreachable(page)
    if (out.length) bad[width] = out
    if (process.env.PICTURES) await page.locator('header.top').screenshot({ path: `${process.env.PICTURES}/${name}-${width}.png` })
  }
  expect(bad).toEqual({})
  // The bar changes its rows while the page is open.
  for (const width of [1600, 640, 1600]) {
    await page.setViewportSize({ width, height: 600 })
    await page.waitForTimeout(150)
  }
  expect(errors).toEqual([])
}
const session = (title: string) => JSON.parse(agent('session', 'new', '--title', title, '--ticket', 'TRM-1234', '--source-text', 'New stops.')).slug as string

/** Everything that can stand in the bar. */
async function fill(page: Page, slug: string) {
  agent('session', 'set', '--session', slug, '--pr', 'https://github.com/example/tram-stops/pull/1234')
  agent('session', 'suggest-close', '--session', slug, '--outcome', 'dropped', '--reason', 'Built elsewhere')
  agent('activity', '--session', slug, '--section', 'backend', 'Comparing the roofs of the forty stops on the eastern line')
  expect((await page.request.post(`/api/sessions/${slug}/messages`, { data: { section: 'backend', body: 'Steel, please.' }, headers: { origin: desk.url } })).ok()).toBe(true)
}

test('every button in the bar of a session can be reached', async ({ browser }) => {
  const page = await developerPage(browser)
  await look(page, `/sessions/${session('Tram stops')}`, 'close-open', 'quiet')
  await page.context().close()
})

test('also with a long title, a message on its way, a pull request and a suggestion to close', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Tram stops with a roof and a long name that does not fit into the bar')
  await fill(page, slug)
  await look(page, `/sessions/${slug}`, 'activity-queue', 'busy')
  // What stays in place while the page scrolls starts below the bar, however high it is.
  await page.setViewportSize({ width: 640, height: 600 })
  await expect.poll(() => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--top'))).toBe(`${await page.locator('header.top').evaluate(e => (e as HTMLElement).offsetHeight)}px`)
  // What is cut off can be read in the tooltip.
  await expect(page.getByTestId('suggest-chip')).toHaveAttribute('title', 'Agent suggests closing: Dropped. Built elsewhere')
  // With the mouse, as a person does it.
  await page.getByTestId('view-conversation').click()
  await expect(page).toHaveURL(/view=conversation/)
  await page.getByTestId('close-open').click()
  await expect(page.getByTestId('close-sheet')).toBeVisible()
  await page.context().close()
})

test('and in an area of a project, where the names of both stand in the bar', async ({ browser }) => {
  const page = await developerPage(browser)
  agent('project', 'new', 'trams', '--title', 'City Tram Timetable with every line and every stop')
  const area = JSON.parse(agent('session', 'new', '--title', 'Stops and opening hours', '--source-text', 'x', '--project', 'trams', '--area', 'stops-and-opening-hours')).slug as string
  await look(page, `/sessions/${area}`, 'crumb', 'area')
  await fill(page, area)
  await look(page, `/sessions/${area}`, 'activity-queue', 'busyarea')
  await page.context().close()
})

test('in a low window the choices in flight do not lie over the questions', async ({ browser }) => {
  const page = await developerPage(browser)
  agent('project', 'new', 'low', '--title', 'City Tram Timetable')
  const slug = JSON.parse(agent('session', 'new', '--title', 'Stops', '--source-text', 'x', '--project', 'low', '--area', 'stops')).slug as string
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  for (const n of [1, 2, 3, 4]) agent('point', 'add', '--session', slug, '--section', 'backend', '--label', `${n}`, '--title', `Roof ${n}`, '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  const { points } = JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, content_hash: string }[] }
  for (const p of points.slice(1)) expect((await page.request.post(`/api/sessions/${slug}/points/${p.ref}/choose`, { data: { option: 'B', hash: p.content_hash }, headers: { origin: desk.url } })).status()).toBe(200)
  for (const height of [720, 640, 600]) {
    await page.setViewportSize({ width: 1280, height })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    await page.locator('[data-open-point="Q-1"]').click()
    await page.locator('[data-point="Q-1"] input').first().check()
    const top = (await page.getByTestId('asks').boundingBox())!.y
    const flight = (await page.getByTestId('in-flight').boundingBox())!
    if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/low-${height}.png` })
    expect(flight.y + flight.height, `at ${height} px`).toBeLessThanOrEqual(top)
    // Only whether the mouse reaches it: nothing is confirmed.
    await page.locator('[data-signs="choose"]').first().click({ trial: true, timeout: 5000 })
  }
  await page.context().close()
})

test('in one column the list of sections scrolls away with the page', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 768, height: 600 })
  const slug = session('Sections')
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  for (const n of [1, 2, 3]) agent('point', 'add', '--session', slug, '--section', 'backend', '--label', `${n}`, '--title', `Roof ${n}`, '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  const list = page.getByTestId('sections')
  await expect(list).toBeInViewport()
  // Whole pixels: Safari does not scroll by half of one.
  const end = await list.evaluate(e => Math.ceil(e.getBoundingClientRect().bottom))
  await page.evaluate(y => window.scrollTo(0, y), end)
  expect(await page.evaluate(() => window.scrollY), 'the page is long enough').toBe(end)
  await expect(list).not.toBeInViewport()
  await page.context().close()
})
