import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'

// A closed area asks nothing any more, and says what was left open in it (DEV-1845).
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'closed' })

const json = (...args: string[]) => JSON.parse(agent(...args))
const post = async (page: Page, path: string, data: object) => {
  const r = await page.request.post(path, { data, headers: { origin: desk.url } })
  expect(r.status(), await r.text()).toBe(200)
}
const picture = (page: Page, name: string) => process.env.PICTURES ? page.screenshot({ path: `${process.env.PICTURES}/${name}.png` }) : null

/** Two areas. In `stops` all is confirmed but one question, and it is closed. In `timetables` a requirement waits. */
async function project(page: Page, slug: string, title: string, held: string[] = []) {
  agent('project', 'new', slug, '--title', title, '--spec', 'Sample spec', '--scope', 'The sample only.')
  const area = (name: string, title: string, ...more: string[]) => json('session', 'new', '--title', title, '--project', slug, '--area', name, '--source-text', 'x', ...more).slug as string
  const [stops, timetables] = [area('stops', 'Stops and opening hours', ...held), area('timetables', 'Timetables and seasons')]
  agent('req', 'add', '--session', stops, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof.')
  agent('req', 'add', '--session', timetables, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every line has one table.')
  agent('point', 'add', '--session', stops, '--section', 'backend', '--label', '1', '--title', 'Roof', '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  const hash = (await (await page.request.get(`/api/sessions/${stops}`)).json()).requirements[0].content_hash
  await post(page, `/api/sessions/${stops}/confirm`, { items: [{ ref: 'R-1', hash }] })
  await post(page, `/api/sessions/${stops}/close`, { outcome: 'shipped', note: '' })
  return { stops, timetables }
}

const LEFT = '1 left open at close'

test('a closed area leaves the list and says what was left open, on every page of the project', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 1280, height: 800 })
  const { stops } = await project(page, 'closed-trams', 'City Tram Timetable')

  await page.goto('/projects/closed-trams/registers')
  const inbox = page.getByTestId('project-inbox')
  await expect(inbox).toBeVisible()
  await picture(page, 'registers')
  await expect.soft(inbox).toContainText('1 needs you')
  await expect.soft(inbox.locator('[data-inbox]')).toHaveCount(1)
  await expect.soft(inbox.locator('[data-inbox="timetables/R-1"]')).toBeVisible()
  const tile = page.locator('[data-area="stops"]')
  await expect.soft(tile.getByTestId('left-open')).toHaveText(LEFT)
  // No "0 open points" beside it.
  await expect.soft(tile).not.toContainText('open point')
  await expect.soft(page.locator('[data-area="timetables"]').getByTestId('left-open')).toHaveCount(0)

  await page.goto('/projects/closed-trams')
  const row = page.getByTestId('area-map').locator('[data-area="stops"]')
  await expect(row).toBeVisible()
  await picture(page, 'project')
  await expect.soft(row.getByTestId('left-open')).toHaveText(LEFT)
  await expect.soft(row, 'not as if it were finished').not.toContainText('confirmed')
  await expect.soft(page.getByTestId('next-action')).toContainText('Review Timetables and seasons')
  const plan = page.getByTestId('plan')
  await expect.soft(plan).toContainText(`1 of 2 items to confirm${LEFT}`)

  await page.goto('/projects/closed-trams/areas/stops')
  await expect(page.getByTestId('area-strip')).toBeVisible()
  await picture(page, 'review')
  await expect.soft(page.getByTestId('review-count')).toContainText(LEFT)
  await expect.soft(page.getByTestId('review-count')).not.toContainText('wait on you')
  await expect.soft(page.getByTestId('area-strip').getByRole('link', { name: 'stops' })).not.toContainText('✓')

  await page.goto('/')
  const line = page.locator('[data-project="closed-trams"]').getByTestId('project-line')
  await expect(line).toBeVisible()
  await picture(page, 'home')
  await expect.soft(line).toContainText(`1 needs you · ${LEFT}`)

  await page.goto('/?tab=closed')
  await expect(page.locator(`[data-slug="${stops}"]`)).toBeVisible()
  await picture(page, 'home-closed')
  await expect.soft(page.locator(`[data-slug="${stops}"]`).getByTestId('left-open')).toHaveText(LEFT)

  // Open again, its question is back in the list.
  await post(page, `/api/sessions/${stops}/reopen`, {})
  await page.goto('/projects/closed-trams/registers')
  await expect(inbox.locator('[data-inbox="stops/Q-1"]')).toBeVisible()
  await expect(inbox).toContainText('2 need you')
  await expect(page.getByTestId('left-open')).toHaveCount(0)
  await page.context().close()
})

