import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'

// An agent's edit of something the developer confirmed waits for their yes, and the confirmed
// text stays in force until then (DEV-1770).
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'edits' })

interface Item { ref: string, status: string, content_hash: string, text?: string, revision?: number, links?: { requirement: string }[] }
const project = () => `trams-${test.info().project.name}`
test.beforeAll(() => {
  try { agent('project', 'new', project(), '--title', 'City Tram Timetable') }
  catch (e) { if (!String(e).includes('exists')) throw e }
})
const show = (slug: string) => JSON.parse(agent('session', 'show', slug)) as Record<'requirements' | 'sheets' | 'decisions', Item[]>
const item = (slug: string, ref: string) => { const p = show(slug); return [...p.requirements, ...p.sheets, ...p.decisions].find(i => i.ref === ref)! }
const SOON = { timeout: 15_000 }
const file = (name: string, text: string) => { const f = join(desk.dir, `${project()}-${name}`); writeFileSync(f, text); return f }

/** An area with two requirements, a decision and a sheet, all confirmed. */
async function agreed(page: Page, name: string): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Depots ${name}`, '--project', project(), '--area', name, '--source-text', 'An area.')).slug as string
  agent('import', '--session', slug, '--file', file(`${name}.json`, JSON.stringify({
    requirements: ['Every depot has a gate.', 'Every depot has a wash.'].map(text => ({ kind: 'functional', origin: 'agent', text })),
    decisions: [{ title: 'Steel gate', context: '', chosen: { label: 'steel' }, rejected: [], req: ['R-1'] }],
    sheets: [{ kind: 'workflow', title: 'Into the depot', body: 'The tram stops.', mermaid: 'flowchart LR\n  Tram --> Gate', req: ['R-1'] }],
  })))
  const p = show(slug)
  const items = [...p.requirements, ...p.sheets, ...p.decisions].map(r => ({ ref: r.ref, hash: r.content_hash }))
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
  return slug
}
const amend = (slug: string, text: string, reason: string) => agent('req', 'amend', '--session', slug, 'R-1', '--text', text, '--reason', reason)

test('a new text of a requirement is shown beside the one in force, and counts after the yes', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'yes')
  expect(JSON.parse(amend(slug, 'Every depot has a wide gate.', 'New trams are wider')).note)
    .toBe('The developer confirmed R-1. It stays as it is until they agree to your edit.')
  await page.goto(`/projects/${project()}/areas/yes`)
  const call = page.getByTestId('your-call')
  await expect(call.getByTestId('change-text')).toHaveText('The agent wants to change this. The confirmed version stays in force until you agree.')
  await expect(call.getByTestId('edit-was')).toHaveText('Every depot has a gate.')
  await expect(call.getByTestId('edit-now')).toHaveText('Every depot has a wide gate.')
  await expect(call.getByTestId('edit-now').locator('ins')).toHaveText(/^\s*wide\s*$/)
  await expect(call.getByTestId('edit-why')).toHaveText('Why: New trams are wider')
  await expect(call.getByTestId('change-affects')).toHaveText('If you agree, S-1 and D-1 need confirming again, because they are linked to R-1.')
  await expect(page.locator('[data-item="R-1"]')).toContainText('confirmed, and the agent wants to change it')

  // Neither the ordinary button nor C.
  await expect(page.getByTestId('confirm')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await page.keyboard.press('c')
  await expect(call).toContainText('C does not answer this. Press "Confirm the change to R-1" or "No, keep R-1 as it is".')
  expect(item(slug, 'R-1')).toMatchObject({ status: 'confirmed', text: 'Every depot has a gate.', revision: 1 })
  expect(item(slug, 'D-1').status).toBe('confirmed')

  await call.getByTestId('change-yes').click()
  await expect(page.getByRole('status')).toContainText('Confirmed the change to R-1.')
  expect(item(slug, 'R-1')).toMatchObject({ status: 'confirmed', text: 'Every depot has a wide gate.', revision: 2 })
  expect([item(slug, 'S-1').status, item(slug, 'D-1').status]).toEqual(['needs_reconfirm', 'needs_reconfirm'])
  await page.context().close()
})

test('"No, keep R-1 as it is" keeps it, and the agent reads why', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'no')
  amend(slug, 'Every depot has two gates.', 'Queues')
  await page.goto(`/projects/${project()}/areas/no`)
  const call = page.getByTestId('your-call')
  await expect(call.getByText('Why keep R-1 as it is? The agent reads this. (optional)')).toBeVisible()
  await call.getByTestId('change-note').fill('One is enough.')
  await page.waitForTimeout(READ)
  await call.getByTestId('change-no').click()
  // Nothing else waits in the area, and the page still says what became of the answer.
  await expect(page.locator('.empty-detail')).toContainText('waits on you')
  await expect(page.getByRole('status')).toHaveText('R-1 stays as it is. The agent is told.')
  expect(item(slug, 'R-1')).toMatchObject({ status: 'confirmed', text: 'Every depot has a gate.', revision: 1 })
  expect(agent('inbox', '--session', slug)).toContain('Keep R-1 as it is. Your edit is not used. One is enough.')
  await page.context().close()
})

test('a sheet shows both drawings, and a link the requirement it names', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'sheet')
  agent('sheet', 'revise', '--session', slug, '--reason', 'It was not right.', 'S-1', '--mermaid-file', file('new.mmd', 'flowchart LR\n  Tram --> Wash --> Gate'))
  agent('link', '--session', slug, 'S-1', '--req', 'R-2:the wash comes first')
  await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=S-1`)
  const change = page.locator('[data-detail="S-1"]').getByTestId('change')
  const drawings = change.locator('[data-edited="mermaid"] svg[id^="mmd-"]')
  await expect(drawings).toHaveCount(2)
  await expect(drawings.nth(0)).not.toContainText('Wash')
  await expect(drawings.nth(1)).toContainText('Wash')
  await expect(change.getByTestId('edit-link')).toHaveText('New link: R-2 Every depot has a wash. · the wash comes first')
  await expect(change.locator('[data-edited="body"]')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await change.getByTestId('change-yes').click()
  await expect(page.getByTestId('notice')).toContainText('Confirmed the change to S-1.')
  expect(item(slug, 'S-1')).toMatchObject({ status: 'confirmed', revision: 2 })
  expect(item(slug, 'S-1').links!.map(l => l.requirement)).toEqual(['R-1', 'R-2'])
  await page.context().close()
})

