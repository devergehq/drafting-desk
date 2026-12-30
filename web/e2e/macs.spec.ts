import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Browser, Page } from '@playwright/test'

import { bin, desk, developerPage, env, expect, test } from './desk'

// Agents and pages on two joined Macs. The test sets what the Millryte app sets: `mac.json`, the
// caller of a command and the header of a page.
test.use({ store: 'macs' })

const caller = (call: number, more = {}) => ({
  format: 1, mac: '3'.repeat(64), mac_name: 'Laptop', here: false, project: 'bakery', workspace: '9f2c1a7b', session: null,
  agent: { floor: null, rulebook: null }, sign_off: false, call: call.toString(16).padStart(32, '0'), lost: [], ...more,
})
const picture = (page: Page, name: string) => process.env.PICTURES ? page.screenshot({ path: `${process.env.PICTURES}/${name}.png` }) : null

let calls = 0
/** A command from the laptop, in a folder of its own with the files it sent. */
function call(args: string[], files: Record<string, string | Buffer> = {}) {
  const cwd = mkdtempSync(join(desk.dir, 'call-'))
  for (const [name, body] of Object.entries(files)) writeFileSync(join(cwd, name), body)
  return { cwd, args: ['--db', desk.db, ...args], env: { ...env(), MILLRYTE_CALLER: JSON.stringify(caller(++calls)) } }
}
function laptop(args: string[], files: Record<string, string | Buffer> = {}) {
  const c = call(args, files)
  return JSON.parse(execFileSync(bin, c.args, { encoding: 'utf8', cwd: c.cwd, env: c.env }))
}
/** A signed-in page on the laptop. */
async function laptopPage(browser: Browser, sign_off: boolean): Promise<Page> {
  await (await developerPage(browser)).close()
  const who = JSON.stringify(caller(0, { project: null, workspace: null, sign_off }))
  const ctx = await browser.newContext({ baseURL: desk.url, storageState: desk.developer!, extraHTTPHeaders: { 'Millryte-Caller': who } })
  return ctx.newPage()
}

let slug = ''
test.beforeAll(() => {
  mkdirSync(join(desk.dir, '.millryte'), { recursive: true })
  writeFileSync(join(desk.dir, '.millryte/mac.json'), JSON.stringify({ format: 1, role: 'records', id: 'c'.repeat(64), name: 'Tower', macs: [] }))
  slug = laptop(['session', 'new', '--title', 'Oven times', '--source-text', 'x']).slug
  const on = ['--session', slug]
  laptop(['req', 'add', ...on, '--kind', 'criterion', '--origin', 'ticket', '--text', 'Bread at seven.'])
  laptop(['point', 'add', ...on, '--section', 'backend', '--label', '1', '--title', 'Clock', '--question', 'Which clock?', '--option', 'A: Wall', '--option', 'B: Oven', '--req', 'R-1'])
  laptop(['say', ...on, '--proposal', 'Two ovens', 'One is not enough.'])
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64')
  laptop(['figure', 'add', ...on, '--section', 'frontend', '--title', 'The oven', '--png', 'oven.png'], { 'oven.png': png })
  laptop(['sheet', 'add', ...on, '--kind', 'workflow', '--section', 'workflows', '--title', 'A loaf', '--mermaid-file', 'loaf.mmd', '--req', 'R-1'], { 'loaf.mmd': 'flowchart LR\n  dough --> bread' })
})

test('the page shows the agent and the Mac of what was sent, with its pictures and drawings', async ({ browser }) => {
  const page = await developerPage(browser)
  await page.goto(`/sessions/${slug}?view=workbook&section=frontend`)
  const frame = page.locator('[data-ref="F-1"]')
  await expect(frame.getByTestId('written-by')).toHaveText('by bakery/9f2c1a7b on Laptop')
  await expect.poll(() => frame.locator('img').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1)
  await page.goto(`/sessions/${slug}?view=workbook&section=workflows`)
  const sheet = page.locator('[data-ref="S-1"]')
  await expect(sheet.getByTestId('mermaid').locator('svg')).toContainText('dough')
  await expect(sheet.getByTestId('written-by')).toHaveText('by bakery/9f2c1a7b on Laptop')
  await picture(page, 'macs-sheet')
})

test('a Mac without the right can write, is told why it cannot decide, and its words are no approval', async ({ browser }) => {
  const page = await laptopPage(browser, false)
  await page.goto(`/sessions/${slug}`)
  await expect(page.getByTestId('who')).toContainText('No sign-off on this Mac')
  const proposal = page.getByTestId('proposal')
  await expect(proposal.getByTestId('no-sign-off')).toContainText('Laptop may not confirm, choose or answer. You can allow that in Millryte on Tower, the Mac with the records.')
  for (const id of ['accept', 'close-open', 'choose-confirm', 'review-all']) await expect(page.getByTestId(id)).toHaveCount(0)
  await page.getByTestId('composer').fill('Yes, do it')
  await page.getByTestId('send').click()
  await expect(page.getByTestId('from-mac')).toHaveText(' · from Laptop, no approval')
  await picture(page, 'macs-no-right')
  const got = laptop(['inbox', '--session', slug]).messages
  expect(got).toHaveLength(1)
  expect(got[0]).toMatchObject({ body: 'Yes, do it', mac_name: 'Laptop', approval: false })
})

test('a Mac with the right decides as the Mac with the records does', async ({ browser }) => {
  const page = await laptopPage(browser, true)
  await page.goto(`/sessions/${slug}`)
  await expect(page.getByTestId('who')).toContainText('Signed in')
  await expect(page.getByTestId('no-sign-off')).toHaveCount(0)
  await page.getByTestId('accept').click()
  await expect(page.getByTestId('proposal')).toContainText('from Laptop')
  await expect(page.getByTestId('proposal')).not.toContainText('no approval')
})

test('it says who listens while they do, and a message reaches them once', async ({ browser }) => {
  laptop(['inbox', '--session', slug])
  const page = await developerPage(browser)
  await page.goto(`/sessions/${slug}`)
  await expect(page.getByTestId('activity')).toBeVisible()
  await expect(page.getByTestId('listening-on')).toHaveCount(0)
  const c = call(['inbox', '--session', slug, '--wait'])
  const child = spawn(bin, c.args, { cwd: c.cwd, env: c.env, stdio: ['ignore', 'pipe', 'inherit'] })
  let out = ''
  child.stdout.on('data', (d) => { out += d })
  const gone = once(child, 'exit')
  await expect(page.getByTestId('listening-on')).toHaveText('Laptop')
  await picture(page, 'macs-listening')
  await page.getByTestId('composer').fill('Seven it is')
  await page.getByTestId('send').click()
  expect((await gone)[0]).toBe(0)
  expect(JSON.parse(out).messages.map((m: { body: string }) => m.body)).toEqual(['Seven it is'])
  await expect(page.getByTestId('listening-on')).toHaveCount(0)
  expect(laptop(['inbox', '--session', slug]).messages).toEqual([])
})