test('nothing can be confirmed in the review of a closed area', async ({ browser }) => {
  const page = await developerPage(browser)
  await project(page, 'closed-review', 'Second Tram Timetable')
  const slug = json('session', 'new', '--title', 'Depots', '--project', 'closed-review', '--area', 'depots', '--source-text', 'x').slug as string
  // One that waits, and two confirmed ones that the agent asks to change.
  for (const text of ['Every tram has a depot.', 'A depot has a wash.', 'A depot has a gate.']) agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', text)
  const all = (await (await page.request.get(`/api/sessions/${slug}`)).json()).requirements as { ref: string, content_hash: string }[]
  await post(page, `/api/sessions/${slug}/confirm`, { items: all.slice(1).map(r => ({ ref: r.ref, hash: r.content_hash })) })
  for (const ref of ['R-2', 'R-3']) agent('req', 'amend', '--session', slug, ref, '--text', 'A depot has two.', '--reason', 'Ruled')
  const path = '/projects/closed-review/areas/depots'
  await page.goto(path)
  await expect(page.getByTestId('confirm')).toBeVisible()
  await expect(page.getByTestId('open-edits')).toBeVisible()
  // Closed while the page is open: it asks no more, without a reload.
  await post(page, `/api/sessions/${slug}/close`, { outcome: 'dropped', note: '' })
  await expect(page.getByTestId('confirm')).toHaveCount(0, { timeout: 15_000 })
  await expect(page.getByTestId('open-edits')).toHaveCount(0)
  await expect(page.getByTestId('review-count')).toContainText('3 left open at close')
  // Also after a reload, the item is there again as soon as the area is open.
  await page.reload()
  await expect(page.getByTestId('review-count')).toContainText('3 left open at close')
  await post(page, `/api/sessions/${slug}/reopen`, {})
  await expect(page.getByTestId('confirm')).toBeVisible({ timeout: 15_000 })
  await expect(page.getByTestId('review-count')).toContainText('3 wait on you')
  await page.context().close()
})

for (const which of ['batch', 'edits'] as const) {
  test(`a list that is open when the area is closed goes away, and the page says why: ${which}`, async ({ browser }) => {
    const page = await developerPage(browser)
    const name = `closed-${which}`
    agent('project', 'new', name, '--title', 'Third Tram Timetable', '--spec', 'Sample spec', '--scope', 'The sample only.')
    const slug = json('session', 'new', '--title', 'Depots', '--project', name, '--area', 'depots', '--source-text', 'x').slug as string
    for (const n of [1, 2]) agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', `Depot ${n} has a wash.`, ...(which === 'batch' ? ['--key', `TRM:FR-D0${n}`, '--spec-kind', 'fr'] : []))
    if (which === 'edits') {
      const all = (await (await page.request.get(`/api/sessions/${slug}`)).json()).requirements as { ref: string, content_hash: string }[]
      await post(page, `/api/sessions/${slug}/confirm`, { items: all.map(r => ({ ref: r.ref, hash: r.content_hash })) })
      for (const { ref } of all) agent('req', 'amend', '--session', slug, ref, '--text', 'A depot has two.', '--reason', 'Ruled')
    }
    await page.goto(`/projects/${name}/areas/depots`)
    await page.getByTestId(`open-${which}`).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    await post(page, `/api/sessions/${slug}/close`, { outcome: 'dropped', note: '' })
    await expect(page.getByRole('dialog')).toHaveCount(0, { timeout: 15_000 })
    const why = page.getByRole('status').filter({ hasText: 'This area was closed, so nothing here can be confirmed.' })
    await expect(why).toBeVisible()
    await post(page, `/api/sessions/${slug}/reopen`, {})
    await expect(page.getByTestId(`open-${which}`)).toBeVisible({ timeout: 15_000 })
    await expect(why).toHaveCount(0)
    await page.context().close()
  })
}

