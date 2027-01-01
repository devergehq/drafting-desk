import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Locator, Page } from '@playwright/test'

import { agent, desk, developerPage, expect, sayYes, test } from './desk'
import { READ } from './playwright.config'

// What the developer confirmed stays in force until they agree to the change (DEV-1768). An agent
// that replaces or withdraws it only asks, and each question is answered by itself.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'replace' })

const project = () => `trams-${test.info().project.name}`
test.beforeAll(() => {
  try { agent('project', 'new', project(), '--title', 'City Tram Timetable') }
  catch (e) { if (!String(e).includes('exists')) throw e }
})
interface Item { ref: string, status: string, content_hash: string, waiting?: { id: number } | null }
const show = (slug: string) => JSON.parse(agent('session', 'show', slug)) as Record<'requirements' | 'sheets' | 'decisions', Item[]>
const status = (slug: string, ref: string) => { const p = show(slug); return [...p.requirements, ...p.sheets, ...p.decisions].find(i => i.ref === ref)!.status }
const SOON = { timeout: 15_000 }
const today = new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })
const decide = (slug: string, title: string, ...more: string[]) =>
  agent('decision', 'add', '--session', slug, '--title', title, '--chosen', `${title}: it lasts`, '--rejected', 'Wood: warm :: it rots', '--req', 'R-1', ...more)

