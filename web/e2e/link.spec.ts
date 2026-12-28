import { execFileSync, spawn } from 'node:child_process'
import type { ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync } from 'node:fs'
import { createServer as createHttp } from 'node:http'
import type { Server } from 'node:http'
import { createServer } from 'node:net'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

import { expect, test } from '@playwright/test'
import type { Page } from '@playwright/test'

import { env } from './env.mjs'
import { TOKEN } from './playwright.config'

// The sign-in link, with the page closed and already open. This file also runs in Safari's
// engine. Each test has a desk of its own, because a link works once: so they run side by side.
test.describe.configure({ mode: 'parallel' })

const bin = resolve(import.meta.dirname, '../../target/debug/drafting-desk')
const LINK = `#auth=${TOKEN}`

let db = ''
let slug = ''
let port = 0
let base = ''
let child: ChildProcess | undefined
let app: Server | undefined

async function start() {
  child = spawn(bin, ['--db', db, 'serve', '--port', String(port), '--no-open'], {
    stdio: 'ignore',
    env: { ...env(dirname(db)), DRAFTING_DESK_E2E_TOKEN: TOKEN },
  })
  await expect.poll(() => fetch(`${base}/health`).then(r => r.status, () => 0)).toBe(200)
}
async function stop() {
  if (!child || child.exitCode !== null || child.signalCode !== null) return
  const gone = once(child, 'exit')
  child.kill()
  await gone
}
/** The Millryte app, answering for a desk that is not running. */
async function answerForIt(words = 'Drafting Desk is not running. Start it from the Millryte menu.\n') {
  app = createHttp((_, res) => {
    res.writeHead(503, { 'content-type': 'text/plain; charset=utf-8', 'connection': 'close' })
    res.end(words)
  }).listen(port, '127.0.0.1')
  await once(app, 'listening')
}
async function stopAnswering() {
  const a = app
  app = undefined
  if (a) await new Promise(done => a.close(done))
}
/** What a person does with a link while the page is open: it goes in the address bar. */
const follow = (page: Page) => page.evaluate((link) => { location.hash = link }, LINK)
/** A mark that is gone if the page loads again. */
const mark = (page: Page) => page.evaluate(() => { (window as unknown as { kept: boolean }).kept = true })
const kept = (page: Page) => page.evaluate(() => (window as unknown as { kept?: boolean }).kept === true)
const who = (page: Page) => page.getByTestId('who')
const notice = (page: Page) => page.getByTestId('sign-in-notice')

test.beforeEach(async () => {
  db = join(mkdtempSync(join(tmpdir(), 'drafting-desk-link-')), 'desk.db')
  const desk = (...args: string[]) => JSON.parse(execFileSync(bin, ['--db', db, ...args], { encoding: 'utf8', env: env(dirname(db)) }))
  slug = desk('session', 'new', '--title', 'Opened by a link', '--source-text', 'Invented for this test.').slug
  desk('say', '--session', slug, '--proposal', 'Change the title', 'A shorter one.')
  const s = createServer().listen(0, '127.0.0.1')
  await once(s, 'listening')
  port = (s.address() as AddressInfo).port
  s.close()
  await once(s, 'close')
  base = `http://127.0.0.1:${port}`
  await start()
})
test.afterEach(async () => {
  await stopAnswering()
  await stop()
})

test('a link signs in on a page that was closed, and is never in the history', async ({ page }) => {
  await page.goto(`${base}/${LINK}`)
  await expect(who(page)).toContainText('Signed in')
  await expect(page).toHaveURL(`${base}/`)
  await expect(notice(page)).toBeHidden()
  await neverInHistory(page)
})

test('a link signs in on the open page, and is never in the history', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  await mark(page)
  await follow(page)
  await expect(who(page)).toContainText('Signed in')
  await expect(notice(page)).toContainText('You are signed in.')
  await expect(page).toHaveURL(`${base}/`)
  expect(await kept(page)).toBe(true)
  await notice(page).getByRole('button', { name: 'Close' }).click()
  await expect(notice(page)).toBeHidden()
  await neverInHistory(page)
})

/** Click through to a session, then go back over every step, reading what each one holds. */
async function neverInHistory(page: Page) {
  const here = () => page.evaluate(() => location.href + JSON.stringify(history.state))
  const seen = [await here()]
  await page.locator(`tr[data-slug="${slug}"]`).getByRole('link').click()
  await expect(page.getByTestId('composer')).toBeVisible()
  seen.push(await here())
  await page.goBack()
  await expect(page.getByTestId('session-search')).toBeVisible()
  seen.push(await here())
  // On the open page, the link made a step of its own.
  await page.goBack().catch(() => null)
  if (page.url().startsWith(base)) seen.push(await here())
  for (const s of seen) expect(s).not.toContain('auth')
}