test('what is left to confirm leaves out a closed area', async ({ browser }) => {
  const page = await developerPage(browser)
  agent('project', 'new', 'closed-plan', '--title', 'Fourth Tram Timetable', '--spec', 'Sample spec', '--scope', 'The sample only.')
  const [shut] = ['stops', 'depots'].map((name) => {
    const slug = json('session', 'new', '--title', name, '--project', 'closed-plan', '--area', name, '--source-text', 'x').slug as string
    agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', `About the ${name}.`)
    return slug
  })
  await post(page, `/api/sessions/${shut}/close`, { outcome: 'dropped', note: '' })
  await page.goto('/projects/closed-plan')
  await expect(page.getByTestId('plan')).toContainText(`1 of 2 items to confirm${LEFT}`)
  await page.context().close()
})

test('an open question keeps a file of the document from being ready, and every count says the same (DEV-1943)', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 1280, height: 800 })
  const { stops, timetables } = await project(page, 'closed-ready', 'Fifth Tram Timetable')
  // Everything in timetables is confirmed as well, and a question is open there.
  agent('point', 'add', '--session', timetables, '--section', 'backend', '--label', '1', '--title', 'Night lines', '--question', 'On a table of their own?', '--option', 'A: Yes', '--option', 'B: No', '--req', 'R-1')
  const hash = (await (await page.request.get(`/api/sessions/${timetables}`)).json()).requirements[0].content_hash
  await post(page, `/api/sessions/${timetables}/confirm`, { items: [{ ref: 'R-1', hash }] })
  const file = (path: string) => page.locator(`[data-file="${path}"]`)
  const open = (path: string) => file(path).getByTestId('file-open')

  await page.goto('/projects/closed-ready/document?file=areas/timetables.md')
  await expect(page.getByTestId('outline')).toBeVisible()
  await picture(page, 'document')
  await expect.soft(open('areas/timetables.md')).toHaveText('1 open question')
  await expect.soft(open('areas/stops.md')).toHaveText(LEFT)
  await expect.soft(open('README.md')).toHaveText(`1 open question · ${LEFT}`)
  await expect.soft(page.locator('[data-gate="Open questions"]')).toContainText(`1 open in the areas, they do not stop the export · ${LEFT}`)
  if (process.env.PICTURES) {
    await page.getByTestId('gate').scrollIntoViewIfNeeded()
    await page.mouse.wheel(0, 2000)
    await expect(page.locator('[data-gate="Open questions"]')).toBeInViewport({ ratio: 1 })
    await picture(page, 'gate')
  }
  await expect.soft(page.getByTestId('preview').locator('.draft')).toHaveText('Draft: 1 open question.')
  for (const path of ['README.md', 'areas/stops.md', 'areas/timetables.md']) await expect.soft(file(path)).not.toHaveClass(/ready/)
  await expect.soft(file('01-scope-and-baseline.md')).toHaveClass(/ready/)

  // The heading, the tab, the step and the card count the same files.
  const all = await page.locator('[data-file]').count()
  const count = async () => {
    await expect(page.getByTestId('outline').locator('h2')).toHaveText(`${all - 3} of ${all} files ready`)
    await expect(page.getByTestId('tab-document')).toContainText(`${all - 3}/${all}`)
  }
  await count()
  await page.goto('/projects/closed-ready')
  await expect(page.getByTestId('readiness-summary')).toContainText(`${all - 3} of ${all} files ready`)
  await picture(page, 'home-ready')
  await expect(page.getByTestId('area-map').locator('[data-area="timetables"]').getByTestId('open-questions')).toHaveText('1')
  await expect(page.getByTestId('tab-document')).toContainText(`${all - 3}/${all}`)
  await expect(page.locator('[data-stage="exported"]')).toContainText(`${all - 3} / ${all}`)

  // Reopened, the area says it as an open one does.
  await post(page, `/api/sessions/${stops}/reopen`, {})
  await page.goto('/projects/closed-ready/document')
  await expect(open('areas/stops.md')).toHaveText('1 open question')
  await expect(open('README.md')).toHaveText('2 open questions')
  await count()
  await page.context().close()
})

