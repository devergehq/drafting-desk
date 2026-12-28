import type { Page } from '@playwright/test'

import { agent, developerPage, expect, test } from './desk'
import { PROJECT } from './project.mjs'

// A ruling or an answer that an agent brought in is never shown like one the user gave here.
test.use({ store: 'brought-in' })

const P = `/projects/${PROJECT}`
const picture = (page: Page, name: string) => process.env.PICTURES ? page.screenshot({ path: `${process.env.PICTURES}/${name}.png`, fullPage: true }) : null
const set = (ref: string, ...more: string[]) => agent('question', 'set', ref, '--project', PROJECT, ...more)

test('what an agent brings in says so wherever it is read, with its source', async ({ browser }) => {
  set('TQ-D3', '--state', 'answered', '--answer', 'Push them.', '--answered-by', 'Tech lead', '--answered-on', '2026-12-14')
  const page = await developerPage(browser)

  await page.goto(`${P}/blockers`)
  const left = page.getByTestId('brought-in')
  await expect(left.locator('li')).toHaveCount(1)
  const answer = left.locator('[data-question="TQ-D3"]')
  await expect(answer).toContainText('Push them.')
  await expect(answer).toContainText('the agent says: Tech lead, 2026-12-14')
  await expect(answer.locator('[data-came-in="agent"]')).toHaveText('brought in by an agentno source given')
  await picture(page, 'blockers')

  // Answered here: it is the user's, and the agent's list stays as it is.
  await page.locator('[data-answer="STOPS-Q1"]').click()
  await page.locator('[data-answer-text="STOPS-Q1"]').fill('RUL-98 wins.')
  await page.locator('[data-answer-go="STOPS-Q1"]').click()
  await expect(page.locator('[data-test="mine"] [data-question="STOPS-Q1"]')).toHaveCount(0)
  await expect(left.locator('li')).toHaveCount(1)

  await page.goto(`${P}/registers?tab=rulings`)
  const theirs = page.locator('[data-ruling="RUL-98"]')
  await expect(theirs).toContainText('the agent says: Product owner')
  await expect(theirs.locator('[data-came-in="agent"]').getByRole('link', { name: 'source' })).toHaveAttribute('href', 'https://example.com/RUL-98')
  const mine = page.locator('[data-ruling="STOPS-Q1"]')
  await expect(mine.locator('[data-came-in="page"]')).toHaveText('answered on the page')
  await expect(mine).not.toContainText('the agent says')
  await picture(page, 'rulings')

  await page.goto(`${P}/registers?tab=questions`)
  await expect(page.locator('[data-question="TQ-D3"]')).toContainText('the agent says: Tech lead')
  await expect(page.locator('[data-question="TQ-D3"] [data-came-in="agent"]')).toBeVisible()
  await expect(page.locator('[data-question="STOPS-Q1"] [data-came-in="page"]')).toBeVisible()
  await picture(page, 'questions')

  // A list to read, and no problem: neither the summary nor the count of the tab has it.
  await page.goto(`${P}/registers?tab=check`)
  await expect(page.locator('[data-check="brought_in"] li')).toHaveText([
    'ruling RUL-98 · the agent says: Product owner · https://example.com/RUL-98',
    'question TQ-D3 · the agent says: Tech lead · no source given',
  ])

  // Beside the button that confirms what the ruling varied.
  await page.goto(`${P}/areas/stops?pass=varied`)
  const why = page.locator('[data-detail="R-1"] [data-test="ruling"]')
  await expect(why).toContainText('the agent says: Product owner')
  await expect(why.locator('[data-came-in="agent"]')).toBeVisible()
  await picture(page, 'area')
})
