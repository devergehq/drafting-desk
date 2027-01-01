import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { agent, desk, developerPage, expect, test } from './desk'

// A sheet is one write-up, on one page of the workbook. The review of an area shows the same sheets.
test.use({ store: 'sheets' })

const TABLE = 'What ships.\n\n| Part | When |\n|---|---|\n| **Oven** | March |\n'
function area(name: string, sheets: number): string {
  const project = `sheets-${test.info().project.name}`
  try { agent('project', 'new', project, '--title', 'Sheets') }
  catch (e) { if (!String(e).includes('exists')) throw e }
  const slug = JSON.parse(agent('session', 'new', '--title', `Sheets ${name}`, '--project', project, '--area', name, '--source-text', 'An area.')).slug
  const f = join(desk.dir, `${project}-${name}.json`)
  writeFileSync(f, JSON.stringify({
    requirements: [{ kind: 'functional', origin: 'agent', text: 'Bread is ready at six.' }],
    sheets: Array.from({ length: sheets }, (_, n) => ({ kind: 'other', title: `Part ${n + 1}`, body: `${TABLE}\nEnd of ${n + 1}.`, section: 'delivery', req: ['R-1'] })),
  }))
  agent('import', '--session', slug, '--file', f)
  return slug
}

test('the review of an area draws the tables of a sheet, and says on which page it lives', async ({ browser }) => {
  const page = await developerPage(browser)
  area('tables', 1)
  await page.goto(`/projects/sheets-${test.info().project.name}/areas/tables?item=S-1`)
  const detail = page.locator('[data-detail="S-1"]')
  await expect(detail.locator('table td').first()).toHaveText('Oven')
  await expect(detail).not.toContainText('|---|')
  await expect(page.locator('[data-item="S-1"]')).toContainText('Delivery page')
  await detail.getByTestId('sheet-page').click()
  await expect(page.locator('[data-page="delivery"] [data-ref="S-1"] table')).toBeVisible()
  await page.context().close()
})

test('a page with many sheets begins as a list, with the withdrawn one last, and each opens by itself', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('many', 5)
  agent('withdraw', '--session', slug, '--reason', 'Not needed.', 'S-2')
  await page.goto(`/sessions/${slug}?view=workbook&section=delivery`)
  const cards = page.locator('[data-page="delivery"] article[data-ref]')
  await expect(cards).toHaveCount(5)
  expect(await cards.evaluateAll(all => all.map(e => e.getAttribute('data-ref')))).toEqual(['S-1', 'S-3', 'S-4', 'S-5', 'S-2'])
  await expect(page.getByTestId('sheet-bar')).toContainText('4 sheets, and 1 withdrawn or replaced.')
  await expect(page.locator('[data-page="delivery"] table')).toHaveCount(0)
  // Closed, nobody has its words before them: there is nothing to confirm with.
  await expect(page.locator('[data-confirm]')).toHaveCount(0)
  await page.locator('[data-fold="S-4"]').click()
  await expect(cards.nth(2)).toContainText('End of 4.')
  await expect(page.locator('[data-page="delivery"] table')).toHaveCount(1)
  await expect(page.locator('[data-confirm="S-4"]')).toHaveCount(1)
  // It stays open when the reader goes to another page and back.
  await page.getByTestId('sections').getByText('Data', { exact: true }).click()
  await expect(page.locator('[data-page="data"]')).toBeVisible()
  await page.goBack()
  await expect(cards.nth(2)).toContainText('End of 4.')
  await page.getByTestId('fold-all').click()
  await expect(page.locator('[data-page="delivery"] table')).toHaveCount(5)
  await page.getByTestId('fold-all').click()
  await expect(page.locator('[data-page="delivery"] table')).toHaveCount(0)
  await page.context().close()
})

test('a few sheets begin open, and one that is asked for by name opens', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.goto(`/sessions/${area('few', 2)}?view=workbook&section=delivery`)
  await expect(page.locator('[data-page="delivery"] table')).toHaveCount(2)
  const slug = area('named', 5)
  await page.goto(`/sessions/${slug}`)
  await page.getByTestId('review-all').first().click()
  await page.locator('[data-review-go="S-3"]').click()
  await expect(page.locator('[data-page="delivery"] [data-ref="S-3"]')).toContainText('End of 3.')
  await expect(page.locator('[data-page="delivery"] table')).toHaveCount(1)
  await page.context().close()
})