test('a question of the project counts on the home page as it does in the document (DEV-1943)', async ({ browser }) => {
  const page = await developerPage(browser)
  const name = 'closed-asked'
  agent('project', 'new', name, '--title', 'Seventh Tram Timetable', '--spec', 'Sample spec', '--scope', 'The sample only.')
  for (const [n, area] of ['stops', 'timetables'].entries()) {
    const slug = json('session', 'new', '--title', area, '--project', name, '--area', area, '--source-text', 'x').slug as string
    agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', `About the ${area}.`, '--key', `TRM:FR-T0${n + 1}`, '--spec-kind', 'fr')
    const hash = (await (await page.request.get(`/api/sessions/${slug}`)).json()).requirements[0].content_hash
    await post(page, `/api/sessions/${slug}/confirm`, { items: [{ ref: 'R-1', hash }] })
  }
  const says = async (stops: number, timetables: number, readme: number) => {
    await page.goto(`/projects/${name}`)
    for (const [area, n] of [['stops', stops], ['timetables', timetables]]) await expect(page.getByTestId('area-map').locator(`[data-area="${area}"]`).getByTestId('open-questions')).toHaveText(`${n}`)
    await page.goto(`/projects/${name}/document`)
    for (const [path, n] of [['areas/stops.md', stops], ['areas/timetables.md', timetables], ['README.md', readme]] as const) {
      const open = page.locator(`[data-file="${path}"]`).getByTestId('file-open')
      if (n) await expect(open).toHaveText(`${n} open question${n === 1 ? '' : 's'}`)
      else { await expect(page.locator(`[data-file="${path}"]`)).toHaveClass(/ready/); await expect(open).toHaveCount(0) }
    }
  }
  await says(0, 0, 0)
  const ask = (ref: string, owner: string, ...keys: string[]) => agent('question', 'add', ref, '--project', name, '--question', 'Also at night?', '--owner', owner, '--state', 'raised', ...keys.flatMap(k => ['--key', k]))
  ask('STOPS-Q1', 'Theo Marsh', 'TRM:FR-T01', 'TRM:FR-T02')
  ask('STOPS-Q2', 'Theo Marsh', 'TRM:FR-T01')
  await says(2, 1, 2)
  // Every item is confirmed, and still neither area is finished: it says who the question waits for (DEV-1951).
  await page.goto(`/projects/${name}`)
  const row = (a: string) => page.getByTestId('area-map').locator(`[data-area="${a}"]`)
  const next = page.getByTestId('next-action')
  await expect(row('stops').getByTestId('open-other')).toHaveText('2 questions for Theo Marsh')
  await expect(row('timetables').getByTestId('open-other')).toHaveText('1 question for Theo Marsh')
  for (const a of ['stops', 'timetables']) await expect(row(a)).not.toContainText('confirmed')
  await expect(next).toContainText('2 project questions for Theo Marsh')
  await expect(next).toContainText('Nothing waits on you.')
  await picture(page, 'project-questions')
  await page.goto(`/projects/${name}/registers`)
  await expect(page.getByTestId('inbox-empty')).toContainText('2 project questions for Theo Marsh. Nothing waits on you.')
  await page.goto(`/projects/${name}/areas/timetables`)
  await expect(page.getByText('Nothing in timetables waits on you. Still open: 1 question for Theo Marsh.')).toBeVisible()
  ask('STOPS-Q3', 'e2e-developer', 'TRM:FR-T01')
  await page.goto(`/projects/${name}`)
  await expect(next).toContainText('1 project question for you')
  await expect(row('stops').getByTestId('open-you')).toHaveText('1 question for you')
  await page.context().close()
})