test('changed by the agent while it was on the screen: the press does nothing and says so', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'again')
  amend(slug, 'Every depot has a wide gate.', 'New trams')
  agent('req', 'amend', '--session', slug, 'R-2', '--text', 'Every depot has two washes.', '--reason', 'Queues')
  await page.goto(`/projects/${project()}/areas/again`)
  const call = page.getByTestId('your-call')
  await expect(call.getByTestId('edit-now')).toHaveText('Every depot has a wide gate.')
  await page.waitForTimeout(READ)
  amend(slug, 'No depot has a gate.', 'Cheaper')
  await expect(call.getByTestId('edit-now')).toHaveText('No depot has a gate.', SOON)
  await call.getByTestId('change-yes').click()
  const unsaved = call.getByTestId('change').getByTestId('change-unsaved')
  await expect(unsaved).toHaveText('Nothing was saved: The agent changed this edit while you were looking at it. Read it again, then answer.')
  // Right above the answers, and nowhere else.
  const [says, yes] = [(await unsaved.boundingBox())!, (await call.getByTestId('change-yes').boundingBox())!]
  expect(yes.y - says.y - says.height).toBeLessThan(20)
  expect(yes.y).toBeGreaterThan(says.y)
  await expect(page.getByText('Nothing was saved')).toHaveCount(1)
  expect(item(slug, 'R-1')).toMatchObject({ status: 'confirmed', text: 'Every depot has a gate.' })
  // It is about this press: gone once they have been to another item.
  await page.locator('[data-item="R-2"]').click()
  await expect(call.getByTestId('edit-now')).toHaveText('Every depot has two washes.')
  await expect(page.getByText('Nothing was saved')).toHaveCount(0)
  await page.locator('[data-item="R-1"]').click()
  await expect(call.getByTestId('edit-now')).toHaveText('No depot has a gate.')
  await expect(page.getByText('Nothing was saved')).toHaveCount(0)
  // Read again, the press counts, and both amendments are in the record.
  await page.waitForTimeout(READ)
  await call.getByTestId('change-yes').click()
  await expect.poll(() => item(slug, 'R-1').text).toBe('No depot has a gate.')
  expect(item(slug, 'R-1').revision).toBe(3)
  await page.context().close()
})

