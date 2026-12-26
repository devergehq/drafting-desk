import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'

// An answer given in the conversation (DEV-1754): the agent notes it, and it counts once the
// developer says yes to it on the desk.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'heard' })

const SOON = { timeout: 15_000 }
interface Q { state: string, content_hash: string, heard: { id: number } | null, answer: { option: string } | null }
const q1 = (slug: string) => (JSON.parse(agent('session', 'desk', slug)) as { points: Q[] }).points[0]!
const hear = (slug: string, option: string, said: string) => agent('point', 'heard', '--session', slug, 'Q-1', '--option', option, '--said', said)

async function asked(page: Page, name: string): Promise<string> {
  const slug = JSON.parse(agent('session', 'new', '--title', `Tram stops ${name}`, '--source-text', 'New stops.')).slug as string
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Every stop has a roof')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1', '--title', 'The roof', '--question', 'Which roof?', '--option', 'A: Glass', '--option', 'B: Steel', '--req', 'R-1')
  return slug
}
const talk = (slug: string) => `/sessions/${slug}?view=conversation&point=Q-1`
const thread = (page: Page) => page.locator('[data-thread="Q-1"]')

test('an answer from the conversation waits for the developer, and a yes makes it theirs', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await asked(page, 'yes')
  await page.goto(talk(slug))
  await expect(thread(page).getByTestId('heard')).toHaveCount(0)
  hear(slug, 'B', 'The **steel** one.')
  const note = thread(page).getByTestId('heard')
  await expect(note).toContainText('Said in the conversation', SOON)
  await expect(note.getByTestId('heard-text')).toHaveText('The agent noted that you chose B: Steel. It counts once you confirm it.')
  await expect(note.getByTestId('heard-words')).toHaveText('The agent noted: “The steel one.”')
  // Still a question for the developer, who can choose another option as before.
  expect(q1(slug).state).toBe('open')
  await expect(page.locator('[data-choose="Q-1:A"]')).toBeVisible()
  const [yes, no] = [note.getByTestId('heard-yes'), note.getByTestId('heard-no')]
  await expect(yes).toHaveText('✓ Yes, I chose B')
  await expect(no).toHaveText('No, that\'s not my answer')
  await page.waitForTimeout(READ)
  for (const b of [yes, no]) await expect(b).not.toHaveAttribute('aria-disabled', 'true')
  const look = (b: typeof yes) => b.evaluate((e) => { const s = getComputedStyle(e); return [s.color, s.backgroundColor, s.borderColor, s.fontWeight, s.fontSize, s.opacity] })
  expect(await look(yes)).toEqual(await look(no))
  await yes.click()
  await expect(page.getByTestId('notice')).toContainText('Sent: B on Q-1.')
  await expect(note).toHaveCount(0)
  await expect(thread(page).getByTestId('answered')).toHaveText('You chose B. Said in the conversation.')
  expect(q1(slug)).toMatchObject({ state: 'answered', answer: { option: 'B' } })
  await page.context().close()
})

test('a no opens the question again and tells the agent, and the next note needs one press', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await asked(page, 'no')
  hear(slug, 'B', 'Steel.')
  await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
  const note = page.locator('[data-option-table="Q-1"]').getByTestId('heard')
  await page.waitForTimeout(READ)
  await note.getByTestId('heard-no').click()
  await expect(page.getByTestId('notice')).toContainText('Q-1 is open again. The agent is told.')
  await expect(note).toHaveCount(0)
  expect(q1(slug)).toMatchObject({ state: 'open', heard: null, answer: null })
  expect(agent('inbox', '--session', slug)).toContain('I did not choose B on Q-1. It is open again.')
  hear(slug, 'A', 'Glass, I said.')
  await expect(note.getByTestId('heard-yes')).toHaveText('✓ Yes, I chose A', SOON)
  await expect(note.getByTestId('changed-note')).toHaveCount(0)
  await page.waitForTimeout(READ)
  await note.getByTestId('heard-yes').click()
  await expect.poll(() => q1(slug).answer?.option).toBe('A')
  await page.context().close()
})

test('a note that changed while the reader looked at it: the press does nothing and says so', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = await asked(page, 'changed')
  hear(slug, 'B', 'Steel.')
  await page.goto(talk(slug))
  const note = thread(page).getByTestId('heard')
  await expect(note.getByTestId('heard-yes')).toHaveText('✓ Yes, I chose B')
  await page.waitForTimeout(READ)
  hear(slug, 'A', 'No, glass.')
  await expect(note.getByTestId('heard-yes')).toHaveText('✓ Yes, I chose A', SOON)
  await expect(note.getByTestId('changed-note')).toContainText('The agent\'s note on Q-1 was changed')
  await page.waitForTimeout(READ)
  await note.getByTestId('heard-yes').click()
  await expect(page.getByTestId('notice')).toContainText('was changed')
  expect(q1(slug).state).toBe('open')
  await page.waitForTimeout(READ)
  await note.getByTestId('heard-yes').click()
  await expect.poll(() => q1(slug).answer?.option).toBe('A')
  await page.context().close()
})

test('somebody who is not signed in sees the note without its buttons', async ({ browser }) => {
  const page = await (await browser.newContext()).newPage()
  const slug = await asked(page, 'visitor')
  hear(slug, 'B', 'Steel.')
  await page.goto(`${desk.url}${talk(slug)}`)
  await expect(thread(page).getByTestId('heard-text')).toBeVisible()
  await expect(thread(page).getByTestId('heard-yes')).toHaveCount(0)
  await page.context().close()
})