test('what was typed stays when a link signs in on the open page', async ({ page, context }) => {
  // Signed in, and then the desk starts again: its sign-ins are gone, the typed text is not.
  await page.goto(`${base}/${LINK}`)
  await expect(who(page)).toContainText('Signed in')
  await page.goto(`${base}/sessions/${slug}`)
  await page.getByTestId('composer').fill('Half a thought')
  await page.getByRole('button', { name: 'Change it' }).click()
  const change = page.getByLabel('What should change?')
  await change.fill('Shorter still')

  await stop()
  await answerForIt()
  await expect(page.getByTestId('page-error')).toHaveText('Drafting Desk is not running. Start it from the Millryte menu.')
  await expect(page.getByTestId('composer')).toHaveValue('Half a thought')
  await expect(change).toHaveValue('Shorter still')
  // A link that comes now is told the same, and changes nothing.
  await follow(page)
  await expect(notice(page)).toContainText('Drafting Desk is not running. Start it from the Millryte menu.')
  await expect(change).toHaveValue('Shorter still')

  await stopAnswering()
  await start()
  await expect(page.getByTestId('page-error')).toBeHidden()
  await follow(page)
  await expect(notice(page)).toContainText('You are signed in.')
  await expect(page).toHaveURL(`${base}/sessions/${slug}`)
  await expect(page.getByTestId('composer')).toHaveValue('Half a thought')
  await expect(change).toHaveValue('Shorter still')
  await change.press('Enter')
  await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
  expect((await context.cookies()).length).toBeGreaterThan(0)
})

const USED = 'That sign-in link has been used or is not from this run of the server. Restart drafting-desk serve for a new one.'

test('a used link says so to whoever is not signed in', async ({ page, context }) => {
  await page.goto(`${base}/${LINK}`)
  await expect(who(page)).toContainText('Signed in')
  const cookies = await context.cookies()
  await context.clearCookies()
  // With the page open, and closed.
  await follow(page)
  await expect(notice(page)).toContainText(USED)
  await expect(notice(page).locator('code')).toHaveText('drafting-desk serve')
  await expect(who(page)).toContainText('Read-only')
  await expect(page).toHaveURL(`${base}/`)
  const second = await context.newPage()
  await second.goto(`${base}/${LINK}`)
  await expect(notice(second)).toContainText(USED)
  await expect(who(second)).toContainText('Read-only')
  // Signed in by another tab since: the words go.
  await context.addCookies(cookies)
  await second.evaluate(() => window.dispatchEvent(new Event('focus')))
  await expect(who(second)).toContainText('Signed in')
  await expect(notice(second)).toBeHidden()
})

test('a used link says nothing to whoever is signed in, and the sign-in stays', async ({ page, context }) => {
  await page.goto(`${base}/${LINK}`)
  await expect(who(page)).toContainText('Signed in')
  const refused = page.waitForResponse(/\/api\/auth$/)
  await follow(page)
  expect((await refused).status()).toBe(401)
  const second = await context.newPage()
  await second.goto(`${base}/${LINK}`)
  await expect(who(second)).toContainText('Signed in')
  // Longer than the page waits before it speaks.
  await page.waitForTimeout(2500)
  for (const p of [page, second]) {
    await expect(notice(p)).toBeHidden()
    await expect(who(p)).toContainText('Signed in')
    await expect(p).toHaveURL(`${base}/`)
  }
})

for (const open of [false, true]) {
  test(`one link in two tabs at the same moment signs both in, ${open ? 'open' : 'closed'} before`, async ({ page, context }) => {
    const tabs = [page, await context.newPage()]
    if (open) {
      for (const t of tabs) {
        await t.goto(`${base}/`)
        await expect(who(t)).toContainText('Read-only')
      }
    }
    const said: string[] = []
    const answers = tabs.map(t => t.waitForResponse(/\/api\/auth$/))
    await Promise.all(tabs.map(t => open ? follow(t) : t.goto(`${base}/${LINK}`)))
    expect((await Promise.all(answers)).map(r => r.status()).sort()).toEqual([200, 401])
    for (const t of tabs) await expect(who(t)).toContainText('Signed in')
    await page.waitForTimeout(2000)
    for (const t of tabs) {
      await expect(who(t)).toContainText('Signed in')
      said.push(...await notice(t).allInnerTexts())
    }
    expect(said.join()).not.toContain('has been used')
  })
}

test('a refused tab looks again before it says so: the other tab\'s cookie may be behind', async ({ page, context }) => {
  await page.goto(`${base}/${LINK}`)
  await expect(who(page)).toContainText('Signed in')
  const second = await context.newPage()
  let asked = 0
  await second.route('**/api/whoami', async (route) => {
    if (asked++ === 0) await route.fulfill({ json: { developer: false, name: 'e2e', app: false } })
    else await route.continue()
  })
  await second.goto(`${base}/${LINK}`)
  await expect(who(second)).toContainText('Signed in')
  await expect(notice(second)).toBeHidden()
})

test('the page says neither word before it knows who is signed in', async ({ page }) => {
  let answer = () => {}
  const held = new Promise<void>((done) => { answer = done })
  await page.route('**/api/whoami', async (route) => { await held; await route.continue() })
  await page.goto(`${base}/`)
  await expect(page.locator(`tr[data-slug="${slug}"]`)).toBeVisible()
  await expect(who(page)).toHaveText('')
  answer()
  await expect(who(page)).toContainText('Read-only')
})