test('a linked requirement that is withdrawn meanwhile: only "No" is left, and the page says why', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'gone')
  agent('req', 'add', '--session', slug, '--kind', 'functional', '--origin', 'agent', '--text', 'Every depot has a clock.')
  const r3 = item(slug, 'R-3')
  agent('link', '--session', slug, 'S-1', '--req', 'R-3')
  await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=S-1`)
  const change = page.locator('[data-detail="S-1"]').getByTestId('change')
  await expect(change.getByTestId('change-first')).toHaveText('Confirm R-3 first: S-1 answers it.')
  expect(r3.status).toBe('proposed')
  agent('withdraw', '--session', slug, 'R-3', '--reason', 'Not needed')
  await expect(change.getByTestId('change-only-no')).toHaveText('R-3 was withdrawn after the agent asked for this, so you can only keep S-1 as it is.', SOON)
  await expect(change.getByTestId('change-first')).toHaveCount(0)
  await expect(change.getByTestId('change-no')).toBeEnabled()
  await expect(change.getByTestId('change-yes')).toBeDisabled()
  await page.waitForTimeout(READ)
  await change.getByTestId('change-no').click()
  await expect(page.getByTestId('notice')).toContainText('S-1 stays as it is. The agent is told.')
  expect(item(slug, 'S-1').links!.map(l => l.requirement)).toEqual(['R-1'])
  await page.context().close()
})

test('a question that is gone when the answer arrives: the page says that nothing was saved', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'answered')
  amend(slug, 'Every depot has a wide gate.', 'New trams')
  await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=S-1`)
  agent('sheet', 'revise', '--session', slug, '--reason', 'It was not right.', 'S-1', '--body-file', file('gone.md', 'The tram waits.'))
  const change = page.locator('[data-detail="S-1"]').getByTestId('change')
  await expect(change.getByTestId('change-yes')).toBeEnabled(SOON)
  await page.waitForTimeout(READ)
  // The page hears nothing of the answer that is given elsewhere.
  await page.route('**/changes/*', async (r) => {
    const { waiting, content_hash } = item(slug, 'S-1') as Item & { waiting: { id: number } }
    const data = { agreed: false, seen: [{ ref: 'S-1', hash: content_hash }], note: '' }
    expect((await page.request.post(`/api/sessions/${slug}/changes/${waiting.id}`, { data, headers: { origin: desk.url } })).status()).toBe(200)
    await r.continue()
  })
  await change.getByTestId('change-yes').click()
  await expect(page.getByTestId('notice')).toContainText('Your answer on S-1 was not saved: ')
  await expect(change).toHaveCount(0)
  expect(item(slug, 'S-1')).toMatchObject({ status: 'confirmed', revision: 1 })
  await page.context().close()
})

/** Answers fail, and only once the returned function is called. `silent`: the desk says nothing. */
async function failLater(page: Page, to = '**/changes/*', silent = false): Promise<() => void> {
  let fail = () => {}
  const wait = new Promise<void>((r) => { fail = r })
  await page.route(to, async (r) => {
    await wait
    if (silent) await r.abort()
    else await r.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ error: 'The disk is full.' }) })
  })
  return fail
}

