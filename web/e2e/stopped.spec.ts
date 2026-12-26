import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Locator, Page } from '@playwright/test'

import { agent, desk, developerPage, expect, serve, stopDesk, test } from './desk'
import { READ, TOKEN } from './playwright.config'

// A desk that stops, or says nothing, while something is being sent (DEV-1680): the buttons work
// again, the words are still there, the page says that it does not know, and sending them again
// never records them twice. Also in Safari's engine, which may never end such a request.
test.use({ store: 'stopped' })

const UNKNOWN = 'It may or may not be saved: check before you press again.'
const ONCE = 'The desk had this already, from your first try. It is recorded once.'
/** The page takes a press in the same place for the same one until then (SILENT_MS). */
const TOO_SOON = 2700
/** The page's limit is 10 s. */
const LIMIT = { timeout: 14_000 }

function session(title: string): string {
  return JSON.parse(agent('session', 'new', '--title', title, '--source-text', 'Invented for this test.')).slug
}
const inbox = (slug: string): string[] => (JSON.parse(agent('inbox', '--session', slug)) as { messages: { body: string }[] }).messages.map(m => m.body)

async function writing(page: Page, slug: string, words: string) {
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('composer').fill(words)
  await page.waitForTimeout(READ)
}

test('a desk frozen in the middle of a request: the page says it does not know, and a second press records the words once', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Frozen')
  await writing(page, slug, 'Only once.')
  desk.child!.kill('SIGSTOP')
  try {
    await page.keyboard.press('Enter')
    await expect(page.getByTestId('notice')).toHaveText(`The desk did not answer within 10 seconds. ${UNKNOWN}`, LIMIT)
    await expect(page.getByTestId('composer')).toHaveValue('Only once.')
    await expect(page.getByTestId('composer')).toBeEnabled()
  }
  finally {
    desk.child!.kill('SIGCONT')
  }
  // Awake again, the desk may or may not take up the first request. Both must end as one message.
  await page.getByTestId('composer').press('Enter')
  const once = page.getByTestId('once-is-enough')
  await expect(page.getByTestId('notice').getByText('Sent to the agent.').or(once)).toBeVisible()
  if (await once.isVisible()) {
    await page.waitForTimeout(READ)
    await once.click()
  }
  await expect(page.getByTestId('composer')).toHaveValue('')
  await page.waitForTimeout(1000)
  expect(inbox(slug)).toEqual(['Only once.'])
  await page.context().close()
})

test('a desk killed in the middle of a request and started again: the words wait for a new sign-in and are recorded once', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Killed')
  await writing(page, slug, 'After the restart.')
  desk.child!.kill('SIGSTOP')
  await page.keyboard.press('Enter')
  await page.waitForTimeout(500)
  await stopDesk('SIGKILL')
  await expect(page.getByTestId('notice')).toContainText(UNKNOWN, LIMIT)
  await expect(page.getByTestId('composer')).toHaveValue('After the restart.')
  await serve(desk.port)
  // Another tab signs in, which signs this one in too.
  const link = await page.context().newPage()
  await link.goto(`/#auth=${TOKEN}`)
  await expect(link.getByTestId('who')).toContainText('Signed in')
  await page.getByTestId('composer').press('Enter')
  await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
  expect(inbox(slug)).toEqual(['After the restart.'])
  // The link works once: the other tests go on with what it gave.
  desk.developer = await page.context().storageState()
  await page.context().close()
})

/** The next post is recorded, and its answer is lost: the connection ends without one. */
async function loseAnswer(page: Page) {
  let lost = 0
  await page.route('**/api/**', async (route) => {
    if (route.request().method() !== 'POST' || lost++) return route.fallback()
    const r = await route.fetch()
    expect(r.status()).toBe(200)
    await route.abort()
  })
}
/** Press, and the answer is lost. Returns when the page takes the next press for a new one. */
async function lost(page: Page, press: () => Promise<void>, said: Locator, words?: Locator) {
  await loseAnswer(page)
  const typed = await words?.inputValue()
  await press()
  await expect(said).toContainText(UNKNOWN)
  if (words) await expect(words).toHaveValue(typed!)
  await page.waitForTimeout(TOO_SOON)
}
async function twice(page: Page, press: () => Promise<void>, said: Locator, words?: Locator) {
  await lost(page, press, said, words)
  await press()
  await expect(said).toContainText(ONCE)
}
/** The reader's own words: the desk has them, and only the reader knows whether to send them twice. */
async function asked(page: Page, said: Locator, words: Locator, typed: string) {
  const ask = page.getByTestId('ask-again')
  await expect(ask).toContainText('The desk already has these words, from an earlier try. Do you want to send them a second time?')
  await expect(words).toHaveValue(typed)
  // Nothing else is said, and a key pressed now does not land on a button.
  await expect(said.filter({ hasNotText: 'The desk already has these words' })).toHaveCount(0)
  expect(await ask.evaluate(e => e.contains(document.activeElement))).toBe(false)
  await page.waitForTimeout(READ)
}