/** An area with two requirements and a decision, all confirmed. */
async function agreed(page: Page, name: string, ...glass: string[]): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Stops ${name}`, '--project', project(), '--area', name, '--source-text', 'An area.')).slug as string
  const f = join(desk.dir, `${project()}-${name}.json`)
  writeFileSync(f, JSON.stringify({ requirements: [1, 2].map(n => ({ kind: 'functional', origin: 'ticket', key: `TRM:${name}-${n}`, spec_kind: 'fr', spec_text: `Sentence ${n}.`, text: `Sentence ${n}.` })) }))
  agent('import', '--session', slug, '--file', f)
  decide(slug, 'Glass', ...glass)
  const p = show(slug)
  const items = [...p.requirements, ...p.decisions].map(r => ({ ref: r.ref, hash: r.content_hash }))
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
  return slug
}
const decisions = (slug: string) => `/sessions/${slug}?view=workbook&section=decisions`
const detail = (page: Page, ref: string) => page.locator(`[data-detail="${ref}"]`)
const inbox = (slug: string) => agent('inbox', '--session', slug)
/** Both answers look equally strong: the page doesn't favour what the agent asks for. */
async function lookAlike(question: Locator) {
  const [yes, no] = [question.getByTestId('change-yes'), question.getByTestId('change-no')]
  for (const b of [yes, no]) await expect(b).not.toHaveAttribute('aria-disabled', 'true')
  const look = (b: Locator) => b.evaluate((el) => {
    const s = getComputedStyle(el)
    return [s.color, s.backgroundColor, s.backgroundImage, s.borderColor, s.borderWidth, s.boxShadow, s.fontWeight, s.fontSize, s.opacity, s.padding]
  })
  expect(await look(yes)).toEqual(await look(no))
}

test('a new decision takes the place of a confirmed one only when the developer says so', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'yes')
  decide(slug, 'Steel', '--supersedes', 'D-1', '--reason', 'It is better.')
  await page.goto(decisions(slug))
  const d2 = detail(page, 'D-2')
  await expect(d2.getByTestId('change-text')).toHaveText(`Replaces D-1, which you confirmed on ${today}. D-1 stays in force until you confirm this.`)
  await expect(page.getByTestId('detail-confirm')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await page.keyboard.press('c')
  await expect(d2).toContainText('C does not answer this.')
  expect([status(slug, 'D-1'), status(slug, 'D-2')]).toEqual(['confirmed', 'proposed'])

  // The one in force says so too.
  await page.locator('[data-tab="confirmed"]').click()
  await expect(detail(page, 'D-1').getByTestId('change-elsewhere')).toHaveText('In force. D-2 would replace this, and waits for your answer.')
  await page.locator('[data-tab="needs"]').click()

  await expect(d2.getByTestId('change-yes')).toHaveText('Confirm D-2 and replace D-1')
  await page.waitForTimeout(READ)
  await lookAlike(d2)
  await d2.getByTestId('change-yes').click()
  await expect(page.getByTestId('notice')).toContainText('Confirmed D-2. It replaces D-1.')
  expect([status(slug, 'D-1'), status(slug, 'D-2')]).toEqual(['superseded', 'confirmed'])
  await page.context().close()
})

test('"No, keep D-1" keeps it, and the agent reads why', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'no')
  decide(slug, 'Steel', '--supersedes', 'D-1', '--reason', 'It is better.')
  await page.goto(decisions(slug))
  await detail(page, 'D-2').getByTestId('change-note').fill('Glass is already ordered.')
  // Words that were not sent are there again.
  await page.reload()
  await expect(detail(page, 'D-2').getByTestId('change-note')).toHaveValue('Glass is already ordered.')
  await page.waitForTimeout(READ)
  await detail(page, 'D-2').getByTestId('change-no').click()
  await expect(page.getByTestId('notice')).toContainText('D-1 stays. D-2 is withdrawn, and the agent is told.')
  expect([status(slug, 'D-1'), status(slug, 'D-2')]).toEqual(['confirmed', 'withdrawn'])
  expect(inbox(slug)).toContain('Keep D-1. D-2 is withdrawn. Glass is already ordered.')
  expect(await page.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain('already ordered')
  await page.context().close()
})

test('a requirement stays until the developer agrees to its withdrawal, in the area too', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'out')
  agent('withdraw', '--session', slug, '--reason', 'No budget for it.', 'R-1')
  agent('withdraw', '--session', slug, '--reason', 'Said twice.', 'R-2')
  expect(status(slug, 'R-1')).toBe('confirmed')
  await page.goto(`/projects/${project()}/areas/out`)
  const call = page.getByTestId('your-call')
  await expect(call.getByTestId('change-text')).toHaveText('The agent asks to withdraw this: No budget for it. It stays in force until you agree.')
  // Neither the ordinary button, nor the list of what is as written, nor C.
  await expect(page.getByTestId('confirm')).toHaveCount(0)
  await expect(page.getByTestId('open-batch')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await lookAlike(call)
  await page.keyboard.press('c')
  await expect(call).toContainText('C does not answer this. Press "Withdraw R-1" or "Keep R-1".')
  await call.getByTestId('change-no').click()
  await expect(page.getByRole('status')).toContainText('R-1 stays. The agent is told.')
  await expect(call.getByTestId('change-text')).toContainText('Said twice.')
  await page.waitForTimeout(READ)
  await call.getByTestId('change-yes').click()
  await expect(page.locator('.empty-detail')).toContainText('waits on you')
  await expect(page.getByRole('status')).toContainText('R-2 is withdrawn')
  expect([status(slug, 'R-1'), status(slug, 'R-2')]).toEqual(['confirmed', 'withdrawn'])
  await page.context().close()
})

test('"Confirm all" leaves the changes out, and each is answered on its own row', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'all')
  decide(slug, 'Steel', '--supersedes', 'D-1', '--reason', 'It is better.')
  decide(slug, 'Lamp')
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('review-all').click()
  const panel = page.getByTestId('review-panel')
  await expect(panel.getByTestId('review-asked')).toContainText('1 would change something you confirmed: answer it above.')
  await expect(panel.getByTestId('confirm-all')).toHaveText('✓ Confirm all 1')
  await page.waitForTimeout(READ)
  await panel.getByTestId('confirm-all').click()
  await expect.poll(() => status(slug, 'D-3')).toBe('confirmed')
  expect([status(slug, 'D-1'), status(slug, 'D-2')]).toEqual(['confirmed', 'proposed'])
  const row = panel.locator('[data-review-item="D-2"]')
  await expect(panel.getByTestId('confirm-all')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await row.getByTestId('change-yes').click()
  await expect(row).toContainText('Answered')
  expect([status(slug, 'D-1'), status(slug, 'D-2')]).toEqual(['superseded', 'confirmed'])
  await page.context().close()
})

test('asked again for another reason while the question was on the screen: the press does nothing and says so', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'again')
  const ask = (reason: string) => agent('withdraw', '--session', slug, '--reason', reason, 'D-1')
  ask('Too expensive.')
  await page.goto(`${decisions(slug)}&item=D-1`)
  const d1 = detail(page, 'D-1')
  await expect(d1.getByTestId('change-text')).toContainText('Too expensive.')
  // Answered in another window, and asked again: D-1 itself is as it was.
  const { waiting, content_hash } = show(slug).decisions[0]!
  const kept = await page.request.post(`/api/sessions/${slug}/changes/${waiting!.id}`, { data: { agreed: false, seen: [{ ref: 'D-1', hash: content_hash }], note: '' }, headers: { origin: desk.url } })
  expect(kept.status()).toBe(200)
  ask('Nobody waits there.')
  await expect(d1.getByTestId('change-text')).toContainText('Nobody waits there.', SOON)
  // The page may have read the desk between the two.
  const said = /The request to withdraw D-1 was changed (while you were looking at it|since you last looked at it)\. Read it again, then answer\./
  await expect(d1.getByTestId('changed-note')).toHaveText(said)
  await page.waitForTimeout(READ)
  await d1.getByTestId('change-yes').click()
  await expect(d1.getByTestId('change-unsaved')).toContainText(said)
  expect(status(slug, 'D-1')).toBe('confirmed')

  // After the reader's own answer the next question is new, and one press is enough.
  await page.waitForTimeout(READ)
  await d1.getByTestId('change-no').click()
  await expect(page.getByTestId('notice')).toContainText('D-1 stays.')
  ask('It is gone.')
  await expect(d1.getByTestId('change-text')).toContainText('It is gone.', SOON)
  await expect(d1.getByTestId('changed-note')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await d1.getByTestId('change-yes').click()
  await expect.poll(() => status(slug, 'D-1')).toBe('withdrawn')
  await page.context().close()
})

test('asked again while "Keep" was on its way: a press in the moment the new reason appears does nothing', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'moment')
  const ask = (reason: string) => agent('withdraw', '--session', slug, '--reason', reason, 'D-1')
  ask('Too expensive.')
  await page.goto(`${decisions(slug)}&item=D-1`)
  const d1 = detail(page, 'D-1')
  await expect(d1.getByTestId('change-no')).toBeEnabled()
  // The desk has the answer and the next question before the page hears of either.
  await page.route('**/changes/*', async (route) => {
    const response = await route.fetch()
    ask('Nobody waits there.')
    await route.fulfill({ response })
  })
  // Pressed by the page itself, as soon as it is no longer busy with "Keep": Playwright would wait
  // until the button is ready.
  await d1.evaluate((el) => {
    const press = () => {
      const yes = el.querySelector<HTMLElement>('[data-test="change-yes"]')
      if (!yes || 'busy' in yes.dataset || !el.textContent!.includes('Nobody waits there.')) return requestAnimationFrame(press)
      yes.click()
      el.setAttribute('data-pressed', '')
    }
    press()
  })
  await d1.getByTestId('change-no').click()
  await expect(d1).toHaveAttribute('data-pressed', '')
  await expect(page.getByTestId('press-note')).toHaveText('That press did nothing, because the page had just changed. Read what it shows now.')
  expect(status(slug, 'D-1')).toBe('confirmed')
  await page.context().close()
})

for (const [which, ref] of [['the one in force', 'D-1'], ['the new one', 'D-2']] as const) {
  test(`${which} changed while the question was on the screen: the press does nothing and says so`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = await agreed(page, `moved-${ref.toLowerCase()}`, '--req', 'R-2')
    decide(slug, 'Steel', '--supersedes', 'D-1', '--reason', 'It is better.')
    await page.goto(`${decisions(slug)}&item=D-2`)
    const d2 = detail(page, 'D-2')
    await expect(d2.getByTestId('change-yes')).toBeVisible()
    // An agent's edit of D-1 would wait. It changes with a requirement it answers, once the
    // developer agreed to that one's new text.
    if (ref === 'D-1') agent('req', 'amend', '--session', slug, '--text', 'A new claim.', '--reason', 'Rewritten.', '--cause', 'spec', 'R-2')
    const now = ref === 'D-1' ? '"text":"A new claim."' : 'a new claim'
    const read = page.waitForResponse(async r => r.url().endsWith(`/api/sessions/${slug}`) && (await r.text()).includes(now), SOON)
    if (ref === 'D-1') await sayYes(page, slug, 'R-2')
    else agent('link', '--session', slug, '--req', 'R-2:a new claim', ref)
    await read
    const said = ref === 'D-1'
      ? '2 of these were changed while you were looking at them. Read them again, then answer.'
      : 'D-2 was changed while you were looking at it. Read it again, then answer.'
    await expect(d2.getByTestId('changed-note')).toHaveText(said)
    await page.waitForTimeout(READ)
    await d2.getByTestId('change-yes').click()
    await expect(d2.getByTestId('change-unsaved')).toContainText(said)
    expect(status(slug, 'D-2')).toBe('proposed')
    expect(status(slug, 'D-1')).not.toBe('superseded')
    await page.waitForTimeout(READ)
    await d2.getByTestId('change-yes').click()
    await expect.poll(() => status(slug, 'D-2')).toBe('confirmed')
    expect(status(slug, 'D-1')).toBe('superseded')
    await page.context().close()
  })
}

test('a yes waits for the requirements that the new one answers, and says which', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'first')
  agent('req', 'add', '--session', slug, '--kind', 'functional', '--origin', 'agent', '--text', 'Each stop has a bench.')
  decide(slug, 'Steel', '--supersedes', 'D-1', '--reason', 'It is better.', '--req', 'R-3')
  await page.goto(`${decisions(slug)}&item=D-2`)
  const d2 = detail(page, 'D-2')
  await expect(d2.getByTestId('change-first')).toHaveText('Confirm R-3 first: D-2 answers it.')
  // At first neither can be pressed. Only once "No" can does it say something that "Yes" cannot.
  await expect(d2.getByTestId('change-no')).toBeEnabled()
  await expect(d2.getByTestId('change-yes')).toBeDisabled()
  await page.context().close()
})

test('a question opens again when the decision that settled it is withdrawn, and says which one and why', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await agreed(page, 'reopened')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The roof', '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  const { content_hash: hash } = (JSON.parse(agent('session', 'desk', slug)) as { points: { content_hash: string }[] }).points[0]!
  expect((await page.request.post(`/api/sessions/${slug}/points/Q-1/choose`, { data: { option: 'B', hash }, headers: { origin: desk.url } })).status()).toBe(200)
  decide(slug, 'Steel', '--resolves', 'Q-1')
  await page.goto(`/sessions/${slug}?view=conversation&point=Q-1`)
  const thread = page.locator('[data-thread="Q-1"]')
  await expect(thread.getByTestId('open-again')).toHaveCount(0)
  agent('withdraw', '--session', slug, '--reason', 'It **rusts**.', 'D-2')
  const said = 'D-2 settled this and was withdrawn: It rusts.'
  await expect(thread.getByTestId('open-again')).toHaveText(said, SOON)
  // The choice stays, and the agent writes the next decision.
  await expect(thread.getByTestId('answered')).toHaveText('You chose B.')
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  await expect(page.locator('[data-option-table="Q-1"]').getByTestId('open-again')).toHaveText(said)
  await page.context().close()
})
