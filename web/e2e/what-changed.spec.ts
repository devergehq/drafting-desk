import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'

// At the top of an item that changed: what changed since the developer last acted on it, and why.
test.describe.configure({ mode: 'parallel' })
test.use({ store: 'what-changed' })

const project = () => `what-${test.info().project.name}`
test.beforeAll(() => {
  try { agent('project', 'new', project(), '--title', 'What changed') }
  catch (e) { if (!String(e).includes('exists')) throw e }
})
const file = (name: string, text: string) => {
  const f = join(desk.dir, `${project()}-${name}`)
  writeFileSync(f, text)
  return f
}
function area(name: string): string {
  const slug = JSON.parse(agent('session', 'new', '--title', `What ${name}`, '--project', project(), '--area', name, '--source-text', 'An area.')).slug
  agent('import', '--session', slug, '--file', file(`${name}.json`, JSON.stringify({
    requirements: [{ kind: 'functional', origin: 'agent', text: 'Bread is ready at six.' }],
    decisions: [{ title: 'Oven', context: 'It is old.', chosen: { label: 'gas', summary: 'Rounded at B1 to B6.' }, rejected: [{ label: 'wood', reason: 'slow' }], req: ['R-1'] }],
    sheets: [{ kind: 'sequence', title: 'The morning', body: 'The baker bakes.', mermaid: 'flowchart LR\n  Bake --> Sell', req: ['R-1'] }],
  })))
  return slug
}
const url = (name: string) => `/projects/${project()}/areas/${name}`
const detail = (page: Page, ref: string) => page.locator(`[data-detail="${ref}"]`)
const status = (slug: string, ref: string) => {
  const p = JSON.parse(agent('session', 'show', slug))
  return [...p.requirements, ...p.sheets, ...p.decisions].find((i: { ref: string }) => i.ref === ref).status
}
const redraw = (slug: string, name: string, body = 'The baker bakes and cools.') => agent(
  'sheet', 'revise', '--session', slug, 'S-1', '--reason', 'Cooling was missing.',
  '--body-file', file(`${name}.md`, body), '--mermaid-file', file(`${name}.mmd`, 'flowchart LR\n  Bake --> Cool --> Sell'),
)
async function go(page: Page, name: string, pass: string, ref: string) {
  await page.goto(`${url(name)}?pass=${pass}&item=${ref}`)
  await expect(detail(page, ref)).toBeVisible()
}

test('a sheet that was sent back shows both drawings, the changed words, why, and the agent\'s answer, also after a reload', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('sent')
  await go(page, 'sent', 'sheets', 'S-1')
  const what = detail(page, 'S-1').getByTestId('what-changed')
  await expect(what).toHaveCount(0)
  await page.getByTestId('send-back').click()
  await page.getByTestId('send-back-note').fill('Where does it cool?')
  await page.waitForTimeout(READ)
  await page.getByTestId('send-back-go').click()
  await expect(page.getByRole('status')).toContainText('Sent S-1 back')
  redraw(slug, 'sent')
  agent('say', '--session', slug, '--ref', 'S-1', 'I added the cooling.')
  await page.goto(`${url('sent')}?item=S-1`)
  await expect(what.getByTestId('what-since')).toContainText('Changed since you sent it back on')
  await expect(what.getByTestId('what-why')).toHaveText('Cooling was missing.')
  await expect(what.getByTestId('what-drawings').locator('svg')).toHaveCount(2)
  await expect(what.locator('ins')).toContainText('and cools')
  await what.getByTestId('what-reply').locator('summary').click()
  await expect(what.getByTestId('what-reply')).toContainText('I added the cooling.')
  await what.getByTestId('what-asked').locator('summary').click()
  await expect(what.getByTestId('what-asked')).toContainText('Where does it cool?')
  await expect(what.getByTestId('what-asked')).not.toContainText('Sent back from review')
  await page.context().close()
})

test('a decision in the place of another names it, says why, and marks what differs', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('replaced')
  agent('decision', 'add', '--session', slug, '--title', 'Oven', '--context', 'It is old.', '--chosen', 'gas: Rounded at B1 to B5.', '--rejected', 'wood :: slow', '--req', 'R-1', '--supersedes', 'D-1', '--reason', 'B6 is gone.')
  await page.goto(`${url('replaced')}?item=D-2`)
  const what = detail(page, 'D-2').getByTestId('what-changed')
  await expect(what.getByTestId('what-since')).toHaveText('Takes the place of D-1, which you had not confirmed')
  await expect(what.getByTestId('what-why')).toHaveText('B6 is gone.')
  await expect(what.locator('del')).toHaveText(['B6'])
  await expect(what.locator('ins')).toHaveText(['B5'])
  await expect(page.locator('[data-item="D-2"]')).toContainText('in place of D-1')
  // In the area's session too.
  await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=D-2`)
  await expect(detail(page, 'D-2').getByTestId('what-why')).toHaveText('B6 is gone.')
  await page.context().close()
})

test('the first press counts only once all of the change was on the screen, and never for one in front of the reader', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = area('press')
  const p = JSON.parse(agent('session', 'show', slug))
  const items = [{ ref: 'R-1', hash: p.requirements[0].content_hash }]
  expect((await page.request.post(`/api/sessions/${slug}/confirm`, { data: { items }, headers: { origin: desk.url } })).status()).toBe(200)
  await page.goto(`${url('press')}?item=S-1`)
  await expect(detail(page, 'S-1')).toBeVisible()
  await page.waitForTimeout(READ)
  await page.locator('[data-pass="rules"]').click()
  await expect(detail(page, 'D-1')).toBeVisible()
  // More than the screen is high.
  const read = page.waitForResponse(async r => r.url().endsWith(`/api/sessions/${slug}`) && (await r.text()).includes('Cooling was missing'), { timeout: 15_000 })
  redraw(slug, 'press', Array.from({ length: 120 }, (_, i) => `Line ${i} is new.\n`).join('\n'))
  await read
  await page.locator('[data-pass="sheets"]').click()
  const what = detail(page, 'S-1').getByTestId('what-changed')
  await expect(what.getByTestId('what-drawings').locator('svg')).toHaveCount(2)
  const note = page.getByTestId('changed-note')
  const since = 'S-1 was changed since you last looked at it. See all of what changed, at the top of it, then confirm.'
  await page.waitForTimeout(READ * 2)
  await expect(note).toHaveText(since)
  // Seen to its end, in steps: then the first press counts.
  const box = (await what.boundingBox())!
  const view = page.viewportSize()!.height
  for (let y = 0; y < box.y + box.height; y += view - 100) {
    await page.evaluate(to => window.scrollTo(0, to), y)
    await page.waitForTimeout(READ + 100)
  }
  await expect(note).toHaveCount(0)
  // In front of them: refused, although the panel is there.
  redraw(slug, 'press', 'Short again.')
  await expect(what).toContainText('Short again.', { timeout: 15_000 })
  await page.evaluate(() => window.scrollTo(0, 0))
  await page.waitForTimeout(READ * 2)
  await expect(note).toContainText('while you were looking at it. Read it again')
  await page.getByTestId('confirm').click()
  await expect(page.getByRole('status')).toContainText('while you were looking at it')
  expect(status(slug, 'S-1')).toBe('proposed')
  await page.waitForTimeout(READ)
  await page.getByTestId('confirm').click()
  await expect.poll(() => status(slug, 'S-1')).toBe('confirmed')
  await page.context().close()
})
