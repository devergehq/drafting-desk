import type { Browser } from '@playwright/test'

import { desk, expect, test } from './desk'

// Millryte signs in at the name that the person gave the desk, and a browser keeps a sign-in for one
// address only. The desk of a test has no such name, so the test answers in its place.
const NAME = 'https://app.example.test'
async function opened(browser: Browser, there: 'answers' | 'down', signed = false) {
  // The policy that lets a page ask at the name is set where there is a name: see app.rs.
  const page = await (await browser.newContext({ baseURL: desk.url, bypassCSP: true })).newPage()
  await page.route('**/api/whoami', r => r.fulfill({ json: { developer: signed, name: 'e2e', app: true, signs_in_at: NAME } }))
  await page.route(`${NAME}/**`, (r) => {
    if (there === 'down') return r.abort()
    if (r.request().url().endsWith('/health')) return r.fulfill({ json: { status: 'ok' }, headers: { 'access-control-allow-origin': desk.url } })
    return r.fulfill({ contentType: 'text/html', body: 'At the name' })
  })
  return page
}

test('a page at the address without the sign-in goes to the same page at the name with it', async ({ browser }) => {
  const page = await opened(browser, 'answers')
  await page.goto('/?q=oven#here')
  await expect(page).toHaveURL(`${NAME}/?q=oven#here`)
  await expect(page.locator('body')).toHaveText('At the name')
  await page.context().close()
})

for (const [why, there, signed] of [['the name does not answer', 'down', false], ['this address is signed in itself', 'answers', true]] as const) {
  test(`a page stays where it is when ${why}`, async ({ browser }) => {
    const page = await opened(browser, there, signed)
    await page.goto('/')
    await expect(page.locator('main')).toBeVisible()
    await page.waitForTimeout(1500)
    expect(page.url()).toBe(`${desk.url}/`)
    await page.context().close()
  })
}