test('the overview says what is open and who it waits for, also when every item is confirmed (DEV-1951)', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 1280, height: 800 })
  const home = '/projects/open-question'
  agent('project', 'new', 'open-question', '--title', 'Sixth Tram Timetable', '--spec', 'Sample spec', '--scope', 'The sample only.')
  const slugs = [['stops', 'Stops and opening hours'], ['timetables', 'Timetables and seasons']].map(([name, title]) => {
    const slug = json('session', 'new', '--title', title!, '--project', 'open-question', '--area', name!, '--source-text', 'x').slug as string
    agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', `About the ${name}.`)
    return slug
  })
  const stops = slugs[0]!
  agent('point', 'add', '--session', stops, '--section', 'backend', '--label', '1', '--title', 'Roof', '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  const confirmAll = async () => {
    for (const slug of slugs) {
      const { requirements } = await (await page.request.get(`/api/sessions/${slug}`)).json()
      await post(page, `/api/sessions/${slug}/confirm`, { items: [{ ref: 'R-1', hash: requirements[0].content_hash }] })
    }
  }
  const next = page.getByTestId('next-action')
  const row = (a: string) => page.getByTestId('area-map').locator(`[data-area="${a}"]`)

  // With an item still to confirm, the question is named beside it.
  await page.goto(home)
  await expect(next).toContainText('1 item waits on you here')
  await expect(next).toContainText('1 question waits for your answer: Roof.')

  // Only the question is left.
  await confirmAll()
  await page.goto(home)
  await expect(next).toBeVisible()
  await picture(page, 'question-home')
  await expect.soft(next).toContainText('Answer a question in Stops and opening hours')
  await expect.soft(next).not.toContainText('0 items')
  await expect.soft(next).toContainText('1 question waits for your answer. 1 of 1 confirmed so far.')
  await expect.soft(row('stops').getByTestId('open-you')).toHaveText('1 question for you')
  await expect.soft(row('stops')).not.toContainText('confirmed')
  await expect.soft(row('timetables')).toContainText('confirmed')
  await expect.soft(page.getByTestId('plan')).toContainText('and 1 question for you')

  // The review of the area says it too, and leads there.
  await page.goto(`${home}/areas/stops`)
  await expect(page.getByTestId('area-strip')).toBeVisible()
  await picture(page, 'question-area')
  await expect.soft(page.getByTestId('review-count')).toContainText('0 to confirm · 1 question for you')
  await expect.soft(page.getByText('Nothing in stops waits on you')).toHaveCount(0)
  await expect.soft(page.getByTestId('area-strip').getByRole('link', { name: 'stops' })).not.toContainText('✓')

  await page.goto(home)
  await page.getByTestId('open-question').click()
  await expect(page).toHaveURL(new RegExp(`/sessions/${stops}\\?view=conversation&point=Q-1`))
  await expect(page.getByText('Which roof?').first()).toBeVisible()

  // Answered, it is the agent's turn.
  const { points } = await (await page.request.get(`/api/sessions/${stops}/desk`)).json()
  await post(page, `/api/sessions/${stops}/points/Q-1/choose`, { option: 'A', hash: points[0].content_hash })
  await page.goto(home)
  await expect(next).toBeVisible()
  await picture(page, 'question-answered')
  await expect.soft(next).toContainText('1 answer for the agent to write up')
  await expect.soft(next).toContainText('Nothing waits on you.')
  await expect.soft(row('stops').getByTestId('open-agent')).toHaveText('1 answer with its agent')
  await expect.soft(row('stops')).not.toContainText('for you')
  await expect.soft(row('stops')).not.toContainText('confirmed')
  await expect.soft(row('stops').getByTestId('open-questions')).toHaveText('1')
  await page.context().close()
})

test('the list of files never lies over the export gate or under the top bar (DEV-1951)', async ({ browser }) => {
  const page = await developerPage(browser)
  await project(page, 'closed-gate', 'Eighth Tram Timetable')
  const gate = page.getByTestId('gate')
  for (const [width, height] of [[1280, 600], [1280, 800], [800, 800], [1440, 900], [1500, 800]] as const) {
    await page.setViewportSize({ width, height })
    await page.goto('/projects/closed-gate/document?file=areas/stops.md')
    await expect(gate).toBeVisible()
    // In steps, as a reader scrolls.
    const covered = await page.evaluate(async () => {
      const at = (id: string) => document.querySelector(`[data-test="${id}"]`)!.getBoundingClientRect()
      const bar = document.querySelector('header')!
      const out: string[] = []
      const end = document.documentElement.scrollHeight - innerHeight
      for (let y = 0; y < end + 60; y += 60) {
        scrollTo(0, y)
        await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))
        const [list, gate, top] = [at('outline'), at('gate'), bar.getBoundingClientRect().bottom]
        if (list.right > gate.left && list.bottom > gate.top) out.push(`gate at ${y}`)
        // It may leave with its row, but does not stay half under the bar while the row is there.
        const row = document.querySelector('[data-test="outline"]')!.parentElement!.getBoundingClientRect()
        if (list.top < top - 1 && row.bottom > list.bottom + 1) out.push(`bar at ${y}`)
      }
      return out
    })
    expect.soft(covered, `${width}x${height}`).toEqual([])
  }
  await page.context().close()
})