test('a link that gets no answer says so', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  await stop()
  await follow(page)
  await expect(notice(page)).toContainText('The sign-in did not reach Drafting Desk. Open a new link.')
  await expect(page).toHaveURL(`${base}/`)
})

test('a link that is never answered says so too', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  // Frozen: macOS still takes the connection, and nothing comes back.
  child!.kill('SIGSTOP')
  try {
    await follow(page)
    await expect(notice(page)).toContainText('The sign-in did not reach Drafting Desk. Open a new link.')
  }
  finally {
    child!.kill('SIGCONT')
  }
})

test('a tab notices, when it is looked at, that another tab signed in', async ({ page, context }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  const second = await context.newPage()
  await second.goto(`${base}/${LINK}`)
  await expect(who(second)).toContainText('Signed in')
  // Tests have no real focus to give, so the event stands in for it.
  await page.evaluate(() => window.dispatchEvent(new Event('focus')))
  await expect(who(page)).toContainText('Signed in')
})

test('a link that failed late says nothing over a newer one that worked', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  let sent = 0
  // The first is never answered.
  await page.route('**/api/auth', async (route) => { if (sent++ > 0) await route.continue() })
  await follow(page)
  await page.waitForTimeout(1000)
  await follow(page)
  await expect(notice(page)).toContainText('You are signed in.')
  // Past the first one's time limit.
  await page.waitForTimeout(5000)
  await expect(notice(page)).toContainText('You are signed in.')
})

test('a late answer from before the sign-in does not undo it', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  let asked = 0
  let late = false
  await page.route('**/api/whoami', async (route) => {
    if (asked++ > 0) return route.continue()
    const before = await route.fetch()
    await new Promise(done => setTimeout(done, 1000))
    await route.fulfill({ response: before })
    late = true
  })
  const first = page.waitForRequest('**/api/whoami')
  await page.evaluate(() => window.dispatchEvent(new Event('focus')))
  await first
  await follow(page)
  await expect(who(page)).toContainText('Signed in')
  await expect.poll(() => late).toBe(true)
  await page.waitForTimeout(300)
  await expect(who(page)).toContainText('Signed in')
})

test('a link that worked signs in, though the next question fails', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  await page.route('**/api/whoami', route => route.abort())
  await follow(page)
  await expect(who(page)).toContainText('Signed in')
  await expect(notice(page)).toContainText('You are signed in.')
})

test('a browser that did not keep the cookie is not signed in', async ({ page, context }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  await page.route('**/api/whoami', async (route) => {
    await context.clearCookies()
    await route.fulfill({ json: { developer: false, name: 'e2e', app: false } })
  })
  const asked = page.waitForResponse('**/api/whoami')
  await follow(page)
  await asked
  await expect(who(page)).toContainText('Read-only')
  await expect(notice(page)).toBeHidden()
})

test('a page that got no first answer asks again', async ({ page }) => {
  let asked = 0
  await page.route('**/api/whoami', route => asked++ === 0 ? route.abort() : route.continue())
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
})

test('a 503 that is not from the app does not speak of Millryte', async ({ page }) => {
  await page.goto(`${base}/`)
  await expect(who(page)).toContainText('Read-only')
  await stop()
  // A proxy, for a server it cannot reach.
  await answerForIt('no available server')
  await expect(page.getByTestId('page-error')).toHaveText('The desk did not answer: 503 Service Unavailable')
  await follow(page)
  await expect(notice(page)).toContainText('The sign-in did not reach Drafting Desk. Open a new link.')
})

test('every page says that the desk is not running', async ({ page }) => {
  const p = 'field-notes'
  execFileSync(bin, ['--db', db, 'project', 'new', p, '--title', 'Field notes'], { stdio: 'ignore', env: env(dirname(db)) })
  execFileSync(bin, ['--db', db, 'session', 'new', '--title', 'Sync', '--project', p, '--area', 'sync', '--source-text', 'Invented.'], { stdio: 'ignore', env: env(dirname(db)) })
  const pages = ['/', `/sessions/${slug}`, `/projects/${p}`, `/projects/${p}/registers`, `/projects/${p}/blockers`, `/projects/${p}/document`, `/projects/${p}/areas/sync`]
  const shown = new Map<Page, string>()
  for (const path of pages) {
    const tab = await page.context().newPage()
    await tab.goto(base + path)
    const content = tab.locator('main h2, main input, main h1, main table').last()
    await expect(content).toBeVisible()
    await expect(tab.locator('.state', { hasText: 'Loading' })).toHaveCount(0)
    shown.set(tab, (await tab.locator('main').innerText()).trim().split('\n').at(-1)!)
  }
  await stop()
  await answerForIt()
  for (const tab of shown.keys()) {
    await expect(tab.getByTestId('page-error')).toHaveText('Drafting Desk is not running. Start it from the Millryte menu.')
    // Its content is still there, and not only the frame around it.
    expect(await tab.locator('main').innerText()).toContain(shown.get(tab)!)
  }
})
