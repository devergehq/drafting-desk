import { execFileSync, spawn } from 'node:child_process'
import type { ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync } from 'node:fs'
import { createServer } from 'node:net'
import type { Server } from 'node:net'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

import { expect, test } from '@playwright/test'
import type { Page } from '@playwright/test'

import { env } from './env.mjs'
import { TOKEN } from './playwright.config'

// The dashboard as the Millryte app runs it, with this test playing the app: it opens the
// port on both loopback addresses, hands them over, and talks to the desk's standard input.

const bin = resolve(import.meta.dirname, '../../target/debug/drafting-desk')
const db = join(mkdtempSync(join(tmpdir(), 'drafting-desk-app-')), 'desk.db')
const desk = (...args: string[]) => JSON.parse(execFileSync(bin, ['--db', db, ...args], { encoding: 'utf8', env: env(dirname(db)) }))

let child: ChildProcess
let port = 0
let slug = ''
// A copy in safe mode has a name of its own.
const own = () => `http://dd-e2e.localhost:${port}`
const say = (line: object) => child.stdin!.write(`${JSON.stringify(line)}\n`)

async function listen(host: string, on: number): Promise<Server> {
  const s = createServer().listen(on, host)
  await once(s, 'listening')
  return s
}
async function health(page: Page) {
  return (await page.request.get(`${own()}/health`)).json()
}

test.beforeAll(async () => {
  slug = desk('session', 'new', '--title', 'Run by the app', '--source-text', 'Invented for this test.').slug
  desk('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'The page keeps what was typed')
  desk('say', '--session', slug, '--proposal', 'Change the title', 'A shorter one.')
  const v4 = await listen('127.0.0.1', 0)
  port = (v4.address() as { port: number }).port
  const v6 = await listen('::1', port)
  const fd = (s: Server) => (s as unknown as { _handle: { fd: number } })._handle.fd
  child = spawn(bin, ['serve', '--from-app'], {
    stdio: ['pipe', 'inherit', 'inherit', fd(v4), fd(v6)],
    env: { ...env(dirname(db)), DRAFTING_DESK_DB: db, DRAFTING_DESK_E2E_TOKEN: TOKEN, MILLRYTE_SAFE_MODE: '1' },
  })
  // The desk has its own copies. Closed here, so that this program answers none of its visitors.
  v4.close()
  v6.close()
  say({ agreement: 1, ports: [3, 4], address: own(), hostname: null, changes: true, end_sign_ins: false })
})
test.afterAll(async () => {
  if (child.exitCode !== null) return
  child.stdin!.end()
  const [code] = await once(child, 'exit')
  expect(code).toBe(0)
})

test.describe.serial('run by the app', () => {
  test('a page left open is not use, and a click is', async ({ page }) => {
    await page.goto(`http://127.0.0.1:${port}/sessions/${slug}`)
    await expect(page).toHaveURL(`${own()}/sessions/${slug}`)
    await expect(page.getByTestId('who')).toContainText('Read-only')
    await expect(page.getByTestId('who').locator('.tag')).toHaveAttribute('title', /click Drafting Desk in the Millryte menu/)
    // Longer than the page's own timers.
    const asked = page.waitForResponse(/\/desk$/, { timeout: 15_000 })
    await asked
    await page.waitForResponse(/\/desk$/, { timeout: 15_000 })
    expect((await health(page)).last_use).toBeNull()
    await page.getByTestId('view-conversation').click()
    await expect.poll(async () => (await health(page)).last_use).not.toBeNull()
    expect((await health(page)).unsent).toBe(false)
  })

  test('while the app updates, the page keeps what was typed and says why', async ({ page }) => {
    await page.clock.install()
    await page.goto(`${own()}/#auth=${TOKEN}`)
    await expect(page.getByTestId('who')).toContainText('Signed in')
    await page.goto(`${own()}/sessions/${slug}`)
    const box = page.getByTestId('composer')
    await box.focus()
    await page.keyboard.type('Half a thought')
    await expect.poll(async () => (await health(page)).unsent).toBe(true)

    say({ changes: false })
    await expect.poll(async () => (await health(page)).changes).toBe(false)
    await page.getByTestId('send').click()
    await expect(page.getByTestId('notice')).toHaveText('Nothing was saved: updating, try again in a moment')
    await expect(box).toHaveValue('Half a thought')

    // The other forms on this page keep theirs too.
    await page.getByRole('button', { name: 'Change it' }).click()
    const change = page.getByLabel('What should change?')
    await change.fill('Shorter still')
    // A form takes its first press half a second after it opened.
    await expect(page.locator('[data-signs="change"]')).toBeEnabled()
    const refused = page.waitForResponse(/\/reply$/)
    await change.press('Enter')
    expect((await refused).status()).toBe(503)
    // The page has dealt with the answer once its buttons work again.
    await expect(page.getByTestId('accept')).toBeEnabled()
    await expect(change).toHaveValue('Shorter still')
    await page.getByRole('button', { name: 'Change it' }).click()

    say({ changes: true })
    await expect.poll(async () => (await health(page)).changes).toBe(true)
    await page.getByTestId('send').click()
    await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
    await expect(box).toHaveValue('')
    await expect.poll(async () => (await health(page)).unsent).toBe(false)

    // Text begun inside the minute since the last report is reported when it is over.
    await box.focus()
    await page.keyboard.type('Another')
    await page.clock.runFor(30_000)
    expect((await health(page)).unsent).toBe(false)
    await page.clock.runFor(31_000)
    await expect.poll(async () => (await health(page)).unsent).toBe(true)
    // The page is gone, and the text is kept for the next one: nothing on a page is unsent.
    await page.goto('about:blank')
    await expect.poll(async () => (await health(page)).unsent).toBe(false)
  })
})
