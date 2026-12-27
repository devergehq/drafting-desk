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
    // The bar needs a few frames after the page has loaded.
    await expect.poll(async () => (bad[width] = await unreachable(page)).length, { timeout: 2000 }).toBe(0).catch(() => {})
    if (!bad[width]!.length) delete bad[width]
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
  await expect.poll(() => page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue('--top') === `${document.querySelector<HTMLElement>('header.top')!.offsetHeight}px`)).toBe(true)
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

/** An area with one open question, and three choices in flight: the agent has written up the first. */
async function flying(page: Page, project: string) {
  agent('project', 'new', project, '--title', 'City Tram Timetable')
  const slug = JSON.parse(agent('session', 'new', '--title', 'Stops', '--source-text', 'x', '--project', project, '--area', 'stops')).slug as string
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  for (const n of [1, 2, 3, 4]) agent('point', 'add', '--session', slug, '--section', 'backend', '--label', `${n}`, '--title', `Roof ${n}`, '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  const { points } = JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, content_hash: string }[] }
  for (const p of points.slice(1)) expect((await page.request.post(`/api/sessions/${slug}/points/${p.ref}/choose`, { data: { option: 'B', hash: p.content_hash }, headers: { origin: desk.url } })).status()).toBe(200)
  agent('decision', 'add', '--session', slug, '--title', 'Steel roofs', '--resolves', 'Q-2', '--chosen', 'B: Steel', '--rejected', 'A: Glass :: breaks', '--req', 'R-1')
  agent('say', '--session', slug, '--section', 'backend', 'The roofs are drawn. The bench comes next.')
  return slug
}
const height = async (page: Page, id: string) => (await page.getByTestId(id).boundingBox())!.height

test('in a low window the choices in flight do not lie over the questions, and the thread keeps its room', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await flying(page, 'low')
  for (const px of [720, 640, 600]) {
    await page.setViewportSize({ width: 1280, height: px })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    await expect(page.locator('[data-trail]')).toHaveCount(3)
    expect(await height(page, 'agent-thread'), `no question open, at ${px} px`).toBeGreaterThanOrEqual(96)
    await page.locator('[data-open-point="Q-1"]').click()
    await page.locator('[data-point="Q-1"] input').first().check()
    // Folded, and opened again: both leave the question free.
    for (const cards of [0, 3]) {
      if (cards) await page.getByTestId('in-flight-fold').click()
      await expect(page.locator('[data-trail]')).toHaveCount(cards)
      const top = (await page.getByTestId('asks').boundingBox())!.y
      const flight = (await page.getByTestId('in-flight').boundingBox())!
      expect(flight.y + flight.height, `at ${px} px, ${cards} cards`).toBeLessThanOrEqual(top)
      expect(await height(page, 'agent-thread'), `at ${px} px, ${cards} cards`).toBeGreaterThanOrEqual(96)
      // Only whether the mouse reaches it: nothing is confirmed.
      await page.locator('[data-signs="choose"]').first().click({ trial: true, timeout: 5000 })
    }
  }
  await page.context().close()
})

for (const mode of ['docked', 'focus'] as const) {
  test(`while a question is open, the choices in flight fold to one line, ${mode}`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = await flying(page, `fold-${mode}`)
    await page.setViewportSize({ width: 1280, height: 720 })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    if (mode === 'focus') await page.getByTestId('focus').click()
    const cards = page.locator('[data-trail]')
    const line = page.getByTestId('in-flight-fold')
    const question = page.getByTestId('agent-panel').locator('[data-open-point="Q-1"]')
    await expect(cards).toHaveCount(3)
    await expect(line).toHaveCount(0)
    const before = await height(page, 'agent-thread')
    await question.click()
    await expect(line).toHaveText('In flight · 3 · 1 waiting on you · show')
    // Out of the page, not only hidden: what is folded away was not shown, and cannot be confirmed.
    await expect(cards).toHaveCount(0)
    expect(await height(page, 'in-flight'), 'one line').toBeLessThan(40)
    if (mode === 'focus') expect(await height(page, 'agent-thread')).toBeGreaterThan(before + 100)
    await line.click()
    await expect(cards).toHaveCount(3)
    await expect(line).toHaveText('In flight · 3 · fold')
    await line.click()
    await expect(cards).toHaveCount(0)
    // With the keyboard as well, which stays on the line.
    await line.focus()
    await page.keyboard.press('Enter')
    await expect(cards).toHaveCount(3)
    await expect(line).toBeFocused()
    await page.keyboard.press('Enter')
    await expect(cards).toHaveCount(0)
    await question.click()
    await expect(cards).toHaveCount(3)
    await expect(line).toHaveCount(0)
    await page.context().close()
  })
}

