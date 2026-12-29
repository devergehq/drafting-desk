import type { Browser, Page } from '@playwright/test'

import { agent, desk, developerPage, expect, test } from './desk'
import { READ, TOKEN } from './playwright.config'

// On a Mac that uses the records on another one, Millryte answers in place of a desk that it cannot
// reach, with a sentence and a word for it in `Millryte-Says` (DEV-1998). The page shows the
// sentence as it is. Here the test answers as Millryte does.
test.use({ store: 'millryte' })

const SAID = {
  unreachable: [503, '<b>Tower</b> cannot be reached right now.'],
  not_done: [502, 'The link to Tower broke before this arrived. Nothing was done.'],
  done: [502, 'This was done. Load the page again.'],
  unknown: [502, 'It is not known whether this was done. Load the page again and look.'],
  no_right: [403, 'This Mac may not sign off. You can allow that in Millryte on Tower. Nothing was done.'],
  // A newer Millryte may have another one: it counts as "unknown".
  something_new: [502, 'A sentence that this page has never seen.'],
} as const
const words = Object.keys(SAID) as (keyof typeof SAID)[]
const answer = (word: keyof typeof SAID) => ({
  status: SAID[word][0], body: `${SAID[word][1]}\n`, headers: { 'content-type': 'text/plain; charset=utf-8', 'millryte-says': word },
})
/** The page takes a press in the same place for the same one until then (SILENT_MS). */
const TOO_SOON = 2700

const session = (title: string): string => JSON.parse(agent('session', 'new', '--title', title, '--source-text', 'Invented for this test.')).slug
const inbox = (slug: string): string[] => (JSON.parse(agent('inbox', '--session', slug)) as { messages: { body: string }[] }).messages.map(m => m.body)

for (const word of words) {
  test(`${word}: a page that cannot be read shows the sentence, and goes on asking`, async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto('/')
    const error = page.getByTestId('page-error')
    await expect(page.locator('main')).toBeVisible()
    await expect(error).toHaveCount(0)
    await page.route('**/api/sessions', r => r.fulfill(answer(word)))
    await expect(error).toHaveText(SAID[word][1])
    // As text, whatever is in it.
    await expect(error.locator('b')).toHaveCount(0)
    await page.unrouteAll()
    await expect(error).toHaveCount(0)
    await page.context().close()
  })

  test(`${word}: a change shows the sentence, what was typed stays, and a second press records it once`, async ({ browser }) => {
    const page = await developerPage(browser)
    const slug = session(`Sent ${word}`)
    await page.goto(`/sessions/${slug}`)
    const box = page.getByTestId('composer')
    const notice = page.getByTestId('notice')
    await box.fill('Only once.')
    await page.waitForTimeout(READ)
    // Where the change may have been made, it was.
    const made = ['done', 'unknown', 'something_new'].includes(word)
    let sent = 0
    await page.route('**/messages', async (r) => {
      sent++
      if (made) expect((await r.fetch()).status()).toBe(200)
      await r.fulfill(answer(word))
    })
    await box.press('Enter')
    await expect(notice).toHaveText(SAID[word][1])
    await expect(notice.locator('b')).toHaveCount(0)
    // It is not sent again by itself, and the page can be used as before.
    await page.waitForTimeout(TOO_SOON)
    expect(sent).toBe(1)
    await expect(notice).toHaveText(SAID[word][1])
    await expect(box).toHaveValue('Only once.')
    await expect(box).toBeEnabled()
    await expect(page.getByTestId('send')).toBeEnabled()

    await page.unrouteAll()
    await box.press('Enter')
    if (made) await expect(page.getByTestId('ask-again')).toContainText('The desk already has these words, from an earlier try.')
    else await expect(notice).toHaveText('Sent to the agent.')
    expect(inbox(slug)).toEqual(['Only once.'])
    await page.context().close()
  })
}

test('no right: the button stays, until the desk says so as well', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('No right')
  agent('say', '--session', slug, '--proposal', 'Two ovens', 'One is not enough.')
  await page.goto(`/sessions/${slug}`)
  const accept = page.getByTestId('accept')
  await expect(accept).toBeVisible()
  await page.waitForTimeout(READ)
  await page.route('**/reply', r => r.fulfill(answer('no_right')))
  const asked = page.waitForResponse('**/api/whoami')
  await accept.click()
  await expect(page.getByTestId('notice')).toHaveText(SAID.no_right[1])
  await asked
  await expect(accept).toBeVisible()

  const why = 'Laptop may not confirm, choose or answer. You can allow that in Millryte on Tower, the Mac with the records.'
  await page.route('**/api/whoami', r => r.fulfill({ json: { developer: true, name: 'e2e', app: true, no_sign_off: why } }))
  await page.waitForTimeout(TOO_SOON)
  await accept.click()
  await expect(accept).toHaveCount(0)
  await expect(page.getByTestId('proposal').getByTestId('no-sign-off')).toHaveText(why)
  await page.context().close()
})

test('the right is switched off on the other Mac: the page hears it when it is looked at again, before any press', async ({ browser }) => {
  const page = await developerPage(browser)
  const slug = session('Switched off')
  agent('say', '--session', slug, '--proposal', 'Two ovens', 'One is not enough.')
  await page.goto(`/sessions/${slug}`)
  const accept = page.getByTestId('accept')
  await expect(accept).toBeVisible()
  const why = 'Laptop may not confirm, choose or answer. You can allow that in Millryte on Tower, the Mac with the records.'
  const look = () => page.evaluate(() => window.dispatchEvent(new Event('focus')))
  await page.route('**/api/whoami', r => r.fulfill({ json: { developer: true, name: 'e2e', app: true, no_sign_off: why } }))
  await look()
  await expect(accept).toHaveCount(0)
  await expect(page.getByTestId('proposal').getByTestId('no-sign-off')).toHaveText(why)
  await page.unrouteAll()
  await look()
  await expect(accept).toBeVisible()
  await page.context().close()
})

/** Opens a sign-in link on a page that shows the desk. */
async function follow(page: Page) {
  await page.evaluate((link) => { location.hash = link }, `#auth=${TOKEN}`)
}
const stranger = async (browser: Browser) => (await browser.newContext({ baseURL: desk.url })).newPage()

for (const word of ['unreachable', 'not_done', 'done', 'unknown'] as const) {
  test(`${word}: a sign-in says that you are not signed in, and what to do`, async ({ browser }) => {
    const page = await stranger(browser)
    await page.goto('/')
    await expect(page.getByTestId('who')).toContainText('Read-only')
    await page.route('**/api/auth', r => r.fulfill(answer(word)))
    await follow(page)
    await expect(page.getByTestId('sign-in-notice').locator('span')).toHaveText('You are not signed in. Open Drafting Desk from the Millryte menu again.')
    await page.context().close()
  })
}