test('an answer that got lost: a message sent again is asked about, once is enough, and the same words later are a new one', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Lost answer')
  await writing(page, slug, 'Yes.')
  const box = page.getByTestId('composer')
  const notice = page.getByTestId('notice')
  await lost(page, () => box.press('Enter'), notice, box)
  for (let i = 0; i < 2; i++) {
    // Sending them once more is no answer to the question.
    await box.press('Enter')
    await asked(page, notice, box, 'Yes.')
  }
  expect(inbox(slug)).toEqual(['Yes.'])
  await page.getByTestId('once-is-enough').click()
  await expect(page.getByTestId('ask-again')).toHaveCount(0)
  await expect(box).toHaveValue('')
  await expect(box).toBeFocused()
  expect(inbox(slug)).toEqual([])
  await box.fill('Yes.')
  await page.waitForTimeout(TOO_SOON)
  await box.press('Enter')
  await expect(notice).toHaveText('Sent to the agent.')
  expect(inbox(slug)).toEqual(['Yes.'])
  await page.context().close()
})

test('the same word sent on purpose after a lost answer reaches the agent', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('On purpose')
  await writing(page, slug, 'Yes.')
  const box = page.getByTestId('composer')
  await lost(page, () => box.press('Enter'), page.getByTestId('notice'), box)
  await box.fill('')
  agent('say', '--session', slug, 'And may I delete the old one too?')
  await expect(page.getByText('And may I delete the old one too?').first()).toBeVisible({ timeout: 15_000 })
  await box.fill('Yes.')
  await box.press('Enter')
  await asked(page, page.getByTestId('notice'), box, 'Yes.')
  // Words changed since are others: they are not asked about, and nothing takes them away.
  await box.fill('Yes. Both.')
  await expect(page.getByTestId('ask-again')).toHaveCount(0)
  await box.fill('Yes.')
  await page.waitForTimeout(READ)
  await page.getByTestId('send-again').click()
  await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
  await expect(box).toHaveValue('')
  await expect(box).toBeFocused()
  await expect(page.getByTestId('ask-again')).toHaveCount(0)
  expect(inbox(slug)).toEqual(['Yes.', 'Yes.'])
  await page.context().close()
})

/** A session with one open point, and the page on which it is answered. */
function openPoint(title: string) {
  const slug = session(title)
  agent('req', 'add', '--session', slug, '--kind', 'story', '--origin', 'developer', '--text', 'One way.')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The way', '--question', 'Which way?', '--option', 'A: Simple', '--option', 'B: Careful', '--req', 'R-1')
  return { slug, url: `/sessions/${slug}?view=conversation&point=Q-1` }
}
const answers = (slug: string) => (JSON.parse(agent('inbox', '--session', slug)) as { messages: { kind: string, option?: string, body: string }[] }).messages.map(m => m.option ?? m.body)

test('"Not yet": repeated at once it is recorded once, and after another message it is a new one', async ({ browser }) => {
  const page = await developerPage(browser)
  const notice = page.getByTestId('notice')
  const { slug, url } = openPoint('Not yet')
  await page.goto(url)
  const box = page.getByTestId('composer')
  await page.waitForTimeout(READ)
  await twice(page, () => page.getByTestId('not-yet').click(), notice)
  expect(answers(slug)).toHaveLength(1)
  await box.fill('What would it cost?')
  await box.press('Enter')
  await expect(notice).toHaveText('Sent to the agent.')
  // The first "Not yet" is known. Now one whose answer is lost, another message, and the same again.
  await page.unrouteAll()
  await page.waitForTimeout(TOO_SOON)
  await lost(page, () => page.getByTestId('not-yet').click(), notice)
  await box.fill('And who would do it?')
  await box.press('Enter')
  await expect(notice).toHaveText('Sent to the agent.')
  await page.waitForTimeout(TOO_SOON)
  await page.getByTestId('not-yet').click()
  await expect(notice).toHaveText('Sent to the agent.')
  const not = 'Not yet: leave this open for now.'
  expect(answers(slug)).toEqual(['What would it cost?', not, 'And who would do it?', not])
  await page.context().close()
})