test('words that were not sent keep the choices in flight open, and a link to a card unfolds them', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await flying(page, 'words')
  await page.setViewportSize({ width: 1280, height: 900 })
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  const cards = page.locator('[data-trail]')
  await page.locator('[data-open-point="Q-1"]').click()
  await expect(cards).toHaveCount(0)
  await page.locator('[data-trail-note="Q-3"]').first().click()
  await expect(page.locator('[data-trail="Q-3"]')).toBeInViewport()
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await page.locator('[data-read="D-1"]').click()
  await page.locator('[data-not-why="D-1"]').click()
  await page.getByTestId('not-why-note').fill('Glass was too dear')
  await page.locator('[data-open-point="Q-1"]').click()
  await expect(page.locator('[data-point="Q-1"]')).toBeVisible()
  await expect(page.getByTestId('not-why-note')).toHaveValue('Glass was too dear')
  await expect(page.getByTestId('in-flight-fold')).toHaveCount(0)
  // Emptied to write something else: the box stays under the cursor.
  await page.getByTestId('not-why-note').fill('')
  await expect(page.getByTestId('in-flight-fold')).toHaveText('In flight · 3 · fold')
  await expect(page.getByTestId('not-why-note')).toBeFocused()
  await page.getByTestId('in-flight-fold').click()
  await expect(cards).toHaveCount(0)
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

/** A page of the workbook that is much longer than the window. */
async function long(page: Page, title: string) {
  const slug = session(title)
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  for (const n of [1, 2, 3, 4, 5, 6]) agent('point', 'add', '--session', slug, '--section', 'backend', '--label', `${n}`, '--title', `Roof ${n}`, '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await expect(page.locator('[data-open-point="Q-6"]')).toBeVisible()
}
const top = async (page: Page, id: string) => Math.round((await page.getByTestId(id).boundingBox())!.y)

test('the panel of the agent stays while the page scrolls, and can be made wider there (DEV-1923)', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 1280, height: 600 })
  await long(page, 'Long page')
  const before = await top(page, 'agent-panel')
  for (const y of [300, 100_000]) {
    await page.evaluate(y => window.scrollTo(0, y), y)
    expect(await page.evaluate(() => window.scrollY), 'the page is long enough').toBeGreaterThanOrEqual(300)
    if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/scrolled-${y}.png` })
    await expect.poll(() => top(page, 'agent-panel'), `scrolled to ${y}`).toBe(before)
    await expect(page.getByTestId('composer')).toBeInViewport({ ratio: 1 })
  }
  // The handle on its left edge, half way down the window, and the label that goes with it.
  const box = (await page.getByTestId('agent-panel').boundingBox())!
  await page.mouse.move(box.x - 7, 300)
  await page.mouse.down()
  await page.mouse.move(box.x - 67, 300, { steps: 4 })
  await expect(page.getByTestId('width-readout')).toBeInViewport({ ratio: 1 })
  if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/wider.png` })
  await page.mouse.up()
  expect((await page.getByTestId('agent-panel').boundingBox())!.width).toBeGreaterThan(box.width + 40)
  await page.context().close()
})

test('in one column the panel of the agent scrolls with the page', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 768, height: 600 })
  await long(page, 'One column')
  const before = await top(page, 'agent-panel')
  await page.evaluate(() => window.scrollTo(0, 300))
  expect(await top(page, 'agent-panel')).toBe(before - 300)
  await page.context().close()
})