test('an answer that fails after the reader went on to another item: the page says it, in an area and in a session', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'slow')
  amend(slug, 'Every depot has a wide gate.', 'New trams')
  agent('req', 'amend', '--session', slug, 'R-2', '--text', 'Every depot has two washes.', '--reason', 'Queues')
  agent('sheet', 'revise', '--session', slug, '--reason', 'It was not right.', 'S-1', '--body-file', file('slow.md', 'The tram waits.'))
  agent('link', '--session', slug, 'D-1', '--req', 'R-2')

  await page.goto(`/projects/${project()}/areas/slow`)
  const call = page.getByTestId('your-call')
  await expect(call.getByTestId('edit-now')).toHaveText('Every depot has a wide gate.')
  await page.waitForTimeout(READ)
  let fail = await failLater(page)
  await call.getByTestId('change-yes').click()
  await page.locator('[data-item="R-2"]').click()
  await expect(call.getByTestId('edit-now')).toHaveText('Every depot has two washes.')
  fail()
  await expect(call.locator('.status')).toHaveText('Your answer on R-1 was not saved: The disk is full.')
  await expect(call.getByTestId('change-unsaved')).toHaveCount(0)

  await page.unroute('**/changes/*')
  await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=S-1`)
  await expect(page.locator('[data-detail="S-1"]').getByTestId('change-yes')).toBeEnabled()
  await page.waitForTimeout(READ)
  fail = await failLater(page)
  await page.locator('[data-detail="S-1"]').getByTestId('change-yes').click()
  await page.getByText('Steel gate').first().click()
  const d1 = page.locator('[data-detail="D-1"]')
  await expect(d1.getByTestId('change-yes')).toBeVisible()
  fail()
  await expect(page.getByTestId('notice')).toHaveText('Your answer on S-1 was not saved: The disk is full.')
  await expect(page.getByTestId('change-unsaved')).toHaveCount(0)

  // The list that held the question is closed meanwhile.
  await page.unroute('**/changes/*')
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('review-all').click()
  const row = page.getByTestId('review-panel').locator('[data-review-item="D-1"]')
  await expect(row.getByTestId('change-yes')).toBeEnabled()
  await page.waitForTimeout(READ)
  fail = await failLater(page)
  await row.getByTestId('change-yes').click()
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('review-panel')).toHaveCount(0)
  fail()
  await expect(page.getByTestId('notice')).toHaveText('Your answer on D-1 was not saved: The disk is full.')
  expect(item(slug, 'S-1')).toMatchObject({ status: 'confirmed', revision: 1 })
  await page.context().close()
})

test('no answer from the desk, or a confirm that fails, after the reader went on: the page names the item', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'silent')
  amend(slug, 'Every depot has a wide gate.', 'New trams')
  for (const n of [3, 4]) agent('req', 'add', '--session', slug, '--kind', 'functional', '--origin', 'agent', '--text', `Every depot has ${n} clocks.`)
  const call = page.getByTestId('your-call')
  const nobodyKnows = (item: string) => new RegExp(`^Your answer on ${item}: The desk did not answer.*It may or may not be saved: check before you press again\\.$`)
  for (const [item, button, to, silent, words] of [
    ['R-1', 'change-yes', '**/changes/*', true, nobodyKnows('R-1')],
    ['R-3', 'confirm', '**/confirm', true, nobodyKnows('R-3')],
    ['R-3', 'confirm', '**/confirm', false, 'R-3 was not confirmed: The disk is full.'],
  ] as const) {
    await page.goto(`/projects/${project()}/areas/silent?item=${item}`)
    await expect(page.locator(`[data-detail="${item}"]`)).toBeVisible()
    await expect(call.getByTestId(button)).toBeEnabled()
    await page.waitForTimeout(READ)
    const fail = await failLater(page, to, silent)
    await call.getByTestId(button).click()
    await page.locator('[data-item="R-4"]').click()
    await expect(page.locator('[data-detail="R-4"]')).toBeVisible()
    fail()
    await expect(call.locator('.status')).toHaveText(words)
    await expect(page.locator('[data-detail="R-4"]')).toBeVisible()
    await page.unroute(to)
  }
  await page.context().close()
})

test('what was not saved in one area is not said on the same number in another', async ({ browser }) => {
  const page = await developerPage(browser)
  for (const name of ['north', 'south']) amend(await agreed(page, name), `Every ${name} depot has a wide gate.`, 'New trams')
  await page.goto(`/projects/${project()}/areas/north`)
  const call = page.getByTestId('your-call')
  await expect(call.getByTestId('edit-now')).toHaveText('Every north depot has a wide gate.')
  await page.waitForTimeout(READ)
  ;(await failLater(page))()
  await call.getByTestId('change-yes').click()
  await expect(call.getByTestId('change-unsaved')).toContainText('Nothing was saved')
  await expect(page.getByText('Nothing was saved')).toHaveCount(1)
  // Inside the app: the page is not loaded anew.
  await page.locator(`a[href$="/areas/south"]`).first().click()
  await expect(call.getByTestId('edit-now')).toHaveText('Every south depot has a wide gate.')
  await expect(page.getByText(/Nothing was saved|was not saved/)).toHaveCount(0)
  await page.context().close()
})