for (const windows of [1, 2]) {
  test(`A, whose answer got lost, then B, then A again, in ${windows} window${windows > 1 ? 's' : ''}: A counts`, async ({ browser }) => {
    const first = await developerPage(browser)
    const other = windows > 1 ? await developerPage(browser) : first
    const both = new Set([first, other])
    // The page would read what was chosen, and take the buttons away: the reader is quicker here.
    const quick = async (p: Page) => p.route('**/api/sessions/*/desk', r => r.abort())
    const point = openPoint(`Which way ${windows}`)
    for (const p of both) {
      await p.goto(point.url)
      await expect(p.locator('[data-choose="Q-1:B"]')).toBeEnabled()
      await quick(p)
    }
    const choose = (p: Page, o: string) => p.locator(`[data-choose="Q-1:${o}"]`).click()
    await lost(first, () => choose(first, 'A'), first.getByTestId('notice'))
    await choose(other, 'B')
    await expect(other.getByTestId('notice')).toContainText('Sent: B on Q-1.')
    await first.waitForTimeout(TOO_SOON)
    await choose(first, 'A')
    await expect(first.getByTestId('notice')).toContainText('Sent: A on Q-1.')
    expect(answers(point.slug)).toEqual(['A', 'B', 'A'])

    const slug = session(`Verdicts ${windows}`)
    agent('say', '--session', slug, '--proposal', 'Change the title', 'A shorter one.')
    for (const p of both) {
      await p.unrouteAll({ behavior: 'ignoreErrors' })
      await p.goto(`/sessions/${slug}`)
      await expect(p.getByTestId('accept').first()).toBeEnabled()
      await quick(p)
    }
    const press = (p: Page, name: string) => p.locator(`[data-signs="${name}"]`).first().click()
    await lost(first, () => press(first, 'accept'), first.getByTestId('notice'))
    await press(other, 'not-now')
    await expect(other.getByTestId('notice')).toHaveText('Sent to the agent.')
    await first.waitForTimeout(TOO_SOON)
    await press(first, 'accept')
    await expect(first.getByTestId('notice')).toHaveText('Accepted. The agent makes the change.')
    const verdicts = (JSON.parse(agent('inbox', '--session', slug)) as { messages: { verdict: string }[] }).messages.map(m => m.verdict)
    expect(verdicts).toEqual(['accept', 'not_now', 'accept'])
    for (const p of both) await p.context().close()
  })
}

test('"Confirm all" again after a lost answer says that they are confirmed', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Confirmed before')
  const file = join(desk.dir, 'before.json')
  const three = [1, 2, 3].map(n => ({ kind: 'functional', origin: 'ticket', text: `Sentence ${n}.` }))
  writeFileSync(file, JSON.stringify({ requirements: three }))
  agent('import', '--session', slug, '--file', file)
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('review-all').click()
  await page.waitForTimeout(READ)
  await lost(page, () => page.getByTestId('confirm-all').click(), page.getByTestId('notice'))
  await page.getByTestId('confirm-all').click()
  await expect(page.getByTestId('notice')).toHaveText('All 3 are confirmed. They already were before this press.')
  await page.context().close()

  // On an area's page the list is read again, and has nothing left to press.
  const area = await developerPage(browser)
  agent('project', 'new', 'before', '--title', 'Before', '--spec', 'A spec', '--scope', 'One page')
  const at = JSON.parse(agent('session', 'new', '--title', 'Batch', '--project', 'before', '--area', 'batch', '--source-text', 'An area.')).slug
  const keyed = [...three, { ...three[0]!, text: 'Said in other words.' }].map((r, i) => ({ ...r, key: `B:${i + 1}`, spec_kind: 'fr', spec_text: `Sentence ${i + 1}.` }))
  writeFileSync(file, JSON.stringify({ requirements: keyed }))
  agent('import', '--session', at, '--file', file)
  await area.goto('/projects/before/areas/batch')
  await area.getByTestId('open-batch').click()
  await expect(area.getByTestId('batch-go')).toHaveText('Confirm 3 as written')
  await area.waitForTimeout(READ)
  await loseAnswer(area)
  await area.getByTestId('batch-go').click()
  await expect(area.getByTestId('batch-go')).toHaveCount(0)
  await expect(area.getByRole('status')).toHaveText('All 3 are confirmed.')
  await area.context().close()
})

test('an answer that got lost: a reply to a proposal', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Lost reply')
  agent('say', '--session', slug, '--proposal', 'Change the title', 'A shorter one.')
  await page.goto(`/sessions/${slug}`)
  // Only once it is there: a page that has not read the desk yet would never show it.
  await expect(page.getByTestId('accept').first()).toBeEnabled()
  await page.route('**/api/sessions/*/desk', r => r.abort())
  await twice(page, () => page.getByTestId('accept').first().click(), page.getByTestId('notice'))
  expect(JSON.parse(agent('inbox', '--session', slug)).messages).toHaveLength(1)
  await page.context().close()
})