test('what was open under a choice in flight is open again after a question (DEV-1924)', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await flying(page, 'open-again')
  await page.setViewportSize({ width: 1280, height: 900 })
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  const cards = page.locator('[data-trail]')
  const question = page.getByTestId('agent-panel').locator('[data-open-point="Q-1"]')
  const writeup = page.getByTestId('trail-writeup')
  const why = page.getByTestId('not-why-note')
  const away = async () => {
    await question.click()
    // Still out of the page meanwhile, and not only hidden.
    await expect(cards).toHaveCount(0)
    await question.click()
    await expect(cards).toHaveCount(3)
  }
  await expect(cards).toHaveCount(3)
  await away()
  await expect(writeup, 'nothing opens by itself').toHaveCount(0)
  await page.locator('[data-read="D-1"]').click()
  await away()
  await expect(writeup).toBeVisible()
  await expect(why).toHaveCount(0)
  // The form of "That's not why", with no words in it.
  await page.locator('[data-not-why="D-1"]').click()
  await away()
  await expect(why).toBeVisible()
  // Closed again, it stays closed. The line does the same as the question.
  await page.locator('[data-not-why="D-1"]').click()
  await question.click()
  await expect(cards).toHaveCount(0)
  await page.getByTestId('in-flight-fold').click()
  await expect(writeup).toBeVisible()
  await expect(why).toHaveCount(0)
  // It goes with the card. The agent asks to withdraw the question, and the developer keeps it: back
  // in flight and written up again, the choice starts closed.
  agent('withdraw', '--session', slug, '--reason', 'Not needed.', 'D-1')
  agent('withdraw', '--session', slug, '--reason', 'Not needed.', 'Q-2')
  await expect(cards).toHaveCount(2, { timeout: 15_000 })
  const q2 = (JSON.parse(agent('session', 'desk', slug)) as { points: { ref: string, withdrawal: { id: number } }[] }).points.find(p => p.ref === 'Q-2')!
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-2/withdrawal/${q2.withdrawal.id}`, { data: { agreed: false, option: 'B' }, headers: { origin: desk.url } })).status()).toBe(200)
  agent('decision', 'add', '--session', slug, '--title', 'Steel roofs again', '--resolves', 'Q-2', '--chosen', 'B: Steel', '--rejected', 'A: Glass :: breaks', '--req', 'R-1')
  await expect(page.locator('[data-read="D-2"]')).toBeVisible({ timeout: 15_000 })
  await expect(writeup).toHaveCount(0)
  await page.context().close()
})

for (const mode of ['docked', 'focus'] as const) {
  test(`a long message fits in a very low window, ${mode} (DEV-1924)`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = await flying(page, `long-message-${mode}`)
    await page.setViewportSize({ width: 1280, height: 720 })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    if (mode === 'focus') await page.getByTestId('focus').click()
    const box = page.getByTestId('composer')
    const nine = Array.from({ length: 9 }, (_, i) => `Line ${i + 1} about the roof`).join('\n')
    await box.fill(nine)
    const cut = () => box.evaluate(e => e.scrollHeight - e.clientHeight)
    expect(await cut(), 'eight of the nine lines in a window that has the room').toBeLessThan(24)
    // At 620 the page's top bar has three rows with any system's letters. At 640 that depends on them.
    for (const [width, high] of [[1280, 600], [1280, 480], [1280, 460], [620, 560]] as const) {
      await page.setViewportSize({ width, height: high })
      const at = `${width}x${high}`
      // In one column the panel stands below the page.
      await page.getByTestId('agent-panel').evaluate(e => e.scrollIntoView({ block: 'end' }))
      if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/${mode}-${at}.png` })
      const fits = async () => ({
        'the line below the box is inside the panel': await page.getByTestId('composer-hint').evaluate(e => e.getBoundingClientRect().bottom <= e.closest('.agent-panel')!.getBoundingClientRect().bottom),
        'the top and the bottom of Send can be clicked': await page.getByTestId('send').evaluate((e) => {
          const r = e.getBoundingClientRect()
          return [r.top + 3, r.bottom - 3].every(y => e.contains(document.elementFromPoint(r.left + r.width / 2, y)))
        }),
        'there is a line to write in': await box.evaluate(e => e.clientHeight >= 28),
        'the conversation keeps its room': await height(page, 'agent-thread') >= 95,
      })
      const all = {
        'the line below the box is inside the panel': true,
        'the top and the bottom of Send can be clicked': true,
        'there is a line to write in': true,
        'the conversation keeps its room': true,
      }
      // The page needs a few frames after the window has its size, and what fits in one of them
      // may not fit in the next: it has to fit and stay so.
      await expect.poll(async () => {
        const first = await fits()
        await page.waitForTimeout(150)
        return [first, await fits()]
      }, { message: at, timeout: 3000 }).toEqual([all, all])
    }
    await expect(box).toHaveValue(nine)
    await page.context().close()
  })
}