test('what is open in a held or closed area is named too, and the table of areas stays inside its panel (DEV-1951)', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.setViewportSize({ width: 1280, height: 800 })
  const name = 'closed-held'
  const { stops, timetables } = await project(page, name, 'Ninth Tram Timetable', ['--hold', 'Waits on the depot'])
  const next = page.getByTestId('next-action')
  const hash = async (slug: string) => (await (await page.request.get(`/api/sessions/${slug}`)).json()).requirements[0].content_hash
  await post(page, `/api/sessions/${timetables}/confirm`, { items: [{ ref: 'R-1', hash: await hash(timetables) }] })
  // Closed with a question left open, and held as well.
  await page.goto(`/projects/${name}`)
  await expect(next).toContainText('1 closed area with something left open')
  await expect(next).toHaveClass(/done/)
  await expect(page.getByTestId('blockers-mine')).toHaveText('0 project questions only you can answer')
  // Open again, still held: a question there, and one of the project.
  await post(page, `/api/sessions/${stops}/reopen`, {})
  agent('question', 'add', 'STOPS-Q1', '--project', name, '--question', 'Also at night?', '--owner', 'e2e-developer', '--state', 'raised')
  await page.goto(`/projects/${name}`)
  await expect(next).toContainText('1 project question for you')
  await expect(next).toContainText('What else waits on you is in 1 held area: stops.')
  await expect(page.getByTestId('blockers-mine')).toHaveText('1 project question only you can answer, the first 1 raised by the area agents')
  await expect(next).not.toHaveClass(/done/)
  await picture(page, 'held')
  // Every kind of tag at once, and a long name.
  agent('req', 'add', '--session', timetables, '--kind', 'criterion', '--origin', 'ticket', '--text', 'A night line has a letter.', '--key', 'TRM:FR-T01', '--spec-kind', 'fr')
  for (const [n, owner] of ['Theo Marsh', "Ada O'Byrne-Featherstonehaugh", '', 'e2e-developer'].entries()) agent('question', 'add', `TIMETABLES-Q${n + 1}`, '--project', name, '--question', 'Which one?', '--owner', owner, '--state', 'raised', '--key', 'TRM:FR-T01')
  for (const width of [1440, 1280, 1100, 900]) {
    await page.setViewportSize({ width, height: 800 })
    await page.goto(`/projects/${name}`)
    await expect(page.getByTestId('area-map').locator('[data-area="timetables"]')).toContainText('without an owner')
    const hidden = await page.getByTestId('area-map').locator('.scroll-x').evaluate(e => e.scrollWidth - e.clientWidth)
    expect.soft(hidden, `hidden at ${width}`).toBeLessThanOrEqual(0)
    if (width === 1100) await picture(page, 'narrow-table')
    if (width === 1280 && process.env.PICTURES) await page.getByTestId('blockers-summary').screenshot({ path: `${process.env.PICTURES}/blockers.png` })
  }
  await expect(page.getByTestId('blockers-others')).toHaveText(/^2 with 2 other owners, most with .+ \(1\), and 1 without an owner$/)
  // Answered, never written up, closed: no "0 left open".
  const { points } = await (await page.request.get(`/api/sessions/${stops}/desk`)).json()
  await post(page, `/api/sessions/${stops}/points/Q-1/choose`, { option: 'A', hash: points[0].content_hash })
  await post(page, `/api/sessions/${stops}/close`, { outcome: 'shipped', note: '' })
  await page.goto(`/projects/${name}/areas/stops`)
  await expect(page.getByTestId('review-count')).toContainText('1 of 1 confirmed · 1 answer with its agent · open')
  await page.context().close()
})