test('an answer that got lost: an option chosen, and a write-up sent back', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = 'dev-4272-kitchen-orders-as-a-list-of-cards'
  const notice = page.getByTestId('notice')
  const sent = () => inbox(slug).length
  sent()
  await page.goto(`/sessions/${slug}?view=conversation&point=Q-3`)
  await expect(page.locator('[data-choose="Q-3:B"]')).toBeEnabled()
  // The page would read that it is chosen, and take the button away: the reader is quicker here.
  await page.route('**/api/sessions/*/desk', r => r.abort())
  await twice(page, () => page.locator('[data-choose="Q-3:B"]').click(), notice)
  expect(sent()).toBe(1)
  agent('decision', 'add', '--session', slug, '--title', 'How Accept reaches the kitchen', '--resolves', 'Q-3',
    '--chosen', 'B: The tablet sends "accept this order"', '--rejected', 'A: A plain button press :: a stale tap', '--req', 'R-8')
  await page.unrouteAll()

  await page.goto(`/sessions/${slug}`)
  await page.locator('[data-not-why="D-5"]').first().click()
  const note = page.getByTestId('not-why-note').first()
  await note.fill('It was about safety.')
  await page.route('**/api/sessions/*/desk', r => r.abort())
  await twice(page, () => page.getByTestId('not-why-send').first().click(), notice, note)
  expect(sent()).toBe(1)
  await page.context().close()
})

test('an answer that got lost: a question raised, an item sent back, a question answered', async ({ browser }) => {
  const page = await developerPage(browser)
  agent('project', 'new', 'stopped', '--title', 'Stopped')
  const slug = JSON.parse(agent('session', 'new', '--title', 'Lost', '--project', 'stopped', '--area', 'lost', '--source-text', 'An area.')).slug
  const file = join(desk.dir, 'lost.json')
  writeFileSync(file, JSON.stringify({ requirements: [1, 2].map(n => ({ kind: 'functional', origin: 'ticket', key: `ST:${n}`, spec_kind: 'fr', spec_text: `Sentence ${n}.`, text: `Sentence ${n}.` })) }))
  agent('import', '--session', slug, '--file', file)
  const said = page.getByRole('status')
  await page.goto('/projects/stopped/areas/lost')

  await page.getByTestId('raise').click()
  await page.getByTestId('raise-text').fill('Who decides?')
  await page.getByTestId('raise-owner').fill('e2e-developer')
  await lost(page, () => page.getByTestId('raise-go').click(), said, page.getByTestId('raise-text'))
  await page.getByTestId('raise-go').click()
  await asked(page, said, page.getByTestId('raise-text'), 'Who decides?')
  await page.getByTestId('once-is-enough').click()
  await expect(page.getByTestId('raise-text')).toHaveCount(0)
  await page.unrouteAll()

  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill('Too long.')
  const back = page.getByTestId('send-back-note')
  await lost(page, () => page.getByTestId('send-back-go').click(), said, back)
  await page.getByTestId('send-back-go').click()
  await asked(page, said, back, 'Too long.')
  expect(inbox(slug)).toHaveLength(1)
  // The question is about these words on this item: not about the same ones in the other form.
  await page.getByTestId('raise').click()
  await page.getByTestId('raise-text').fill('Too long.')
  await expect(page.getByTestId('ask-again')).toHaveCount(0)
  await page.getByTestId('send-back').click()
  await expect(back).toHaveValue('Too long.')
  await page.waitForTimeout(TOO_SOON)
  await page.getByTestId('send-back-go').click()
  await asked(page, said, back, 'Too long.')
  await page.getByTestId('send-again').click()
  await expect(said).toContainText('back to the lost agent. It stays here until rewritten.')
  expect(inbox(slug)).toHaveLength(1)
  await page.unrouteAll()

  await page.goto('/projects/stopped/blockers')
  await expect(page.locator('[data-answer]')).toHaveCount(1)
  await page.locator('[data-answer="LOST-Q1"]').click()
  await page.locator('[data-answer-text="LOST-Q1"]').fill('We do.')
  // The page would read that it is answered, and take the form away: the reader is quicker here.
  await page.route('**/api/projects/stopped', r => r.abort())
  await twice(page, () => page.locator('[data-answer-go="LOST-Q1"]').click(), said, page.locator('[data-answer-text="LOST-Q1"]'))
  await page.context().close()
})

test('a page that gets no answer says so, and shows the desk again when it answers', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.goto('/')
  await expect(page.getByTestId('page-error')).toHaveCount(0)
  desk.child!.kill('SIGSTOP')
  try {
    await expect(page.getByText('The desk did not answer within 10 seconds')).toBeVisible({ timeout: 20_000 })
  }
  finally {
    desk.child!.kill('SIGCONT')
  }
  await expect(page.getByText('The desk did not answer within 10 seconds')).toHaveCount(0)
  await page.context().close()
})