/** The browser's own notes about sizes that did not come to rest (DEV-1940). */
const notes = (page: Page) => page.evaluate(() => (window as unknown as { notes: string[] }).notes)
const noteDown = (page: Page) => page.addInitScript(() => {
  const all: string[] = (window as unknown as { notes: string[] }).notes = []
  window.addEventListener('error', e => all.push(e.message))
})
/** What of the panel is not as it should be, at two moments: the page needs a few frames after a change. */
const settled = async (page: Page, wrong: () => Promise<string[]>, at: string) =>
  expect.poll(async () => {
    const first = await wrong()
    await page.waitForTimeout(150)
    return [...first, ...await wrong()]
  }, { message: at, timeout: 3000 }).toEqual([])

for (const mode of ['docked', 'focus'] as const) {
  test(`Send stays in view in the lowest windows, and nothing lies over the header, ${mode} (DEV-1939, DEV-1940)`, async ({ browser }) => {
    const page = await developerPage(browser)
    await noteDown(page)
    const slug = await flying(page, `lowest-${mode}`)
    await page.setViewportSize({ width: 1280, height: 720 })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    if (mode === 'focus') await page.getByTestId('focus').click()
    await expect(page.locator('[data-trail]'), 'a window with room shows the choices').toHaveCount(3)
    const box = page.getByTestId('composer')
    const wrong = () => page.getByTestId('agent-panel').evaluate((panel) => {
      const el = (id: string) => panel.querySelector<HTMLElement>(`[data-test="${id}"]`)
      const out: string[] = []
      const send = el('send')!
      const r = send.getBoundingClientRect()
      if (![r.top + 3, r.bottom - 3].every(y => send.contains(document.elementFromPoint(r.left + r.width / 2, y)))) out.push('Send cannot be clicked')
      if (panel.querySelector('.composer')!.getBoundingClientRect().bottom > panel.getBoundingClientRect().bottom) out.push('the line below the box is cut off')
      const [header, flight, more] = [panel.querySelector('.ah')!, el('in-flight')!, el('in-flight-more')]
      if (more && more.getBoundingClientRect().top < header.getBoundingClientRect().bottom) out.push('"more" lies over the header')
      if (flight.clientHeight < flight.querySelector('.eyebrow')!.getBoundingClientRect().height) out.push('the heading "In flight" is cut off')
      if (el('agent-thread')!.clientHeight < 40) out.push('no two lines of the conversation')
      return out
    })
    const sizes = [[1280, 600], [1280, 460], [1280, 380], [1280, 300], [640, 480], [620, 480]] as const
    const look = async (what: string) => {
      for (const [width, high] of sizes) {
        await page.setViewportSize({ width, height: high })
        await page.getByTestId('agent-panel').evaluate(e => e.scrollIntoView({ block: 'end' }))
        await settled(page, wrong, `${what}, ${width}x${high}`)
        if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/lowest-${mode}-${what}-${width}x${high}.png` })
      }
    }
    await look('nothing typed')
    await page.setViewportSize({ width: 1280, height: 460 })
    // Typed, so that the box grows a row at a time.
    for (let i = 0; i < 9; i++) {
      await box.pressSequentially('A roof ')
      await box.press('Shift+Enter')
    }
    await look('nine lines')
    await page.setViewportSize({ width: 1280, height: 460 })
    await page.route('**/messages', r => r.fulfill({ json: { id: 1, again: true } }), { times: 1 })
    await page.waitForTimeout(600)
    await box.press('Enter')
    await expect(page.getByTestId('ask-again')).toBeVisible()
    await look('asked again')
    await page.setViewportSize({ width: 1280, height: 900 })
    await expect(page.locator('[data-trail]'), 'with room again, the choices are back').toHaveCount(3)
    expect(await notes(page)).toEqual([])
    await page.context().close()
  })
}

test('the folded questions are one row, also with letters that are a little wider (DEV-1940)', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await flying(page, 'one-row')
  await page.setViewportSize({ width: 1280, height: 720 })
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await page.getByTestId('composer').fill('A roof')
  const line = page.getByTestId('asks-folded')
  const before = await line.evaluate(e => e.clientHeight)
  // One row of 11 px letters, with its padding and its line above.
  expect(before).toBeLessThan(30)
  // The letters of a Mac are the narrow ones. Elsewhere they are wider by themselves.
  if (process.platform === 'darwin') {
    await line.evaluate((e) => { e.style.letterSpacing = `${parseFloat(getComputedStyle(e).letterSpacing) + 0.3}px` })
    expect(await line.evaluate(e => e.clientHeight)).toBe(before)
  }
  await page.context().close()
})

test('without room for a card, the choices in flight are one line that opens (DEV-1939)', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await flying(page, 'one-line')
  await page.setViewportSize({ width: 1280, height: 460 })
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  const cards = page.locator('[data-trail]')
  const line = page.getByTestId('in-flight-fold')
  await expect(line).toHaveText('In flight · 3 · 1 waiting on you · show')
  await expect(cards).toHaveCount(0)
  await line.click()
  await expect(cards).toHaveCount(3)
  // The first card is there to read, and stays: the page does not go back to the end by itself.
  const first = () => page.locator('[data-trail]').first().evaluate((e) => {
    const r = e.getBoundingClientRect()
    return [r.top + 4, r.top + 30].every(y => e.contains(document.elementFromPoint(r.left + 20, y))) ? [] : ['the first card is covered']
  })
  await settled(page, first, 'opened')
  if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/opened-1280x460.png` })
  // Words that were not sent keep it open.
  await page.locator('[data-read="D-1"]').click()
  await page.locator('[data-not-why="D-1"]').click()
  await page.getByTestId('not-why-note').fill('Glass was too dear')
  await expect(line).toHaveCount(0)
  await page.setViewportSize({ width: 1280, height: 400 })
  await expect(page.getByTestId('not-why-note')).toHaveValue('Glass was too dear')
  await expect(cards).toHaveCount(3)
  await page.context().close()
})

for (const [mode, high] of [['docked', 480], ['docked', 520], ['docked', 560], ['focus', 480]] as const) {
  test(`a notice above the page leaves the reader's place in the panel, ${mode} at ${high} px`, async ({ browser }) => {
    const page = await developerPage(browser)
    await noteDown(page)
    const slug = await flying(page, `notice-${mode}-${high}`)
    await page.setViewportSize({ width: 1280, height: high })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    if (mode === 'focus') await page.getByTestId('focus').click()
    const [panel, writeup] = [page.getByTestId('agent-panel'), page.getByTestId('trail-writeup')]
    const line = page.getByTestId('in-flight-fold')
    await expect(page.getByTestId('in-flight')).toBeVisible()
    await page.waitForTimeout(400)
    if (!await page.locator('[data-read="D-1"]').count()) await line.click()
    await page.locator('[data-read="D-1"]').click()
    await expect(writeup).toBeVisible()
    await panel.evaluate((e) => { e.scrollTop = 0 })
    await page.waitForTimeout(300)
    const kept = async () => [
      ...await writeup.count() ? [] : ['the write-up is gone'],
      ...await panel.evaluate(e => e.scrollTop) ? ['the panel moved'] : [],
    ]
    await page.route('**/api/**', r => r.abort())
    const lower = panel.evaluate(e => e.clientHeight)
    await expect.poll(() => panel.evaluate(e => e.clientHeight), { timeout: 20_000 }).toBeLessThan(await lower)
    await settled(page, kept, 'with the notice')
    if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/notice-${mode}-${high}.png` })
    await page.unroute('**/api/**')
    await expect.poll(() => panel.evaluate(e => e.clientHeight), { timeout: 20_000 }).toBe(await lower)
    await settled(page, kept, 'and without it again')
    expect(await notes(page)).toEqual([])
    await page.context().close()
  })
}

test('who writes keeps Send in view when a notice comes and goes', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await flying(page, 'notice-writing')
  await page.setViewportSize({ width: 1280, height: 480 })
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await page.getByTestId('composer').fill('A roof\nand a bench\nand a lamp')
  const panel = page.getByTestId('agent-panel')
  const end = async () => await panel.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop) > 1 ? ['not at the end'] : []
  await settled(page, end, 'before')
  const high = await panel.evaluate(e => e.clientHeight)
  await page.route('**/api/**', r => r.abort())
  await expect.poll(() => panel.evaluate(e => e.clientHeight), { timeout: 20_000 }).toBeLessThan(high)
  await settled(page, end, 'with the notice')
  await page.unroute('**/api/**')
  await expect.poll(() => panel.evaluate(e => e.clientHeight), { timeout: 20_000 }).toBe(high)
  await settled(page, end, 'and without it again')
  await page.context().close()
})

for (const high of [500, 520]) {
  test(`the list of choices in flight that the reader opened stays open after a choice on the page, at ${high} px`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = await flying(page, `notice-choice-${high}`)
    await page.setViewportSize({ width: 1280, height: high })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    await page.getByTestId('in-flight-fold').click()
    await expect(page.locator('[data-trail]')).toHaveCount(3)
    await page.waitForTimeout(600)
    await page.locator('main').getByRole('button', { name: 'Choose A' }).first().click()
    await expect(page.getByTestId('notice')).toBeVisible()
    await settled(page, async () => await page.locator('[data-trail]').count() === 4 ? [] : ['the list is folded'], 'after the choice')
    await page.context().close()
  })
}

for (const [mode, low, high] of [['docked', 440, 520], ['docked', 440, 560], ['docked', 480, 600], ['focus', 440, 520]] as const) {
  test(`with a long message in the box, what is being read stays open in a higher window and beside a notice, ${mode} from ${low} to ${high} px`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = await flying(page, `long-${mode}-${low}-${high}`)
    await page.setViewportSize({ width: 1280, height: low })
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    if (mode === 'focus') await page.getByTestId('focus').click()
    await page.getByTestId('composer').fill(Array(9).fill('A roof').join('\n'))
    await page.getByTestId('in-flight-fold').click()
    await page.locator('[data-read="D-1"]').click()
    const [panel, writeup] = [page.getByTestId('agent-panel'), page.getByTestId('trail-writeup')]
    await expect(writeup).toBeVisible()
    const kept = async () => await writeup.count() ? [] : ['the write-up is gone']
    for (const height of [high, low, high]) {
      await page.setViewportSize({ width: 1280, height })
      await page.waitForTimeout(200)
      await settled(page, kept, `at ${height} px`)
    }
    const full = await panel.evaluate(e => e.clientHeight)
    await page.route('**/api/**', r => r.abort())
    await expect.poll(() => panel.evaluate(e => e.clientHeight), { timeout: 20_000 }).toBeLessThan(full)
    await settled(page, kept, 'with the notice')
    await page.unroute('**/api/**')
    await expect.poll(() => panel.evaluate(e => e.clientHeight), { timeout: 20_000 }).toBe(full)
    await settled(page, kept, 'and without it again')
    await page.context().close()
  })
}
