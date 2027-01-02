import { execFileSync, spawn, spawnSync } from 'node:child_process'
import type { ChildProcess } from 'node:child_process'
import { mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { Page } from '@playwright/test'

import { bin, desk, developerPage, env, expect, sayYes, test } from './desk'
import { TOKEN, READ } from './playwright.config'
import { afterConfirm } from './scale.mjs'

const SLUG = 'dev-1290-snooze-a-finding-until-the-next-round'
const D4272 = 'dev-4272-kitchen-orders-as-a-list-of-cards'
const SCALE = 'sample-at-scale-offline-field-notes'
const pageScale = (q = '') => `/sessions/${SCALE}${q}`
/** The session the trail tests make for themselves. */
let TRAIL = ''

// The tests here follow each other on one store, which no other file shares.
test.use({ store: 'desk' })

const seededDb = () => desk.db
/** The agent's side: the CLI, on the same store the server reads. */
function agent(...args: string[]): unknown {
  return JSON.parse(execFileSync(bin, ['--db', seededDb(), ...args], { encoding: 'utf8', env: env() }))
}
/** The agent's side, for a command that must be refused: its stderr. */
function agentRefused(...args: string[]): string {
  const r = spawnSync(bin, ['--db', seededDb(), ...args], { encoding: 'utf8', env: env() })
  expect(r.status, `${args.join(' ')} should have been refused`).not.toBe(0)
  return r.stderr
}
/** Items that were confirmed and then changed at once, as in a store from before 0.16.0. Since then
 *  an agent's edit waits for a yes, and no command leaves an item so. Here their confirmations are
 *  for other words, which the store itself never allows: it only adds to them. */
function confirmedOtherWords(slug: string, ...refs: string[]) {
  const db = new DatabaseSync(seededDb())
  const { sql } = db.prepare("SELECT sql FROM sqlite_master WHERE name = 'confirmations_no_update'").get() as { sql: string }
  db.exec('BEGIN IMMEDIATE; DROP TRIGGER confirmations_no_update')
  for (const ref of refs) {
    const [kind, table] = ({ R: ['requirement', 'requirements'], S: ['sheet', 'sheets'], D: ['decision', 'decisions'] } as Record<string, string[]>)[ref[0]!]!
    const { changes } = db.prepare(`UPDATE confirmations SET content_hash = 'other words' WHERE target_kind = ?
      AND target_id = (SELECT t.id FROM ${table} t JOIN sessions s ON s.id = t.session_id WHERE s.slug = ? AND t.num = ?)`).run(kind!, slug, Number(ref.slice(2)))
    expect(changes, `${ref} was confirmed`).toBeGreaterThan(0)
  }
  db.exec(`${sql}; COMMIT`)
  db.close()
}
/** A fresh session for the close-out tests, so closing it leaves the others alone. */
function closeOutSession(ticket: string, title: string): string {
  const slug = (agent('session', 'new', '--title', title, '--ticket', ticket, '--source-text', 'Invented for the close-out tests.') as { slug: string }).slug
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'The export lists every field once')
  agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'The export names its columns')
  agent('decision', 'add', '--session', slug, '--title', 'Where the export runs', '--chosen', 'On the server: one place', '--rejected', 'In the browser: no server work :: large sheets stall the tab', '--req', 'R-1')
  agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1a', '--title', 'CSV or XLSX', '--question', 'Which format first?', '--option', 'A: CSV', '--option', 'B: XLSX', '--req', 'R-1')
  return slug
}
const page1290 = (q = '') => `/sessions/${SLUG}${q}`
const page4272 = (q = '') => `/sessions/${D4272}${q}`
async function signIn(page: Page) {
  await page.goto(`/#auth=${TOKEN}`)
  await expect(page.getByTestId('who')).toContainText('Signed in')
}
test.describe.serial('Drafting Desk, end to end', () => {
  // ------------------------------------------------- the guarantees from before v1

  test('a visitor without the sign-in link can read but not confirm', async ({ page }) => {
    await page.goto('/')
    await expect(page.getByTestId('who')).toContainText('Read-only')
    const row = page.locator(`tr[data-slug="${SLUG}"]`)
    await expect(row).toContainText('Snooze a finding until the next round')
    await expect(row).toContainText('DEV-1290')
    await expect(row).toContainText('1 gap')

    await row.getByRole('link').click()
    await expect(page.locator('h1')).toHaveText('Everything we know about DEV-1290')
    for (const q of ['', '?view=workbook&section=requirements', '?view=workbook&section=decisions']) {
      await page.goto(page1290(q))
      await expect(page.locator('[data-page], [data-test="board"]').first()).toBeVisible()
      await expect(page.locator('[data-confirm], [data-test="detail-confirm"]')).toHaveCount(0)
      await expect(page.locator('[data-choose]')).toHaveCount(0)
    }
    await expect(page.getByTestId('composer')).toBeDisabled()
  })

  test('the package renders its diagram and keeps agent HTML inert', async ({ page }) => {
    await page.goto(page1290('?view=workbook&section=decisions&item=S-1'))
    const sheet = page.locator('[data-detail="S-1"] article[data-ref="S-1"]')
    await expect(sheet.locator('[data-test="mermaid"] svg')).toBeVisible()
    await expect(sheet.locator('[data-test="mermaid"] svg')).toContainText('reviewer snoozes')
    await expect(sheet.locator('[data-md="sheet"] strong')).toHaveText('snooze')
    await expect(sheet.locator('[data-md="sheet"] img')).toHaveCount(0)
    expect(await page.title()).not.toBe('pwned')

    await page.locator('[data-decision-row="D-1"]').click()
    const decision = page.locator('[data-detail="D-1"]')
    await expect(decision.locator('.opt.chosen')).toContainText('Status column')
    await expect(decision.locator('.opt.rejected')).toContainText('every read needs a join')
  })

  test('the requirements page shows each requirement as covered or a gap, and where', async ({ page }) => {
    await page.goto(page1290('?view=workbook&section=requirements'))
    await expect(page.locator('tr[data-ref="R-1"]')).toHaveAttribute('data-criterion', 'covered')
    await expect(page.locator('tr[data-ref="R-1"] .where')).toContainText('S-1')
    await expect(page.locator('tr[data-ref="R-2"] .where')).toContainText('D-1')
    await expect(page.locator('tr[data-ref="R-3"]')).toHaveAttribute('data-criterion', 'gap')
    await expect(page.locator('tr[data-ref="R-3"]')).toHaveClass(/gap/)
  })

  test('the developer signs in with the link and confirms', async ({ page }) => {
    await signIn(page)
    await expect(page).toHaveURL(/\/$/) // the token is cleared from the address bar
    // The token works once: the later tests go on with this sign-in.
    desk.developer = await page.context().storageState()

    // An answer waits for its question, so the decision's Confirm takes the requirement first.
    await page.goto(page1290('?view=workbook&section=decisions&item=D-1'))
    const confirm = page.getByTestId('detail-confirm')
    await expect(confirm).toHaveText('✓ Confirm R-2, then D-1')
    await expect(confirm).toHaveCSS('background-color', 'rgb(31, 154, 119)') // confirm is green
    await confirm.click()
    await expect(page.getByTestId('notice')).toHaveText('Confirmed 2 items.')
    await page.goto(page1290('?view=workbook&section=requirements'))
    await expect(page.locator('tr[data-ref="R-2"] [data-status]')).toHaveAttribute('data-status', 'confirmed')

    await page.goto(page1290())
    await page.getByTestId('review-all').click()
    await expect(page.getByTestId('review-panel')).toContainText('S-1')
    await page.getByTestId('confirm-all').click()
    await expect(page.getByTestId('notice')).toHaveText(/Confirmed \d+ items?\./)
    await expect(page.getByTestId('review-all')).toHaveCount(0)
    await page.goto(page1290('?view=workbook&section=decisions&item=S-1'))
    await expect(page.locator('[data-detail="S-1"] .dh .tag')).toHaveText('Confirmed')
  })

  test('a new text of a requirement, once agreed to, reopens what was confirmed against it', async ({ browser }) => {
    const page = await developerPage(browser)
    agent('req', 'amend', '--session', SLUG, 'R-1', '--text', 'Only the reviewer can snooze a finding', '--reason', 'Authors would hide their own findings')
    await page.goto(page1290('?view=workbook&section=requirements'))
    await expect(page.locator('[data-review-at="R-1"]')).toBeVisible()
    await expect(page.locator('tr[data-ref="R-1"]')).toContainText('The author or reviewer can snooze a finding')
    await sayYes(page, SLUG, 'R-1')
    await page.goto(page1290('?view=workbook&section=requirements'))
    await expect(page.locator('tr[data-ref="R-1"] [data-status]')).toHaveAttribute('data-status', 'confirmed')
    await expect(page.locator('tr[data-ref="R-1"] .meta s')).toHaveText('The author or reviewer can snooze a finding')
    await page.goto(page1290('?view=workbook&section=decisions'))
    // The sheet is back, under why; the decision, which answers R-2 only, stays confirmed.
    await expect(page.locator('[data-group="back"] + [data-decision-row="S-1"]')).toBeVisible()
    await expect(page.locator('[data-decision-row="D-1"]')).toHaveCount(0)
    await expect(page.locator('[data-detail="S-1"]').getByTestId('detail-why')).toContainText('R-1 changed since you confirmed S-1')
    await expect(page.locator('[data-detail="S-1"]').getByTestId('history')).toContainText('R-1 amended')
    await page.locator('[data-tab="confirmed"]').click()
    await expect(page.locator('[data-decision-row="D-1"]')).toContainText('confirmed')
  })

  test('a confirm request from outside the dashboard is refused', async ({ request }) => {
    const res = await request.post(`/api/sessions/${SLUG}/confirm`, {
      headers: { 'content-type': 'application/json', origin: desk.url },
      data: { ref: 'R-1' },
    })
    expect(res.status()).toBe(401)
  })

  // ------------------------------------------------------------------- v1: DEV-4272

  test('the board shows the count chips from real data', async ({ page }) => {
    await page.goto(page4272())
    await expect(page.getByTestId('chip-decisions')).toHaveText(/4\s*decisions/)
    await expect(page.getByTestId('chip-needs-you')).toContainText('4 open points to answer')
    await expect(page.getByTestId('chip-scope')).toHaveCount(0) // the K2-6/K2-7 scope question moved to DEV-4359
    await expect(page.getByTestId('chip-gaps')).toHaveText(/3\s*criteria with nothing on them/)
    await expect(page.getByTestId('chip-covered')).toHaveText(/5 \/ 12\s*criteria covered/)
  })

  test('the board has one tile per section listing its real items', async ({ page }) => {
    await page.goto(page4272())
    await expect(page.locator('[data-tile]')).toHaveCount(10)
    await expect(page.locator('[data-tile="backend"]')).toContainText('2: Accept / Decline path')
    await expect(page.locator('[data-tile="requirements"]')).toContainText('Gap: The note box refuses to send')
    await expect(page.locator('[data-tile="delivery"]')).toContainText('Nothing yet')
    await page.locator('[data-tile="frontend"]').click()
    await expect(page).toHaveURL(/view=workbook&section=frontend/)
  })

  test('the agent panel is docked on every view except Conversation', async ({ page }) => {
    await page.goto(page4272())
    await expect(page.getByTestId('agent-panel')).toBeVisible()
    await expect(page.getByTestId('tied-to')).toHaveText('Board · the whole record')
    await page.getByTestId('view-workbook').click()
    await expect(page.getByTestId('agent-panel')).toBeVisible()
    await page.getByTestId('view-conversation').click()
    await expect(page.getByTestId('conversation')).toBeVisible()
    await expect(page.getByTestId('agent-panel')).toHaveCount(0)
  })

  test('the front-end page shows frames with captions and a states table', async ({ page }) => {
    await page.goto(page4272('?view=workbook&section=frontend'))
    await expect(page.getByTestId('template')).toHaveText(/Front-end template · picked by the agent/i)
    const frames = page.locator('figure.frame')
    await expect(frames).toHaveCount(3)
    await expect(frames.first()).toContainText('K2-8 · Large: counter tablet')
    const loaded = await frames.first().locator('img').evaluate((img: HTMLImageElement) => img.complete && img.naturalWidth > 0)
    expect(loaded).toBe(true)
    await expect(page.locator('[data-test="states"] tbody tr')).toHaveCount(8)
    await expect(page.locator('[data-test="states"] tr.gap')).toContainText('note box refuses')
    await expect(page.getByTestId('tied-to')).toHaveText('Front end')
  })

  test('the back-end page shows the diagram and options with cost and undo', async ({ page }) => {
    await page.goto(page4272('?view=workbook&section=backend'))
    await expect(page.locator('[data-test="mermaid"] svg')).toContainText('Tablet')
    const t = page.locator('[data-option-table="Q-2"]')
    await expect(t.locator('th')).toContainText(['Option', 'What it costs', 'How hard to undo'])
    await expect(t.locator('tr[data-option="i"]')).toContainText('Harder: a feed change')
  })

  test('the conversation shows one full-width thread per open point and a context rail', async ({ page }) => {
    await page.goto(page4272('?view=conversation'))
    await expect(page.locator('[data-point-row]')).toHaveCount(4)
    await page.locator('[data-point-row="Q-3"]').click()
    const thread = page.locator('[data-thread="Q-3"]')
    await expect(thread.locator('h1')).toHaveText('How Accept / Decline reaches the kitchen')
    await expect(thread.locator('[data-test="thread"] li')).toHaveCount(3)
    await expect(thread.locator('.option')).toHaveCount(2)
    await expect(page.getByTestId('context-rail')).toContainText('R-8')
    await expect(page.getByTestId('context-rail')).toContainText('orders.rs:120-150')
  })

  test('the agent posts through the CLI and the dashboard shows it on that page', async ({ page }) => {
    await page.goto(page4272('?view=workbook&section=data'))
    agent('say', '--session', D4272, '--section', 'data', 'The order number restarts at 0 after a power cut; the day stamp is the safe reading.')
    await expect(page.getByTestId('agent-panel')).toContainText('the day stamp is the safe reading', { timeout: 8000 })
  })

  test('the developer writes in the composer and the agent reads it through the CLI', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page4272('?view=workbook&section=backend'))
    await page.getByTestId('composer').fill('What does 1b(i) cost us on the order row?')
    await page.getByTestId('send').click()
    await expect(page.getByTestId('notice')).toHaveText('Sent to the agent.')
    await expect(page.getByTestId('agent-state')).toContainText('not listening')
    const inbox = agent('inbox', '--session', D4272) as { messages: { body: string, section: string }[] }
    expect(inbox.messages.map(m => m.body)).toEqual(['What does 1b(i) cost us on the order row?'])
    expect(inbox.messages[0]!.section).toBe('backend')
    await expect(page.getByTestId('agent-state')).toContainText('working', { timeout: 8000 })
    await expect(page.getByTestId('agent-panel')).toContainText('read by the agent')
  })

  test('choose sends a hash-bound answer, the agent records the decision, and the developer confirms it', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page4272('?view=conversation&point=Q-3'))
    const choose = page.locator('[data-choose="Q-3:B"]')
    await expect(choose).toHaveCSS('background-color', 'rgb(31, 154, 119)') // choose is green
    await choose.click()
    await expect(page.getByTestId('notice')).toContainText('Sent: B on Q-3')
    await expect(page.getByTestId('answered')).toContainText('You chose B')
    // No decision yet: the answer went to the agent.
    expect((agent('session', 'show', D4272) as { decisions: unknown[] }).decisions).toHaveLength(4)

    const inbox = agent('inbox', '--session', D4272) as { messages: { kind: string, option: string, next: string }[] }
    expect(inbox.messages[0]).toMatchObject({ kind: 'choice', option: 'B' })
    expect(inbox.messages[0]!.next).toContain('--resolves Q-3')
    agent('decision', 'add', '--session', D4272, '--title', 'Accept / Decline reaches the kitchen as "accept this order"', '--resolves', 'Q-3',
      '--chosen', 'B: The tablet sends "accept this order"', '--rejected', 'A: A plain button press :: a stale tap can land on an order that has changed', '--req', 'R-8')

    await page.goto(page4272('?view=workbook&section=decisions&item=D-5'))
    const d5 = page.locator('[data-detail="D-5"]')
    await expect(d5).toContainText('settles open point 2')
    await expect(d5.getByTestId('detail-why')).toContainText('from your choice of B on point 2')
    await expect(d5.locator('.lost')).toContainText('stale tap')
    await expect(d5.getByTestId('history')).toContainText('Your choice: B')
    // R-8 first, in the same click.
    await d5.getByTestId('detail-confirm').click()
    await expect(page.getByTestId('notice')).toHaveText('Confirmed 2 items.')
    await page.locator('[data-tab="all"]').click()
    await page.locator('[data-decision-row="D-5"]').click()
    await expect(page.locator('[data-detail="D-5"] .dh .tag')).toHaveText('Confirmed')
    await page.goto(page4272('?view=workbook&section=requirements'))
    await expect(page.locator('tr[data-ref="R-8"]')).toHaveAttribute('data-criterion', 'covered')
    await page.goto(page4272())
    await expect(page.getByTestId('chip-needs-you')).toContainText('3 open points to answer')
  })

  test('a choice on a point the agent changed since it was shown is refused', async ({ browser }) => {
    const page = await developerPage(browser)
    const res = await page.request.post(`/api/sessions/${D4272}/points/Q-4/choose`, {
      headers: { 'content-type': 'application/json', origin: desk.url },
      data: { option: 'A', hash: 'what-was-shown-before-it-changed' },
    })
    expect(res.status()).toBe(409)
  })

  test('the developer accepts a proposal in green and the agent sees the verdict', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page4272())
    const proposal = page.getByTestId('proposal').filter({ hasText: 'Raise these three at the meeting' })
    await expect(proposal.getByTestId('accept')).toHaveCSS('background-color', 'rgb(31, 154, 119)')
    await proposal.getByTestId('accept').click()
    await expect(proposal).toContainText('Accepted')
    const inbox = agent('inbox', '--session', D4272) as { messages: { kind: string, verdict: string, proposal: { title: string } }[] }
    expect(inbox.messages[0]).toMatchObject({ kind: 'reply', verdict: 'accept', proposal: { title: 'Raise these three at the meeting' } })
  })

  // ------------------------------------------------------------------------- v1.1

  test('the requirements table shows status only, and confirming happens elsewhere', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page4272('?view=workbook&section=requirements'))
    await expect(page.locator('tr[data-ref="R-1"] [data-status]')).toBeVisible()
    await expect(page.locator('[data-test="requirements"] button.accept, [data-test="requirements"] [data-confirm]')).toHaveCount(0)
    await expect(page.getByTestId('review-all')).toHaveCount(0) // on the Board, not here
  })

  test('the agent panel opens at its newest message, with the questions in a strip below', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(page4272('?view=workbook&section=backend'))
    const panel = page.getByTestId('agent-panel')
    await expect(panel.getByTestId('agent-thread').locator('li').last()).toBeInViewport()
    await expect(panel.locator('[data-test="asks"] [data-open-point]')).toHaveCount(2) // 1a and 1b; 2 was resolved above
    await expect(panel.locator('[data-point]')).toHaveCount(0) // collapsed until asked for
    await panel.locator('[data-open-point="Q-2"]').click()
    await expect(panel.locator('[data-point="Q-2"]')).toBeVisible()
  })

  test('a shape tile\'s open count counts open points', async ({ page }) => {
    await page.goto(page4272())
    await expect(page.locator('[data-tile="data"] .badges')).toHaveText('1 open point')
    // S-1, drawn for the back end, still waits for the developer: its own badge, not an open point.
    await expect(page.locator('[data-tile="backend"] .badges')).toHaveText(/^\s*1 to confirm\s*2 open points\s*$/)
  })

  test('the agent hides a section a session does not need', async ({ page }) => {
    agent('section', 'set', '--session', D4272, 'workflows', '--hide')
    await page.goto(page4272())
    await expect(page.locator('[data-tile]')).toHaveCount(9)
    await expect(page.locator('[data-tile="workflows"]')).toHaveCount(0)
    await page.getByTestId('view-workbook').click()
    await expect(page.locator('[data-section="workflows"]')).toHaveCount(0)
  })

  // ------------------------------------------------------------------------- v1.2

  /** An agent listening on a session's inbox, the way a real one waits. */
  function listen(slug: string, seconds = 30): ChildProcess {
    return spawn(bin, ['--db', seededDb(), 'inbox', '--session', slug, '--wait', '--timeout', String(seconds)], { stdio: 'ignore', env: env() })
  }

  test('the strip reads Not listening on every view when nothing waits on the inbox', async ({ page }) => {
    // Answer whatever earlier tests left in hand, so this starts from a clean slate.
    agent('say', '--session', D4272, 'Caught up.')
    for (const q of ['', '?view=conversation', '?view=workbook&section=backend']) {
      await page.goto(page4272(q))
      await expect(page.getByTestId('activity')).toHaveAttribute('data-state', 'not_listening')
      await expect(page.getByTestId('activity-state')).toHaveText('Not listening')
    }
    await expect(page.locator('[data-test="activity"] .pulse')).toHaveCount(0)
  })

  test('what you send waits in the strip\'s queue until the agent picks it up', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page4272('?view=workbook&section=data'))
    await page.getByTestId('composer').fill('Does the day stamp reset on restart?')
    await page.getByTestId('send').click()
    await expect(page.getByTestId('activity-queue')).toHaveText('1 waiting')
    await page.getByTestId('activity-queue').click()
    const list = page.getByTestId('activity-queue-list')
    await expect(list).toContainText('Data')
    await expect(list).toContainText('Does the day stamp reset on restart?')
    await expect(list).toContainText('Nothing is running')
    await page.goto(page4272())
    await page.getByTestId('activity-queue').click()
    await page.getByTestId('activity-queue-list').locator('[data-queue-item]').first().click()
    await expect(page).toHaveURL(/view=workbook&section=data/)
    // Picked up: off the queue, and in hand.
    agent('inbox', '--session', D4272)
    await expect(page.getByTestId('activity-queue')).toHaveCount(0)
    await expect(page.getByTestId('activity')).toHaveAttribute('data-state', 'working')
    await expect(page.getByTestId('activity-on')).toContainText('Data')
  })

  test('the agent says what it is doing, the strip shows it with a pulse, and clicking goes there', async ({ page }) => {
    agent('activity', '--session', D4272, '--section', 'backend', '--item', 'Q-2', 'Writing up the decision for 1b')
    await page.goto(page4272())
    await expect(page.getByTestId('activity')).toHaveAttribute('data-state', 'working')
    await expect(page.locator('[data-test="activity"] .pulse')).toHaveCount(1)
    await expect(page.getByTestId('activity-on')).toContainText('1b · Back end')
    await expect(page.getByTestId('activity-on')).toContainText('Writing up the decision for 1b')
    await page.getByTestId('activity-on').click()
    await expect(page).toHaveURL(/view=conversation&point=Q-2/)
  })

  test('a listening agent reads Waiting for you while anything needs the developer, and Idle when nothing does', async ({ page, browser }) => {
    agent('say', '--session', D4272, '--section', 'data', 'Yes: the day stamp changes on every restart.')
    const a = listen(D4272)
    const b = listen(SLUG)
    try {
      await page.goto(page4272('?view=workbook&section=frontend'))
      await expect(page.getByTestId('activity')).toHaveAttribute('data-state', 'waiting_for_you')
      await expect(page.getByTestId('activity-state')).toHaveText('Waiting for you')
      await expect(page.getByTestId('activity-on')).toHaveCount(0)
      // DEV-1290 has no open point, but R-1 and S-1 came back when R-1 was amended.
      await page.goto(page1290())
      await expect(page.getByTestId('activity')).toHaveAttribute('data-state', 'waiting_for_you')
      const dev = await developerPage(browser)
      await dev.goto(page1290())
      await dev.getByTestId('review-all').click()
      await dev.getByTestId('confirm-all').click()
      await expect(dev.getByTestId('review-all')).toHaveCount(0)
      await expect(dev.getByTestId('activity')).toHaveAttribute('data-state', 'idle')
    }
    finally {
      a.kill()
      b.kill()
    }
  })

  test('About opens from the top bar on every view and says what is running', async ({ page }) => {
    for (const q of ['', '?view=conversation', '?view=workbook&section=problem']) {
      await page.goto(page4272(q))
      await page.getByTestId('about-open').click()
      const about = page.getByTestId('about')
      await expect(about.getByTestId('about-version')).toContainText('0.26.1')
      await expect(about.getByTestId('about-session')).toHaveText('Kitchen orders as a list of cards')
      await expect(about).toContainText(D4272)
      await expect(about).toContainText('DEV-4272')
      await expect(about).toContainText('v19')
      await expect(about).toContainText(`127.0.0.1:${desk.port}`)
      await expect(about.getByTestId('about-store')).toHaveText(realpathSync(seededDb()))
      await page.keyboard.press('Escape')
      await expect(about).toHaveCount(0)
    }
    await page.goto('/')
    await page.getByTestId('about-open').click()
    await expect(page.getByTestId('about-version')).toContainText('0.26.1')
    await expect(page.getByTestId('about-session')).toHaveCount(0)
  })

  test('the strip and the agent panel agree in each of the four states', async ({ page: visitor, browser }) => {
    let page = visitor
    // The listeners earlier tests started leave a heartbeat that takes 10 s to go stale.
    const agree = async (state: string, words: string, timeout = 10_000) => {
      await expect(page.getByTestId('activity')).toHaveAttribute('data-state', state, { timeout })
      await expect(page.getByTestId('activity-state')).toHaveText(words)
      await expect(page.getByTestId('agent-state')).toHaveText(words.toLowerCase())
    }
    agent('say', '--session', D4272, 'Caught up again.')
    await page.goto(page4272('?view=workbook&section=backend'))
    await agree('not_listening', 'Not listening', 20_000)
    agent('activity', '--session', D4272, '--section', 'backend', '--item', 'Q-2', 'Writing up the decision for 1b')
    await agree('working', 'Working')
    agent('say', '--session', D4272, 'Done with 1b for now.')
    const a = listen(D4272)
    const b = listen(SLUG)
    try {
      await agree('waiting_for_you', 'Waiting for you')
      // Idle means nothing waits on the developer, so confirm what DEV-1290 still holds.
      page = await developerPage(browser)
      await page.goto(page1290())
      if (await page.getByTestId('review-all').count()) {
        await page.getByTestId('review-all').click()
        await page.getByTestId('confirm-all').click()
        await expect(page.getByTestId('review-all')).toHaveCount(0)
      }
      await agree('idle', 'Idle')
    }
    finally {
      a.kill()
      b.kill()
    }
  })

  // ----------------------------------------------------- v1.3: a session at real scale

  test('a visitor sees what needs the developer but is offered no confirm', async ({ page }) => {
    await page.goto(pageScale())
    await expect(page.getByTestId('chip-needs-you')).toHaveText(/\d+\s*need you/)
    await expect(page.getByTestId('review-all')).toHaveCount(0)
    await page.getByTestId('chip-needs-you').click()
    await expect(page.getByTestId('review-panel')).toHaveCount(0)
  })

  test('after the developer confirms the sample session, the changes that follow bring back seven items', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(pageScale())
    await page.getByTestId('review-all').click()
    await page.getByTestId('confirm-all').click()
    await expect(page.getByTestId('review-all')).toHaveCount(0)
    await expect(page.getByTestId('chip-needs-you')).toHaveText(/0\s*need you/)
    // The record keeps time to the second; the agent's changes come after the confirm.
    await page.waitForTimeout(1100)
    const dir = mkdtempSync(join(tmpdir(), 'drafting-desk-e2e-files-'))
    const file = (name: string, body: string) => { const p = join(dir, name); writeFileSync(p, body); return p }
    confirmedOtherWords(SCALE, 'R-9', 'S-2', 'D-15')
    afterConfirm((...a: string[]) => agent(...a), file, SCALE)
    await page.reload()
    await expect(page.getByTestId('chip-needs-you')).toHaveText(/7\s*need you\s*7 to confirm/)
    await expect(page.getByTestId('review-all')).toHaveText('Review and confirm 7')
  })

  test('the sessions list and the board count the same things as needing you', async ({ page }) => {
    await page.goto('/')
    await expect(page.locator(`tr[data-slug="${SCALE}"] [data-test="needs-you"]`)).toHaveText('7')
    await expect(page.locator(`tr[data-slug="${SCALE}"]`)).toContainText('7 need you')
    await page.goto(pageScale())
    await expect(page.getByTestId('chip-needs-you')).toHaveText(/7\s*need you/)
  })

  test('review and confirm shows one requirement change once, with the items that rely on it under it', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(pageScale())
    await page.getByTestId('review-all').click()
    const panel = page.getByTestId('review-panel')
    await expect(panel).toBeInViewport()
    await expect(panel.locator('[data-review-item]')).toHaveCount(7)
    const row = (ref: string) => panel.locator(`[data-review-item="${ref}"]`)
    const group = panel.locator('[data-review-group="R-9"]')
    // The change shows once: on R-9's own row, not repeated on each dependent.
    await expect(group.getByTestId('cause-diff')).toHaveCount(1)
    await expect(group.getByTestId('review-relies')).toHaveText('3 items rely on R-9')
    await expect(group.locator('[data-review-item]')).toHaveCount(4)
    // Only the words that changed, from the text the items were confirmed against.
    const diff = row('R-9').getByTestId('word-diff')
    await expect(diff.locator('del')).toHaveText(['a'])
    await expect(diff.locator('ins')).toHaveText(['any', ', one row per edit, with who made it'])
    await expect(diff).toContainText('An admin can export')
    // Both amendments, named.
    await expect(row('R-9').getByTestId('amend-steps')).toHaveText(/^Amended \d+ \w+: The office audits edits, not just the final note · amended \d+ \w+: Audits need who, not just when$/)
    await row('R-9').getByTestId('full-text').locator('summary').click()
    await expect(row('R-9').getByTestId('full-text')).toContainText('An admin can export a team\'s notes as CSV')
    // Each dependent says why it relies on R-9, in its own link's words.
    await expect(panel.locator('[data-review-reliance="S-2"]')).toHaveText('This sheet relies on R-9 for: the export reads each copy as its own row; nothing is merged before export')
    await expect(panel.locator('[data-review-reliance="D-13"]')).toHaveText('This decision relies on R-9 for: one row per note version, keyed by note id and edit time')
    await expect(panel.locator('[data-review-reliance="D-15"]')).toHaveText('Linked to R-9 (no reason recorded)')
    // Their other causes stay on their rows.
    await expect(row('D-15')).toContainText('Also: Now also answers R-1, linked on')
    await expect(row('S-2')).toContainText('Also: The agent revised this sheet on')
    await expect(row('D-22')).toContainText('Proposed')
    await expect(row('D-22').getByTestId('review-why')).toHaveCount(0)
    await page.keyboard.press('Escape')
    await expect(panel).toHaveCount(0)
    // The chip opens it too, and the requirement's link goes to it.
    await page.getByTestId('chip-needs-you').click()
    await row('R-9').locator('[data-review-go="R-9"]').click()
    await expect(page.locator('tr[data-ref="R-9"]')).toBeInViewport()
    await expect(page).toHaveURL(/section=requirements/)
  })

  test('every disabled Confirm in the app says why, on screen', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    let seen = 0
    let disabled = 0
    // Every visible button that confirms: if it is disabled, the reason is on screen beside it.
    const sweep = async (where: string) => {
      await page.waitForTimeout(300)
      for (const b of await page.locator('button:visible').filter({ hasText: /✓ Confirm/ }).all()) {
        seen++
        // Not the half second in which a button that has just appeared takes no press.
        if (!(await b.evaluate(e => (e as HTMLButtonElement).disabled))) continue
        disabled++
        const why = await b.evaluate(e => e.parentElement?.innerText ?? '')
        expect(why, `${where}: "${await b.innerText()}" is disabled`).toMatch(/\bfirst\b/)
      }
    }
    const views: [string, string][] = [
      [SCALE, ''], [SCALE, '?view=conversation&point=Q-13'], [SCALE, '?view=conversation&point=Q-15'],
      [D4272, ''], [D4272, '?view=conversation&point=Q-1'],
      ...['problem', 'today', 'frontend', 'backend', 'data', 'workflows', 'requirements', 'decisions', 'plan', 'delivery']
        .flatMap(k => [[SCALE, `?view=workbook&section=${k}`], [D4272, `?view=workbook&section=${k}`]] as [string, string][]),
    ]
    for (const [slug, q] of views) {
      await page.goto(`/sessions/${slug}${q}`)
      await expect(page.locator('[data-page], [data-test="board"], [data-test="conversation"]').first()).toBeVisible()
      await sweep(`${slug}${q}`)
    }
    // Review and confirm, with R-9 still waiting: the rows that rely on it are disabled and say so.
    await page.goto(pageScale())
    await page.getByTestId('review-all').click()
    await sweep('review and confirm')
    await page.keyboard.press('Escape')
    // A question card in the agent panel, before an option is picked.
    await page.goto(page4272('?view=workbook&section=backend'))
    await page.getByTestId('agent-panel').locator('[data-open-point="Q-1"]').click()
    await expect(page.getByTestId('choose-why')).toHaveText('Pick an option first')
    await sweep('question card')
    // The Conversation card reads like the Decisions page: the requirement comes with it.
    await page.goto(pageScale('?view=conversation&point=Q-13'))
    await expect(page.locator('article[data-ref="D-13"] [data-confirm="D-13"]')).toHaveText('✓ Confirm R-9, then D-13')
    await expect(page.locator('article[data-ref="D-13"] [data-confirm="D-13"]')).toBeEnabled()
    expect(seen).toBeGreaterThan(5)
    expect(disabled).toBeGreaterThan(2)
  })

  test('the decisions page lists what needs him, grouped by why, and the detail shows the cause first', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(pageScale('?view=workbook&section=decisions'))
    await expect(page.locator('[data-tab="needs"]')).toContainText('Needs you 6')
    await expect(page.locator('[data-tab="confirmed"]')).toContainText('Confirmed 18')
    await expect(page.locator('[data-tab="superseded"]')).toContainText('Superseded 1')
    await expect(page.locator('[data-group]')).toHaveText(['Back because something changed · 3', 'Proposed by the agent · 3'])
    await expect(page.locator('[data-decision-row="D-13"]')).toContainText('R-9 changed twice since you confirmed')
    await expect(page.locator('[data-decision-row="D-15"]')).toContainText('R-9 changed twice since you confirmed +1 more')
    // The first row is open, with why it is back before anything else.
    await expect(page.locator('[data-detail="D-13"]')).toBeVisible()
    await page.locator('[data-decision-row="D-13"]').click()
    await expect(page).toHaveURL(/item=D-13/)
    const d13 = page.locator('[data-detail="D-13"]')
    await expect(d13.getByTestId('detail-why')).toContainText('This decision relies on R-9 for: one row per note version, keyed by note id and edit time')
    await expect(d13.getByTestId('word-diff').locator('ins')).toHaveText(['any', ', one row per edit, with who made it'])
    await expect(d13.locator('.opt.chosen')).toContainText('The careful way')
    await expect(d13.locator('.lost')).toContainText('loses work on a bad day')
    // R-9 waits too, so Confirm says it takes R-9 first.
    await expect(d13.getByTestId('detail-confirm')).toHaveText('✓ Confirm R-9, then D-13')
    await expect(d13.getByTestId('history').locator('li')).toHaveText([/Agent's write-up/, /You confirmed/, /R-9 amended twice/])
    // J and K move through the list; nothing is confirmed by moving.
    await page.keyboard.press('j')
    await expect(page.locator('[data-detail="D-15"]')).toBeVisible()
    await expect(page.locator('[data-detail="D-15"]').getByTestId('detail-why')).toContainText('Now also answers R-1, linked on')
    await page.keyboard.press('k')
    await page.keyboard.press('k') // stops at the top
    await expect(page.locator('[data-detail="D-13"]')).toBeVisible()
    await page.locator('[data-decision-row="S-2"]').click()
    await expect(page.locator('[data-tab="needs"]')).toContainText('Needs you 6')
    // A sheet drawn for no page lives here too, drawn, with no second Confirm of its own.
    await expect(page.locator('[data-detail="S-2"] article [data-test="mermaid"] svg')).toBeVisible()
    await expect(page.locator('[data-detail="S-2"] [data-confirm]')).toHaveCount(0)
    // Superseded, with what replaced it.
    await page.locator('[data-tab="superseded"]').click()
    await expect(page.locator('[data-decision-row="D-2"]')).toContainText('superseded by D-11')
    // D-22 would replace D-19, which was confirmed: that one stays in force until the developer agrees.
    await page.locator('[data-tab="confirmed"]').click()
    await page.locator('[data-decision-row="D-19"]').click()
    await expect(page.locator('[data-detail="D-19"]').getByTestId('change-elsewhere')).toContainText('D-22 would replace this')
  })

  test('ask the agent to revisit puts words in the composer and sends nothing', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(pageScale('?view=workbook&section=decisions&item=D-23'))
    const before = (agent('session', 'desk', SCALE) as { messages: unknown[] }).messages.length
    await page.getByTestId('revisit').click()
    const box = page.getByTestId('agent-panel').getByTestId('composer')
    await expect(box).toHaveValue('Please revisit D-23 (Follow-up 23): ')
    await expect(box).toBeFocused()
    // Typing here does not move the list.
    await page.keyboard.type('jk')
    await expect(page).toHaveURL(/item=D-23/)
    expect((agent('session', 'desk', SCALE) as { messages: unknown[] }).messages.length).toBe(before)
  })

  test('items that rely on a changed requirement wait for it, then confirm one by one, bound to their hashes', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(pageScale())
    await page.getByTestId('review-all').click()
    const panel = page.getByTestId('review-panel')
    // R-9 is back too, so everything relying on it waits for it, and each row says so.
    for (const ref of ['S-2', 'D-13', 'D-15']) {
      await expect(panel.locator(`[data-review-confirm="${ref}"]`)).toBeDisabled()
      await expect(panel.locator(`[data-review-blocked="${ref}"]`)).toHaveText('Confirm R-9 first')
    }
    // D-22 replaces a confirmed decision, so it has a question of its own.
    await panel.locator('[data-review-item="D-22"]').getByTestId('change-yes').click()
    await expect(page.getByTestId('notice')).toHaveText('Confirmed D-22. It replaces D-19.')
    await expect(panel.locator('[data-review-item="D-22"]')).toContainText('Answered')
    await expect(page.getByTestId('confirm-all')).toHaveText('✓ Confirm all 6')
    await panel.locator('[data-review-confirm="R-9"]').click()
    for (const ref of ['S-2', 'D-13', 'D-15']) {
      await expect(panel.locator(`[data-review-confirm="${ref}"]`)).toBeEnabled()
      await expect(panel.locator(`[data-review-blocked="${ref}"]`)).toHaveCount(0)
    }
    await page.getByTestId('review-close').click()
    await expect(page.getByTestId('chip-needs-you')).toHaveText(/5\s*need you/)
    // Opened again with R-9 confirmed: the change is a header, the three still under it.
    await page.getByTestId('review-all').click()
    const group = panel.locator('[data-review-group="R-9"]')
    await expect(group.getByTestId('review-group-head')).toContainText('R-9 was amended since you confirmed what relies on it')
    await expect(group.getByTestId('cause-diff')).toHaveCount(1)
    await expect(group.locator('[data-review-item]')).toHaveCount(3)
    await expect(panel.locator('[data-review-item="R-9"]')).toHaveCount(0)
    await page.keyboard.press('Escape')
  })

  test('board tiles in a row share one height, and a long list ends in "and N more"', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.goto(pageScale())
    const tile = (k: string) => page.locator(`[data-tile="${k}"]`)
    await expect(tile('decisions').getByTestId('tile-more')).toHaveText(/and \d+ more →/)
    const heights = await Promise.all(['problem', 'today', 'decisions'].map(async k => (await tile(k).boundingBox())!.height))
    expect(new Set(heights.map(Math.round)).size).toBe(1)
    expect(heights[0]).toBeLessThan(360)
    // Unconfirmed first.
    await expect(tile('decisions').locator('li').first()).toHaveAttribute('data-ref', 'D-13')
    await expect(tile('decisions').locator('.badges .tag').first()).toHaveText(/\d+ to confirm/)
  })

  test('a needs-reconfirm status fits inside the requirements status column at 1440 and 1280 wide', async ({ page }) => {
    // R-8 was confirmed, and its text changed after that.
    confirmedOtherWords(SCALE, 'R-8')
    for (const width of [1440, 1280]) {
      await page.setViewportSize({ width, height: 900 })
      await page.goto(pageScale('?view=workbook&section=requirements'))
      const cell = page.locator('tr[data-ref="R-8"] td').last()
      const pill = cell.locator('[data-status="needs_reconfirm"]')
      await expect(pill).toBeVisible()
      const [c, b] = [(await cell.boundingBox())!, (await pill.boundingBox())!]
      expect(b.x + b.width, `at ${width}`).toBeLessThanOrEqual(c.x + c.width)
      expect(await pill.evaluate(e => e.scrollWidth <= e.clientWidth), `at ${width}`).toBe(true)
    }
  })

  test('a requirement that needs him links to Review and confirm, opened at that row', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(pageScale('?view=workbook&section=requirements'))
    await expect(page.locator('[data-review-at]')).toHaveCount(1) // R-8, changed above; nothing else waits here
    await page.locator('[data-review-at="R-8"]').click()
    const panel = page.getByTestId('review-panel')
    await expect(panel).toBeVisible()
    await expect(panel.locator('[data-review-item="R-8"]')).toBeInViewport()
    await page.keyboard.press('Escape')
    await expect(panel).toHaveCount(0)
  })

  test('the diagram\'s full screen control sits below the drawing, never on it', async ({ page }) => {
    await page.goto(page4272('?view=workbook&section=backend'))
    const drawing = (await page.getByTestId('mermaid').first().boundingBox())!
    const button = (await page.getByTestId('diagram-open').first().boundingBox())!
    expect(button.y).toBeGreaterThanOrEqual(drawing.y + drawing.height)
  })

  test('open points on this page lists only open points, and a resolved one is a quiet decided line', async ({ page }) => {
    await page.goto(pageScale('?view=workbook&section=requirements'))
    await expect(page.getByTestId('open-points')).toHaveCount(0)
    await expect(page.locator('[data-decided-point="Q-4"]')).toContainText('decided → D-4')
    // Q-16 was withdrawn: it is neither open nor decided.
    await expect(page.locator('[data-open-point="Q-16"], [data-decided-point="Q-16"]')).toHaveCount(0)
  })

  test('C confirms the selected item and the list moves on to the next', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(pageScale('?view=workbook&section=decisions&item=D-23'))
    const d = page.locator('[data-detail="D-23"]')
    // R-8 was amended above and D-23 answers it, so C takes R-8 first.
    await expect(d.getByTestId('detail-confirm')).toHaveText('✓ Confirm R-8, then D-23')
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect(page.getByTestId('notice')).toHaveText('Confirmed 2 items.')
    await expect(page.locator('[data-decision-row="D-23"]')).toHaveCount(0)
    await expect(page.locator('[data-detail]')).toBeVisible()
    await page.locator('[data-tab="all"]').click()
    await page.locator('[data-decision-row="D-23"]').click()
    await expect(page.locator('[data-detail="D-23"] .dh .tag')).toHaveText('Confirmed')
    await expect(page.locator('[data-detail="D-23"]').getByTestId('detail-confirm')).toHaveCount(0)
  })

  test('where the agent set its own words they show, and where it did not the pages still read', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 1000 })
    // DEV-4272: the agent set summaries, labels, code refs and a frame's point.
    await page.goto(page4272())
    await expect(page.locator('[data-tile="backend"] [data-tile-summary]')).toHaveText('1a: full orders, changed lines or day sheets · 1b: feed or order stream')
    await page.goto(page4272('?view=workbook&section=backend'))
    await expect(page.locator('[data-section="plan"] [data-test="nav-stat"]')).toHaveText('waits on DEV-4353')
    const refs = page.getByTestId('code-refs')
    await expect(refs.locator('[data-code-ref]')).toHaveCount(3)
    await expect(refs.locator('[data-code-ref="badges.rs:20-80"]')).toContainText('used by both screens')
    await expect(page.locator('[data-test="notes"]')).toHaveCount(0) // every back-end note here is a ref, listed once
    await page.goto(page4272('?view=conversation&point=Q-3'))
    await expect(page.getByTestId('conversation-thread').locator('[data-test="message-label"].own')).toHaveText(['corrected question'])
    const rail = page.getByTestId('point-figures')
    await expect(rail).toHaveAttribute('data-linked', 'true')
    await expect(rail.locator('[data-figure]')).toHaveCount(1)
    await expect(rail).toContainText('The order card')
    // The sample at scale: the agent set none of them.
    await page.goto(pageScale())
    await expect(page.locator('[data-tile-summary]')).toHaveCount(0)
    await expect(page.locator('[data-tile="backend"] li').first()).toHaveText('1 sheet.')
    await page.goto(pageScale('?view=workbook&section=backend'))
    await expect(page.getByTestId('nav-stat').first()).toBeVisible()
    const stats = await page.getByTestId('nav-stat').allTextContents()
    expect(stats.length).toBeGreaterThan(5)
    for (const t of stats) expect(t).not.toMatch(/\bitems?\b/)
    await expect(page.getByTestId('code-refs')).toHaveCount(0)
    await expect(page.locator('[data-test="message-label"].own')).toHaveCount(0)
    await page.goto(pageScale('?view=conversation&point=Q-1'))
    await expect(page.getByTestId('point-figures')).toHaveCount(0)
    await expect(page.getByTestId('context-rail')).toContainText('Criteria')
  })

  test('a diagram opens full screen, zooms, pans, fits and closes on Escape', async ({ page }) => {
    await page.goto(pageScale('?view=workbook&section=backend'))
    const sheet = page.locator('article[data-ref="S-1"]')
    await expect(sheet.getByTestId('mermaid').locator('svg')).toBeVisible()
    await sheet.getByTestId('mermaid').click()
    const overlay = page.getByTestId('diagram-overlay')
    await expect(overlay).toBeVisible()
    const scale = async () => Number(await overlay.getAttribute('data-scale'))
    const fitted = await scale()
    await page.getByTestId('diagram-zoom-in').click()
    expect(await scale()).toBeCloseTo(fitted * 1.25, 2)
    const stage = (await page.getByTestId('diagram-stage').boundingBox())!
    await page.mouse.move(stage.x + stage.width / 2, stage.y + stage.height / 2)
    await page.mouse.wheel(0, -400)
    await expect.poll(scale).toBeGreaterThan(fitted * 1.3)
    const holder = overlay.locator('.holder')
    const before = await holder.getAttribute('style')
    await page.mouse.down()
    await page.mouse.move(stage.x + stage.width / 2 + 120, stage.y + stage.height / 2 + 60, { steps: 4 })
    await page.mouse.up()
    expect(await holder.getAttribute('style')).not.toBe(before)
    await page.getByTestId('diagram-fit').click()
    expect(await scale()).toBeCloseTo(fitted, 3)
    await page.keyboard.press('Escape')
    await expect(overlay).toHaveCount(0)
  })

  // ------------------------------------------- 0.4.2: the poll never moves the thread

  test('a poll does not move the panel while he is scrolled up', async ({ page }) => {
    for (let i = 1; i <= 24; i++) agent('say', '--session', SLUG, `History line ${i}: what the agent looked at, and what it found there, at some length.`)
    await page.goto(page1290())
    const thread = page.getByTestId('agent-thread')
    await expect(thread.locator('[data-message]').last()).toContainText('History line 24')
    // He scrolls up to read.
    await thread.evaluate((e) => { e.scrollTop = 120 })
    const top = await thread.evaluate(e => e.scrollTop)
    expect(top).toBe(120)
    // Two polls with nothing new, then one that brings a message, then another.
    await page.waitForTimeout(6500)
    expect(await thread.evaluate(e => e.scrollTop)).toBe(top)
    agent('say', '--session', SLUG, 'A new finding while you were reading.')
    await expect(page.getByTestId('new-pill')).toHaveText('1 new ↓', { timeout: 8000 })
    await page.waitForTimeout(3500)
    expect(await thread.evaluate(e => e.scrollTop)).toBe(top)
    // The pill takes him to the newest, and goes.
    await page.getByTestId('new-pill').click()
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
    await expect(page.getByTestId('new-pill')).toHaveCount(0)
  })

  test('at the bottom, a new message scrolls into view', async ({ page }) => {
    await page.goto(page1290())
    const thread = page.getByTestId('agent-thread')
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
    agent('say', '--session', SLUG, 'Followed to the bottom.')
    await expect(thread.locator('[data-message]').last()).toContainText('Followed to the bottom.', { timeout: 8000 })
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
    await expect(page.getByTestId('new-pill')).toHaveCount(0)
  })

  test('his own message scrolls into view even when he was scrolled up', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page1290())
    const thread = page.getByTestId('agent-thread')
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
    await thread.evaluate((e) => { e.scrollTop = 0 })
    await page.getByTestId('composer').fill('Where did line 3 come from?')
    await page.getByTestId('send').click()
    await expect(thread.locator('[data-message]').last()).toContainText('Where did line 3 come from?')
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
  })

  test('the conversation thread keeps its place while a poll brings a new message', async ({ page }) => {
    for (let i = 1; i <= 16; i++) agent('say', '--session', D4272, '--section', 'backend', '--ref', 'Q-2', `On 1b, note ${i}: one more thing the feed would need to carry.`)
    await page.goto(page4272('?view=conversation&point=Q-2'))
    const thread = page.getByTestId('conversation-thread')
    await expect(thread.locator('[data-message]').last()).toContainText('note 16')
    await thread.evaluate((e) => { e.scrollTop = 200 })
    const top = await thread.evaluate(e => e.scrollTop)
    agent('say', '--session', D4272, '--section', 'backend', '--ref', 'Q-2', 'On 1b, one more.')
    await expect(page.getByTestId('new-pill')).toHaveText('1 new ↓', { timeout: 8000 })
    await page.waitForTimeout(3500)
    expect(await thread.evaluate(e => e.scrollTop)).toBe(top)
  })

  // ------------------------------------------------- 0.5.1: Focus and the growing composer

  test('Focus folds the Board into a pinned column, and Esc brings it back with the thread where it was', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(page1290())
    const panel = page.getByTestId('agent-panel')
    const thread = page.getByTestId('agent-thread')
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
    await thread.evaluate((e) => { e.scrollTop = 120 })
    await page.getByTestId('focus').click()
    await expect(panel).toHaveAttribute('data-mode', 'focus')
    await expect(page.getByTestId('board')).toHaveCount(0)
    const pinned = page.getByTestId('pinned')
    await expect(pinned).toHaveAttribute('data-pinned', 'board')
    await expect(pinned.getByTestId('exit-pinned')).toHaveText('← Full Board · Esc')
    await expect(pinned.getByTestId('pinned-needs-you')).toContainText('need you')
    // The thread takes the width, beside the questions rail, and has not moved.
    expect((await panel.boundingBox())!.width).toBeGreaterThan(1000)
    expect(await thread.evaluate(e => e.scrollTop)).toBe(120)
    // A tile peeks in place.
    await pinned.locator('[data-section="requirements"]').click()
    await expect(pinned.getByTestId('tile-peek')).toContainText('criteria')
    // While focused and scrolled up, a new message is counted, and the count survives Esc.
    agent('say', '--session', SLUG, 'Said while you were focused.')
    await expect(page.getByTestId('new-pill')).toHaveText('1 new ↓', { timeout: 8000 })
    await page.keyboard.press('Escape')
    await expect(panel).toHaveAttribute('data-mode', 'docked')
    await expect(page.getByTestId('board')).toBeVisible()
    await expect(page.getByTestId('new-pill')).toHaveText('1 new ↓')
    expect(await thread.evaluate(e => e.scrollTop)).toBe(120)
  })

  test('workbook focus pins the page peek and the sections, puts this page\'s questions first, and stays on when the section changes', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(page4272('?view=workbook&section=backend'))
    await page.getByTestId('focus').click()
    const pinned = page.getByTestId('pinned')
    await expect(pinned).toHaveAttribute('data-pinned', 'workbook')
    await expect(pinned.getByTestId('exit-pinned')).toHaveText('← Back end page · Esc')
    await expect(pinned.getByTestId('nav-here')).toHaveText('you are here')
    // The same count words as the docked nav.
    await expect(pinned.locator('[data-section="plan"] [data-test="nav-stat"]')).toHaveText('waits on DEV-4353')
    const rail = page.getByTestId('rail')
    await expect(rail.locator('[data-open-point]').first()).toHaveAttribute('data-open-point', 'Q-1')
    await expect(rail.getByTestId('rail-elsewhere')).toHaveText('Elsewhere · 1')
    await expect(page.getByTestId('tied-to')).toHaveText(/^Back end/)
    // Another section: the page and the tie change, and focus stays on.
    await pinned.locator('[data-section="frontend"]').click()
    await expect(page).toHaveURL(/section=frontend/)
    await expect(page.getByTestId('agent-panel')).toHaveAttribute('data-mode', 'focus')
    await expect(page.getByTestId('tied-to')).toHaveText(/^Front end/)
    await expect(pinned.getByTestId('exit-pinned')).toHaveText('← Front end page · Esc')
    // A peek row opens its question in place in the rail.
    await pinned.locator('[data-peek]:not([disabled])').first().click()
    await expect(rail.locator('[data-point]')).toBeVisible()
    await page.getByTestId('exit-focus').click()
    await expect(page.getByTestId('sections')).toBeVisible()
  })

  test('the panel edge widens to 570 and stops there, remembers the width, never turns into focus, and double-click resets', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(page4272())
    const panel = page.getByTestId('agent-panel')
    const edge = page.getByTestId('panel-edge')
    expect(Math.round((await panel.boundingBox())!.width)).toBe(380)
    const e = (await edge.boundingBox())!
    await page.mouse.move(e.x + e.width / 2, e.y + 300)
    await page.mouse.down()
    await page.mouse.move(e.x - 600, e.y + 300, { steps: 8 })
    await expect(page.getByTestId('width-readout')).toContainText('570 px · 1.5× · max')
    await page.mouse.up()
    expect(Math.round((await panel.boundingBox())!.width)).toBe(570)
    await expect(panel).toHaveAttribute('data-mode', 'docked')
    await expect(page.getByTestId('board')).toBeVisible()
    await page.reload()
    await expect(panel).toBeVisible()
    await expect.poll(async () => Math.round((await panel.boundingBox())!.width)).toBe(570)
    await edge.dblclick()
    await expect.poll(async () => Math.round((await panel.boundingBox())!.width)).toBe(380)
  })

  test('the composer grows a row at a time to eight rows, then scrolls, docked and in focus', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(page4272())
    const box = page.getByTestId('agent-panel').getByTestId('composer')
    const size = () => box.evaluate((e: HTMLTextAreaElement) => ({ h: e.clientHeight, sh: e.scrollHeight, lh: Number.parseFloat(getComputedStyle(e).lineHeight) }))
    await box.fill('one line')
    const one = await size()
    await box.fill('one\ntwo\nthree')
    const three = await size()
    expect(three.h - one.h).toBeCloseTo(2 * one.lh, 0)
    await box.fill(Array.from({ length: 12 }, (_, i) => `line ${i + 1}`).join('\n'))
    const capped = await size()
    expect(capped.h).toBeLessThanOrEqual(8 * one.lh + 10)
    expect(capped.h).toBeGreaterThanOrEqual(8 * one.lh - 2)
    expect(capped.sh).toBeGreaterThan(capped.h)
    await expect(page.getByTestId('composer-hint')).toContainText('12 lines')
    await page.getByTestId('focus').click()
    const focused = await size()
    expect(focused.h).toBeCloseTo(capped.h, 0)
    // Shift-Enter adds a line; it does not send.
    await box.fill('first')
    await box.press('Shift+Enter')
    await box.type('second')
    await expect(box).toHaveValue('first\nsecond')
    await box.fill('')
    await page.keyboard.press('Escape')
  })

  test('while he writes, the questions strip folds to one line, and the draft survives Exit focus and switching views', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(page4272())
    const panel = page.getByTestId('agent-panel')
    await expect(panel.getByTestId('asks')).toBeVisible()
    const threadBefore = (await panel.getByTestId('agent-thread').boundingBox())!.height
    await panel.getByTestId('composer').fill('Half a thought about 1b')
    await expect(panel.getByTestId('asks')).toHaveCount(0)
    await expect(panel.getByTestId('asks-folded')).toHaveText(/\d+ questions? for you · folded while you write · show/)
    expect((await panel.getByTestId('agent-thread').boundingBox())!.height).toBeGreaterThan(threadBefore)
    await panel.getByTestId('asks-folded').click()
    await expect(panel.getByTestId('asks')).toBeVisible()
    // Focus and back, then the Workbook and back: the draft is still there.
    await page.getByTestId('focus').click()
    await expect(panel.getByTestId('composer')).toHaveValue('Half a thought about 1b')
    await page.getByTestId('exit-focus').click()
    await page.getByTestId('view-workbook').click()
    await expect(page.getByTestId('sections')).toBeVisible()
    await expect(page.getByTestId('agent-panel').getByTestId('composer')).toHaveValue('Half a thought about 1b')
    await page.getByTestId('view-board').click()
    await expect(page.getByTestId('agent-panel').getByTestId('composer')).toHaveValue('Half a thought about 1b')
    await page.getByTestId('agent-panel').getByTestId('composer').fill('')
    await expect(page.getByTestId('agent-panel').getByTestId('asks')).toBeVisible()
  })

  test('new since you looked marks where the new messages start on the next visit, in both modes', async ({ page }) => {
    agent('say', '--session', SLUG, 'Something from before this visit.')
    await page.goto(page1290())
    const thread = page.getByTestId('agent-thread')
    await expect(thread.locator('[data-message]').last()).toBeInViewport()
    await expect(page.getByTestId('since-marker')).toHaveCount(0)
    await page.waitForTimeout(300)
    agent('say', '--session', SLUG, 'First thing since you looked.')
    agent('say', '--session', SLUG, 'Second thing since you looked.')
    await page.reload()
    const marker = page.getByTestId('since-marker')
    await expect(marker).toHaveText('New since you looked · 2')
    await expect(thread.locator('[data-test="since-marker"] + li')).toContainText('First thing since you looked.')
    // The marker stays where it is through Focus and back.
    await page.getByTestId('focus').click()
    await expect(marker).toHaveText('New since you looked · 2')
    await page.keyboard.press('Escape')
    await expect(marker).toHaveText('New since you looked · 2')
  })

  // --------------------------------------------- 0.5.2: the Choose → Confirm trail

  test('a choice starts a trail in the panel, and the question card shows one line instead of its options', async ({ browser }) => {
    const slug = (agent('session', 'new', '--title', 'Trail sample: offline notes', '--source-text', 'Sample for the trail.') as { slug: string }).slug
    TRAIL = slug
    agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'A note syncs within a minute of signal')
    for (const [n, t] of [[1, 'Sync trigger'], [2, 'Retry backoff'], [3, 'Status icon set'], [4, 'Photo size limit'], [5, 'Conflict naming']] as const) {
      agent('point', 'add', '--session', slug, '--section', 'backend', '--label', String(n), '--title', t, '--question', `${t}?`, '--option', 'A: The simple way', '--option', 'B: The careful way', '--req', 'R-1')
    }
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    await page.goto(`/sessions/${slug}?view=conversation&point=Q-1`)
    await page.locator('[data-choose="Q-1:B"]').click()
    // The card: one line, no options to choose again.
    const note = page.locator('[data-trail-note="Q-1"]')
    await expect(note).toHaveText('Agent writing D-1 → in the panel')
    await expect(page.locator('[data-choose^="Q-1:"]')).toHaveCount(0)
    await note.click()
    await expect(page).not.toHaveURL(/view=conversation/)
    const trail = page.getByTestId('agent-panel').locator('[data-trail="Q-1"]')
    await expect(page.getByTestId('in-flight')).toContainText('In flight · 1')
    await expect(trail.locator('[data-stop]')).toHaveText([/Your choice: B/, /Agent's write-up.*Writing D-1 now/, /Your confirm/])
    await expect(trail.locator('[data-stop]').evaluateAll(es => es.map(e => e.getAttribute('data-owner')))).resolves.toEqual(['done', 'agents', 'todo'])
    // Until the write-up lands, the choice can change.
    await trail.locator('[data-switch="Q-1:A"]').click()
    await expect(trail.locator('[data-stop="choice"]')).toContainText('Your choice: A')
    await trail.locator('[data-switch="Q-1:B"]').click()
    await expect(trail.locator('[data-stop="choice"]')).toContainText('Your choice: B')
  })

  test('the write-up opens under the last stop, waits on him, and confirming it folds the trail into its history', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    agent('decision', 'add', '--session', TRAIL, '--title', 'Sync when signal returns', '--resolves', 'Q-1',
      '--chosen', 'B: The careful way', '--rejected', 'A: The simple way :: loses notes on a flaky link', '--req', 'R-1')
    await page.goto(`/sessions/${TRAIL}`)
    const trail = page.locator('[data-trail="Q-1"]')
    await expect(trail).toHaveAttribute('data-stage', 'waiting')
    await expect(trail.locator('[data-stop]').evaluateAll(es => es.map(e => e.getAttribute('data-owner')))).resolves.toEqual(['done', 'done', 'waiting'])
    await expect(trail.locator('[data-stop="writeup"]')).toContainText('D-1')
    const writeup = trail.getByTestId('trail-writeup')
    await expect(writeup).toContainText('Lost because: loses notes on a flaky link')
    await expect(writeup).toContainText('settles open point 1')
    // R-1 waits too, so the confirm takes it first, bound to what is shown.
    await writeup.locator('[data-trail-confirm="D-1"]').click()
    await expect(page.getByTestId('notice')).toHaveText('Confirmed 2 items.')
    await expect(page.locator('[data-trail="Q-1"]')).toHaveCount(0)
    await expect(page.getByTestId('in-flight')).toHaveCount(0)
    await page.goto(`/sessions/${TRAIL}?view=conversation&point=Q-1`)
    await expect(page.locator('[data-trail-note="Q-1"]')).toHaveText('Decided → D-1')
    // His answer was never read through inbox, but the write-up picked it up; and it is "1", not "Q-1".
    const answer = page.getByTestId('conversation-thread').locator('.msg.choice').last() // he switched B → A → B
    await expect(answer).toContainText('Your answer · 1 ·')
    await expect(answer.getByTestId('read-state')).toHaveText('picked up by the agent')
    await page.locator('[data-trail-note="Q-1"]').click()
    await expect(page).toHaveURL(/section=decisions.*item=D-1|item=D-1.*section=decisions/)
    await expect(page.locator('[data-detail="D-1"]').getByTestId('history').locator('li')).toHaveText([/Your choice: B/, /Agent's write-up/, /You confirmed/])
  })

  test('"That\'s not why" sends the write-up back with his note, the choice stands, and the rewrite comes back to the trail', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    const hash = (agent('session', 'desk', TRAIL) as { points: { ref: string, content_hash: string }[] }).points.find(p => p.ref === 'Q-2')!.content_hash
    const chose = await page.request.post(`/api/sessions/${TRAIL}/points/Q-2/choose`, { headers: { 'content-type': 'application/json', origin: desk.url }, data: { option: 'B', hash } })
    expect(chose.status()).toBe(200)
    agent('inbox', '--session', TRAIL)
    agent('decision', 'add', '--session', TRAIL, '--title', 'Back off on retries', '--resolves', 'Q-2', '--chosen', 'B: The careful way', '--rejected', 'A: The simple way :: it is faster', '--req', 'R-1')
    await page.goto(`/sessions/${TRAIL}`)
    const trail = page.locator('[data-trail="Q-2"]')
    await trail.locator('[data-not-why="D-2"]').click()
    await trail.getByTestId('not-why-note').fill('It was about the battery, not speed')
    await trail.getByTestId('not-why-send').click()
    await expect(page.getByTestId('notice')).toHaveText('Sent D-2 back to the agent. Your choice stands.')
    await expect(trail).toHaveAttribute('data-stage', 'rewriting')
    await expect(trail.locator('[data-stop="writeup"]')).toContainText('Rewriting D-2: you said "It was about the battery, not speed"')
    await expect(trail.locator('[data-stop="choice"]')).toContainText('Your choice: B')
    // The agent reads it with a hint to supersede, not to reopen the choice.
    const inbox = agent('inbox', '--session', TRAIL) as { messages: { intent: string, ref: string, next: string }[] }
    expect(inbox.messages[0]).toMatchObject({ intent: 'not_why', ref: 'D-2' })
    expect(inbox.messages[0]!.next).toContain('--supersedes D-2')
    agent('decision', 'add', '--session', TRAIL, '--title', 'Back off on retries', '--supersedes', 'D-2', '--reason', 'It is better.', '--chosen', 'B: The careful way', '--rejected', 'A: The simple way :: it drains the battery on a dead link', '--req', 'R-1')
    await expect(trail).toHaveAttribute('data-stage', 'waiting', { timeout: 8000 })
    await expect(trail.getByTestId('trail-writeup')).toContainText('D-3')
    await expect(trail.getByTestId('trail-writeup')).toContainText('drains the battery')
  })

  test('three in flight stack in the order chosen, and the Decisions page lists them in its strip', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    const drawn = agent('session', 'desk', TRAIL) as { points: { ref: string, content_hash: string }[] }
    for (const q of ['Q-4', 'Q-3']) {
      const hash = drawn.points.find(p => p.ref === q)!.content_hash
      const r = await page.request.post(`/api/sessions/${TRAIL}/points/${q}/choose`, { headers: { 'content-type': 'application/json', origin: desk.url }, data: { option: 'A', hash } })
      expect(r.status()).toBe(200)
      await page.waitForTimeout(1100) // the record keeps time to the second
    }
    await page.goto(`/sessions/${TRAIL}`)
    const flight = page.getByTestId('in-flight')
    await expect(flight).toContainText('In flight · 3')
    await expect(flight.locator('[data-trail]')).toHaveCount(3)
    const order = await flight.locator('[data-trail]').evaluateAll(es => es.map(e => e.getAttribute('data-trail')))
    expect(order).toEqual(['Q-2', 'Q-4', 'Q-3'])
    await expect(flight.locator('[data-trail="Q-4"] [data-stop="writeup"]')).toContainText('Writing D-4 now')
    await expect(flight.locator('[data-trail="Q-3"] [data-stop="writeup"]')).toContainText('Writing D-5 now')
    // The agent says which it is on.
    agent('activity', '--session', TRAIL, '--section', 'backend', '--item', 'Q-4', 'Writing up 4')
    await expect(flight.locator('[data-trail="Q-4"]').getByTestId('trail-on-it')).toBeVisible({ timeout: 8000 })
    await page.goto(`/sessions/${TRAIL}?view=workbook&section=decisions`)
    const strip = page.getByTestId('decisions-in-flight')
    await expect(strip.locator('[data-flight]')).toHaveCount(3)
    await expect(strip.locator('[data-flight="Q-2"]')).toContainText('D-3 · waits on you')
    await expect(strip.locator('[data-flight="Q-4"]')).toContainText('agent writing now')
    await strip.locator('[data-flight="Q-2"]').click()
    await expect(page.locator('[data-detail="D-3"]')).toBeVisible()
  })

  test('when the in-flight list is capped it says how many more are below, and the pill goes at the end', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 760 })
    await page.goto(`/sessions/${TRAIL}`)
    const flight = page.getByTestId('in-flight')
    await expect(flight.locator('[data-trail]')).toHaveCount(3)
    const more = page.getByTestId('in-flight-more')
    await expect(more).toHaveText(/^\+[12] more ↓$/)
    const scroller = await flight.evaluate(e => e.scrollHeight > e.clientHeight)
    expect(scroller).toBe(true)
    // Each click brings the next one in; at the end the pill goes.
    // On a slow machine the pill can go while the click is on its way, which is what it should do.
    await expect.poll(async () => {
      if (await more.count()) await more.click({ timeout: 1000 }).catch(() => {})
      return more.count()
    }, { intervals: [600] }).toBe(0)
    await expect(flight.locator('[data-trail]').last()).toBeInViewport()
    // With room for all three, there is no pill.
    await page.setViewportSize({ width: 1440, height: 1700 })
    await expect(more).toHaveCount(0)
  })

  test('with the panel at 570 the Board\'s Shape area goes two by two, and every area across at 380', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    const cols = () => page.getByTestId('shape-grid').evaluate(e => getComputedStyle(e).gridTemplateColumns.split(' ').length)
    await page.goto(page4272())
    await page.evaluate(k => localStorage.setItem(k, '380'), `dd:panel-width:${D4272}`)
    await page.reload()
    await expect(page.locator('[data-test="shape-grid"] [data-tile]').first()).toBeVisible()
    const areas = await page.locator('[data-test="shape-grid"] [data-tile]').count()
    expect(areas).toBeGreaterThan(2)
    await expect.poll(cols).toBe(areas)
    await page.evaluate(k => localStorage.setItem(k, '570'), `dd:panel-width:${D4272}`)
    await page.reload()
    await expect.poll(cols).toBe(2)
    const tile = (await page.locator('[data-tile="backend"]').boundingBox())!
    expect(tile.width).toBeGreaterThan(240) // about 135 px each, four across, before
    await page.locator('[data-test="panel-edge"]').dblclick()
  })

  // ------------------------------------------- 0.5.5: basic markdown in the chat

  test('an agent message with a link, bold and a bullet list renders as markdown in the agent panel, at 380 and at 570', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.setViewportSize({ width: 1440, height: 1000 })
    agent('say', '--session', SLUG, 'The **snooze window** ends at the next round.\nTwo things to check:\n\n- the [round notes](https://example.com/rounds/7)\n- the timer at https://example.com/a/very/long/path/that/should/wrap/inside/the/panel/never/past/it\n\nNot a link: [click](javascript:alert(1)), [data](data:text/html,x), [file](file:///etc/hosts) and <b>raw</b> <img src=x onerror=alert(1)><script>alert(2)</script>.')
    await page.goto(page1290())
    const panel = page.getByTestId('agent-panel')
    for (const width of [380, 570]) {
      await page.evaluate(([k, w]) => localStorage.setItem(k!, w!), [`dd:panel-width:${SLUG}`, String(width)])
      await page.reload()
      const body = panel.getByTestId('agent-thread').locator('[data-test="message-body"]').last()
      await expect(body.locator('strong')).toHaveText('snooze window')
      await expect(body.locator('ul li')).toHaveCount(2)
      // The single newline still breaks the line, as plain text did.
      await expect(body.locator('p').first().locator('br')).toHaveCount(1)
      const link = body.getByRole('link', { name: 'round notes' })
      await expect(link).toHaveAttribute('href', 'https://example.com/rounds/7')
      await expect(link).toHaveAttribute('target', '_blank')
      await expect(link).toHaveAttribute('rel', 'noopener noreferrer')
      await expect(body.locator('a')).toHaveCount(2) // the bare URL is linked; javascript: is not
      await expect(body).toContainText('[click](javascript:alert(1))')
      await expect(body).toContainText('<b>raw</b>')
      await expect(body.locator('b, img, script')).toHaveCount(0)
      expect(await body.evaluate(e => [...e.querySelectorAll('*')].some(x => [...x.attributes].some(a => a.name.startsWith('on'))))).toBe(false)
      // Fits the panel: no top margin, body size, and the long URL wraps inside it.
      expect(await body.locator('p').first().evaluate(e => getComputedStyle(e).marginTop)).toBe('0px')
      expect(await body.evaluate(e => getComputedStyle(e).fontSize)).toBe('13.5px')
      const box = (await body.boundingBox())!
      const pbox = (await panel.boundingBox())!
      expect(Math.round(pbox.width)).toBe(width)
      expect(box.x + box.width).toBeLessThanOrEqual(pbox.x + pbox.width)
      expect(await panel.getByTestId('agent-thread').evaluate(e => e.scrollWidth <= e.clientWidth)).toBe(true)
    }
    await page.locator('[data-test="panel-edge"]').dblclick()
  })

  test('his own messages stay plain text in the chat', async ({ browser }) => {
    const page = await developerPage(browser)
    await page.goto(page1290())
    await page.getByTestId('composer').fill('Is **this** bold?')
    await page.getByTestId('send').click()
    const last = page.getByTestId('agent-thread').locator('[data-message]').last()
    await expect(last).toContainText('Is **this** bold?')
    await expect(last.locator('strong')).toHaveCount(0)
  })

  // ------------------------------------------- 0.6.0: closing a session out

  test('closing lists the unconfirmed items, records Shipped, and the session reads as closed until reopened', async ({ browser }) => {
    const slug = closeOutSession('DEV-4401', 'Export a review as a spreadsheet')
    const page = await developerPage(browser)
    await page.goto(`/sessions/${slug}`)
    await page.getByTestId('close-open').click()
    const sheet = page.getByTestId('close-sheet')
    await expect(sheet.locator('[data-unfinished]')).toHaveCount(5) // R-1, R-2, D-1 unconfirmed; Q-1 open; R-2 a gap
    await expect(sheet.locator('[data-unfinished="Q-1"]')).toContainText('open point')
    await expect(sheet.locator('[data-unfinished="D-1"]')).toContainText('unconfirmed')
    await expect(sheet.getByTestId('close-submit')).toBeDisabled()
    await expect(sheet.getByTestId('close-why')).toHaveText('Pick Shipped or Dropped first')
    await sheet.locator('[data-outcome="shipped"]').check()
    await expect(sheet.getByTestId('close-submit')).toHaveText('Close with 3 unconfirmed, 1 open point, 1 gap')
    await sheet.getByTestId('close-note').fill('Shipped in the November release')
    await sheet.getByTestId('close-submit').click()
    await expect(sheet).toHaveCount(0)
    await expect(page.getByTestId('closed-line')).toHaveText(/^Closed · Shipped · \d+ \w{3} · Shipped in the November release$/)
    // Read-only, with the reason on screen.
    await expect(page.getByTestId('close-open')).toHaveCount(0)
    await expect(page.getByTestId('composer')).toBeDisabled()
    await expect(page.getByTestId('composer')).toHaveAttribute('placeholder', 'Closed: reopen the session to write to the agent.')
    await expect(page.getByTestId('review-all')).toHaveCount(0)
    // One banner, and nothing on the closed session shouts for action: no amber need-you
    // chip, no "question for you", no amber tile chips, no amber nav counts.
    await expect(page.getByTestId('notice')).toHaveCount(0)
    const chip = page.getByTestId('chip-needs-you')
    await expect(chip).toContainText('4 left open at close')
    await expect(chip).not.toHaveClass(/live/)
    await expect(chip).not.toContainText('need you')
    await expect(page.getByTestId('agent-panel')).not.toContainText(/questions? for you/i)
    await expect(page.getByTestId('asks-heading')).toHaveText('Left open at close · 1')
    await expect(page.locator('[data-test="tile-badge"].open, [data-test="tile-badge"].gap')).toHaveCount(0)
    await page.goto(`/sessions/${slug}?view=workbook&section=requirements`)
    await expect(page.locator('[data-test="nav-stat"]').first()).toBeVisible()
    await expect(page.locator('[data-test="nav-stat"].open, [data-test="nav-stat"].gap')).toHaveCount(0)
    await page.goto(`/sessions/${slug}`)
    // The agent is refused, with a message that names the outcome; reads still work.
    expect(agentRefused('say', '--session', slug, 'one more thing')).toContain(`session ${slug} is closed (shipped `)
    expect((agent('session', 'show', slug) as { session: { closed: { outcome: string } } }).session.closed.outcome).toBe('shipped')
    const inbox = agent('inbox', '--session', slug, '--wait') as { closed: { outcome: string } }
    expect(inbox.closed.outcome).toBe('shipped')
    // Reopen: writes work again, and the history keeps both.
    await page.getByTestId('reopen').click()
    await expect(page.getByTestId('closed-banner')).toHaveCount(0)
    await expect(page.getByTestId('composer')).toBeEnabled()
    agent('say', '--session', slug, 'Back on it.')
    const desk = agent('session', 'desk', slug) as { closes: { event: string }[] }
    expect(desk.closes.map(e => e.event)).toEqual(['closed', 'reopened'])
  })

  test('the agent suggests closing, and its chip opens the Close sheet with Dropped picked', async ({ browser }) => {
    const slug = closeOutSession('DEV-4402', 'Archive old review rounds')
    agent('session', 'suggest-close', '--session', slug, '--outcome', 'dropped', '--reason', 'Superseded by the retention policy work')
    const page = await developerPage(browser)
    await page.goto(`/sessions/${slug}`)
    await expect(page.getByTestId('suggest-chip')).toHaveText('Agent suggests closing: Dropped')
    const card = page.getByTestId('agent-panel').getByTestId('suggest-card')
    await expect(card).toContainText('Close as Dropped?')
    await expect(card).toContainText('Superseded by the retention policy work')
    await page.getByTestId('suggest-chip').click()
    const sheet = page.getByTestId('close-sheet')
    await expect(sheet.locator('[data-outcome="dropped"]')).toBeChecked()
    await expect(sheet.getByTestId('close-submit')).not.toHaveClass(/accept/)
    await sheet.getByTestId('close-submit').click()
    await expect(page.getByTestId('closed-line')).toHaveText(/^Closed · Dropped · \d+ \w{3}$/)
    await expect(page.getByTestId('suggest-chip')).toHaveCount(0)
    await expect(card).toContainText('No longer open')
    expect(agentRefused('session', 'suggest-close', '--session', slug, '--outcome', 'shipped', '--reason', 'x')).toContain('is closed (dropped ')
  })

  test('home shows Active by default, Closed in its own tab, and search finds a closed session by ticket', async ({ page }) => {
    await page.goto('/')
    await expect(page.getByTestId('tab-active')).toHaveAttribute('aria-selected', 'true')
    const active = page.getByTestId('sessions')
    await expect(active.locator(`tr[data-slug="${SLUG}"]`)).toHaveCount(1)
    await expect(active).toContainText('DEV-4401') // closed, then reopened
    await expect(active).not.toContainText('DEV-4402')
    await expect(page.getByTestId('tab-closed')).toContainText('Closed (1)')
    await page.getByTestId('tab-closed').click()
    const closed = page.getByTestId('closed-sessions')
    await expect(closed.locator('tr[data-slug]')).toHaveCount(1) // DEV-4401 was reopened
    await expect(closed.locator('tr[data-slug]').first()).toContainText('DEV-4402')
    await expect(closed.getByTestId('outcome')).toHaveText(['Dropped'])
    await page.getByTestId('tab-active').click()
    await page.getByTestId('session-search').fill('DEV-4402')
    await expect(page.getByTestId('no-rows')).toContainText('Nothing in Active matches')
    await page.getByTestId('other-tab').click()
    await expect(page.getByTestId('closed-sessions').locator('tr[data-slug]')).toHaveCount(1)
    await expect(page.getByTestId('closed-sessions')).toContainText('Archive old review rounds')
    await page.getByTestId('session-search').fill('retention')
    await expect(page.getByTestId('no-rows')).toBeVisible() // the reason is a suggestion, not the close note
  })

  test('the Delivery PR link is clickable in a new tab', async ({ browser }) => {
    const slug = closeOutSession('DEV-4403', 'Name the export columns')
    expect(agentRefused('session', 'set', '--session', slug, '--pr', 'javascript:alert(1)')).toContain('must be an https URL')
    agent('session', 'set', '--session', slug, '--pr', 'https://github.com/example/review-desk/pull/42')
    const page = await developerPage(browser)
    await page.goto(`/sessions/${slug}`)
    const tileCard = page.getByTestId('board').getByTestId('pr-card')
    await expect(tileCard).toContainText('PR #42')
    await expect(tileCard).toHaveAttribute('target', '_blank')
    await expect(tileCard).toHaveAttribute('rel', 'noopener noreferrer')
    await expect(page.getByTestId('top-pr')).toHaveAttribute('href', 'https://github.com/example/review-desk/pull/42')
    await page.goto(`/sessions/${slug}?view=workbook&section=delivery`)
    const card = page.locator('[data-page="delivery"]').getByTestId('pr-card')
    await expect(card).toHaveAttribute('href', 'https://github.com/example/review-desk/pull/42')
    await expect(card).toHaveAttribute('target', '_blank')
    await expect(card).toHaveAttribute('rel', 'noopener noreferrer')
    await expect(card).toContainText('example/review-desk')
  })

  test('a URL the agent writes in a note is a link that opens in a new tab', async ({ page }) => {
    const slug = closeOutSession('DEV-4404', 'Spreadsheet column widths')
    agent('entry', 'add', '--session', slug, '--section', 'delivery', '--text', 'Release notes at https://example.com/notes/4404', '--detail', 'see [the runbook](https://example.com/runbook) and [this](javascript:alert(1))')
    await page.goto(`/sessions/${slug}?view=workbook&section=delivery`)
    const note = page.locator('[data-page="delivery"] li[data-ref]').filter({ hasText: 'Release notes' })
    const links = note.locator('a')
    await expect(links).toHaveCount(2)
    await expect(links.first()).toHaveAttribute('href', 'https://example.com/notes/4404')
    await expect(links.first()).toHaveAttribute('target', '_blank')
    await expect(links.nth(1)).toHaveAttribute('rel', 'noopener noreferrer')
    await expect(note).toContainText('[this](javascript:alert(1))')
  })
  // ------------------------------------------- 0.6.1: markdown everywhere an agent writes

  test('agent text renders formatted in the Conversation, Decisions, Workbook and Board views, and titles drop their markers', async ({ page }) => {
    const slug = (agent('session', 'new', '--title', 'Export **column** widths', '--ticket', 'DEV-4405', '--source-text', 'Invented for the markdown tests.') as { slug: string }).slug
    const LINK = '[the spec](https://example.com/spec/4405)'
    agent('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', `The export keeps **every** column, per ${LINK}`)
    const opts = join(mkdtempSync(join(tmpdir(), 'dd-md-')), 'options.json')
    writeFileSync(opts, JSON.stringify([
      { label: 'A', title: '**Fixed** widths', summary: 'Widths are **fixed** per column. See [the notes](https://example.com/notes)', cost: '- One **lookup** table\n- A `width` field', undo: 'Easy: drop the **table**' },
      { label: 'B', title: 'Auto widths', summary: 'Measured from the data', cost: 'Slower on _large_ sheets', undo: 'Hard' },
    ]))
    agent('point', 'add', '--session', slug, '--section', 'backend', '--label', '1a', '--title', '**Fixed** or auto', '--question', 'Which **widths** first?', '--context', `Today every column is **80px**; see ${LINK}.`, '--options-file', opts, '--req', 'R-1')
    agent('decision', 'add', '--session', slug, '--title', 'Where the **widths** live', '--context', `Settled in the **spike**, per ${LINK}`, '--chosen', 'Server: one **place** to read', '--rejected', 'Browser: no server work :: large sheets **stall** the tab', '--req', 'R-1')
    const png = join(mkdtempSync(join(tmpdir(), 'dd-md-')), 'f.png')
    writeFileSync(png, Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64'))
    agent('figure', 'add', '--session', slug, '--section', 'frontend', '--png', png, '--title', 'The **empty** sheet', '--caption', `**Empty** state, per ${LINK}`)
    agent('entry', 'add', '--session', slug, '--section', 'plan', '--text', `**First** the lookup table, per ${LINK}`)

    const formatted = async (el: ReturnType<Page['locator']>, bold: string, link = true) => {
      await expect(el.locator('strong').first()).toHaveText(bold)
      await expect(el).not.toContainText('**')
      if (!link) return
      const a = el.locator('a').first()
      await expect(a).toHaveAttribute('href', /^https:\/\/example\.com\//)
      await expect(a).toHaveAttribute('target', '_blank')
      await expect(a).toHaveAttribute('rel', 'noopener noreferrer')
    }

    // Conversation: the point's context, and each option's summary, cost and undo.
    await page.goto(`/sessions/${slug}?view=conversation&point=Q-1`)
    const main = page.locator('[data-thread="Q-1"]')
    await expect(main.locator('h1')).toHaveText('Which widths first?')
    await formatted(main.locator('[data-field="point-context"]'), '80px')
    const a = main.locator('[data-option="A"]')
    await expect(a.locator('h3')).toHaveText('Fixed widths')
    await formatted(a.locator('[data-field="option-summary"]'), 'fixed')
    await formatted(a.locator('[data-field="option-cost"]'), 'lookup', false)
    await expect(a.locator('[data-field="option-cost"] li')).toHaveCount(2)
    await expect(a.locator('[data-field="option-cost"] code')).toHaveText('width')
    await formatted(a.locator('[data-field="option-undo"]'), 'table', false)
    await expect(page.locator('[data-point-row="Q-1"]')).toContainText('Fixed or auto')
    await expect(page.locator('[data-point-row="Q-1"]')).not.toContainText('**')

    // Decisions: the context and the reasons, chosen and rejected.
    await page.goto(`/sessions/${slug}?view=workbook&section=decisions&item=D-1`)
    const detail = page.locator('[data-detail="D-1"]')
    await expect(detail.locator('h2')).toContainText('Where the widths live')
    await expect(detail.locator('h2')).not.toContainText('**')
    await formatted(detail.locator('[data-field="decision-context"]'), 'spike')
    await formatted(detail.locator('.opt.chosen [data-field="decision-reason"]'), 'place', false)
    await formatted(detail.locator('[data-field="rejected-reason"]'), 'stall', false)

    // Workbook: the requirement's text, a frame's caption, the option table's cost.
    await page.goto(`/sessions/${slug}?view=workbook&section=requirements`)
    await formatted(page.locator('tr[data-ref="R-1"] [data-field="requirement"]'), 'every')
    await page.goto(`/sessions/${slug}?view=workbook&section=frontend`)
    const frame = page.locator('figure[data-ref="F-1"]')
    await expect(frame.locator('b')).toHaveText('The empty sheet')
    await formatted(frame.locator('[data-field="caption"]'), 'Empty')
    await page.goto(`/sessions/${slug}?view=workbook&section=backend`)
    const table = page.locator('[data-option-table="Q-1"]')
    await expect(table.locator('h3')).toHaveText('1a · Fixed or auto')
    await formatted(table.locator('[data-option="A"] [data-field="option-cost"]'), 'lookup', false)
    await formatted(table.locator('[data-option="A"] [data-field="option-summary"]'), 'fixed')

    // Board: a tile line is formatted, and its link is words only, since the tile is a button.
    await page.goto(`/sessions/${slug}`)
    await expect(page.locator('h1')).toHaveText('Everything we know about DEV-4405')
    const line = page.locator('[data-tile="plan"] [data-field="tile-line"]').first()
    await formatted(line, 'First', false)
    await expect(line).toContainText('the spec')
    await expect(line.locator('a')).toHaveCount(0)
    await expect(page.getByTestId('board').locator('button a')).toHaveCount(0)

    // Raw HTML in a field stays text, here as everywhere.
    agent('entry', 'add', '--session', slug, '--section', 'plan', '--text', 'Then <b>raw</b> <img src=x onerror=alert(1)>')
    await page.reload()
    const raw = page.locator('[data-tile="plan"] [data-field="tile-line"]').filter({ hasText: 'raw' })
    await expect(raw).toContainText('<b>raw</b>')
    await expect(raw.locator('b, img')).toHaveCount(0)
  })

  // ------------------------------------------------- 0.7.0: project mode (see project.spec.ts)
  test('a cross-area link does not hold up Confirm: only this area\'s requirements come first', async ({ browser }) => {
    // The sample project from seed.mjs: P-04 in stops answers R-1, R-2 and timetables' TRM:FR-T07.
    const page = await developerPage(browser)
    await page.goto('/sessions/stops-and-opening-hours?view=workbook&section=decisions&item=D-1')
    await expect(page.locator('[data-detail="D-1"] [data-chip="link"]')).toContainText('TRM:FR-T07 · timetables')
    await expect(page.getByTestId('detail-confirm')).toHaveText('✓ Confirm R-1, R-2, then D-1')
    await page.close()
  })
})
