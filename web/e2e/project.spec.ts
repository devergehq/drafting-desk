import type { Page } from '@playwright/test'

import { agent, developerPage, expect, test } from './desk'
import { READ } from './playwright.config'
import { PROJECT } from './project.mjs'

// Project mode (0.7.0), on the project seed.mjs seeded through the CLI: three areas, one
// held; a ruling, two questions, a rule and a pattern that depends on it across areas.
// Confirming across areas is in desk.spec.ts.
const STOPS = 'stops-and-opening-hours'
const TIMETABLES = 'timetables-and-seasons'
const P = `/projects/${PROJECT}`

test.use({ store: 'project' })

/** Fail the test on any script error or console error the page reports. */
function watch(page: Page): string[] {
  const errors: string[] = []
  page.on('pageerror', e => errors.push(String(e)))
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()) })
  return errors
}

test.describe.serial('project mode, end to end', () => {
  test('the home page puts the area sessions under their project', async ({ page }) => {
    const errors = watch(page)
    await page.goto('/')
    const block = page.locator(`[data-test="sessions"] tbody[data-project="${PROJECT}"]`)
    const link = block.getByTestId('project-link')
    await expect(link).toHaveText('Sample tram timetable')
    await expect(link).toHaveAttribute('href', `/projects/${PROJECT}`)
    await expect(block.getByTestId('project-line')).toHaveText('3 areas · 6 keys: 3 as spec, 1 varied, 1 open, 1 held · 8 need you')
    await expect(block.locator('tr[data-slug]')).toHaveCount(3)
    await expect(block.locator('tr[data-slug="home-depots"] .tag.held')).toHaveText('held')
    // Sessions with no project still list, under their own heading.
    await expect(page.locator('[data-test="sessions"] tr[data-slug="dev-1290-snooze-a-finding-until-the-next-round"]')).toBeVisible()
    expect(errors).toEqual([])
  })

  test('the registers count keys, rank the inbox by key, and draw a held area dashed', async ({ page }) => {
    const errors = watch(page)
    await page.goto(`${P}/registers`)
    const keys = page.getByTestId('project-keys')
    await expect(keys.locator('[data-key-status="as_spec"] b')).toHaveText('3')
    await expect(keys.locator('[data-key-status="varied"] b')).toHaveText('1')
    await expect(keys.locator('[data-key-status="open"] b')).toHaveText('1')
    await expect(keys.locator('[data-key-status="held"] b')).toHaveText('1')
    await expect(page.getByTestId('keys-covered')).toContainText('3 / 6')

    // Requirements and decisions read by their key or alias, so he confirms by key.
    const first = page.locator('[data-test="project-inbox"] li').first()
    await expect(first.locator('.iref')).toHaveText('timetables · TRM:FR-T07 · R-1')
    await expect(first).toContainText('blocks 2')
    await expect(page.locator('[data-inbox="timetables/D-1"] .iref')).toHaveText('timetables · INV-01 · D-1')
    await expect(page.locator('[data-inbox="stops/D-1"] a')).toHaveAttribute('href', `/sessions/${STOPS}?view=workbook&section=decisions&item=D-1`)

    const held = page.locator('[data-area="depots"]')
    await expect(held).toHaveAttribute('data-held', '')
    await expect(held.getByTestId('held')).toHaveText('held')
    await expect(held).toHaveCSS('border-top-style', 'dashed')
    await expect(page.locator('[data-area="stops"]')).toHaveCSS('border-top-style', 'solid')
    expect(errors).toEqual([])
  })

  test('the registers show requirements, rules, rulings, questions by owner and the check', async ({ page }) => {
    const errors = watch(page)
    await page.goto(`${P}/registers`)
    const varied = page.locator('[data-key="TRM:FR-S02"]')
    await expect(varied.locator('[data-spec-status]')).toHaveText('Varied')
    await expect(varied).toContainText('left off the map until it reopens')
    await varied.locator('summary').click()
    await expect(varied.locator('details')).toContainText('stays on the map all year')
    await expect(page.locator('[data-key="TRM:AC-2.1"] [data-spec-status]')).toHaveText('Open')
    await expect(page.locator('[data-key="TRM:FR-D01"] [data-spec-status]')).toHaveText('Held')

    await page.getByTestId('register-rules').click()
    await expect(page.locator('[data-rule="INV-01"]')).toContainText('Rule')
    await expect(page.locator('[data-rule="INV-01"]')).toContainText('guard')
    await expect(page.locator('[data-rule="P-04"]')).toContainText('Pattern')

    await page.getByTestId('register-rulings').click()
    const ruling = page.locator('[data-ruling="RUL-98"]')
    await expect(ruling.locator('a').first()).toHaveAttribute('href', 'https://example.com/RUL-98')
    await expect(ruling.locator('strong')).toHaveText('off the map')

    await page.getByTestId('register-questions').click()
    await expect(page.locator('[data-owner]')).toHaveCount(3)
    await expect(page.locator('[data-owner="Product owner"] [data-question="QRY-0112"]')).toContainText('raised')
    await expect(page.locator('[data-owner="Tech lead"] [data-question="TQ-D3"]')).toContainText('not raised')

    await page.getByTestId('register-check').click()
    await expect(page.locator('[data-check="newer_revisions"] li')).toHaveText('stops/D-1 → TRM:FR-T07 (r1, now r2)')
    await expect(page.locator('[data-check="gaps"] li')).toHaveCount(2)
    await expect(page.locator('[data-check="stale_refs"]')).toContainText('None')
    expect(errors).toEqual([])
  })

  test('an area session shows its project, its keys, a rule, a pattern and its chips', async ({ page }) => {
    const errors = watch(page)
    await page.goto(`/sessions/${TIMETABLES}?view=workbook&section=decisions&item=D-1`)
    await expect(page.getByTestId('crumb')).toHaveText('Sample tram timetable›timetables')
    await expect(page.locator('[data-test="crumb"] a')).toHaveAttribute('href', `/projects/${PROJECT}`)
    const detail = page.locator('[data-detail="D-1"]')
    await expect(detail.getByTestId('alias')).toHaveText('INV-01')
    await expect(detail.locator('[data-kind="rule"]')).toHaveText('Rule')
    const fields = detail.getByTestId('rule-fields')
    await expect(fields).toContainText('guard')
    await expect(fields.locator('strong')).toHaveText('current')
    await expect(fields).toContainText('A rider at a stop with no times on it')

    await page.goto(`/sessions/${STOPS}?view=workbook&section=requirements`)
    const r1 = page.locator('[data-page="requirements"] tr[data-ref="R-1"]')
    await expect(r1.getByTestId('req-key')).toHaveText('TRM:FR-S02')
    await expect(r1.locator('[data-spec-status]')).toHaveText('Varied')
    await expect(r1).toContainText('from spec')

    await page.goto(`/sessions/${STOPS}?view=workbook&section=decisions&item=D-1`)
    const p04 = page.locator('[data-detail="D-1"]')
    await expect(p04.getByTestId('alias')).toHaveText('P-04')
    await expect(p04.locator('[data-kind="pattern"]')).toHaveText('Pattern')
    await expect(p04.locator('[data-chip="ref"]')).toHaveText('INV-01 · timetables')
    const link = p04.locator('[data-chip="link"]')
    await expect(link).toContainText('TRM:FR-T07 · timetables')
    await expect(link).toHaveAttribute('data-flag', 'newer revision')
    // Only this area's requirements are listed as answered; the remote one is a chip.
    await expect(p04).toContainText('Answers R-1, R-2')
    expect(errors).toEqual([])
  })

  // ------------------------------------------------- 0.7.1: the project view

  test('home shows the journey, names the next area and why, and orders the areas', async ({ page }) => {
    const errors = watch(page)
    await page.goto(P)
    const rail = page.getByTestId('journey')
    await expect(rail.locator('[data-stage="loaded"] .val')).toHaveText('6 keys')
    await expect(rail.locator('[data-stage="proposed"] .val')).toHaveText('3 / 6')
    await expect(rail.locator('[data-stage="confirmed"] .val')).toHaveText('0 / 8')
    await expect(rail.locator('[data-stage="settled"] .val')).toHaveText('4 / 6')
    await expect(rail.locator('[data-stage="checked"] .val')).toHaveText('4 / 6')
    await expect(rail.locator('li.now')).toHaveAttribute('data-stage', 'proposed')
    // P-04 in stops depends on INV-01 in timetables: timetables is leaned on, so it goes first.
    const next = page.getByTestId('next-action')
    await expect(next.locator('h2')).toContainText('Timetables and seasons')
    await expect(next).toContainText('1 ref from other areas')
    await expect(next.getByTestId('start-review')).toHaveAttribute('href', `${P}/areas/timetables?pass=as_written`)
    await expect(page.locator('[data-test="area-map"] tbody tr')).toHaveText([/Timetables/, /Stops/, /Home depots/])
    await expect(page.locator('[data-test="area-map"] tr[data-area="depots"] .tag')).toHaveText('held')
    await expect(page.getByTestId('plan')).toContainText('8 of 8 items to confirm')
    await expect(page.getByTestId('readiness-summary')).toContainText('of 11 files ready')
    expect(errors).toEqual([])
  })

  test('a visitor can read an area review but not confirm, send back or ask', async ({ page }) => {
    const errors = watch(page)
    await page.goto(`${P}/areas/timetables`)
    await expect(page.locator('[data-pass="as_written"] .pc')).toHaveText('1')
    await expect(page.locator('[data-pass="open"] .pc')).toHaveText('1')
    await expect(page.locator('[data-pass="rules"] .pc')).toHaveText('1')
    await expect(page.locator('[data-detail="R-2"]')).toContainText('word for word')
    await expect(page.getByTestId('confirm')).toBeDisabled()
    await expect(page.getByTestId('your-call')).toContainText('Only you can confirm')
    await expect(page.getByTestId('send-back')).toBeDisabled()
    await expect(page.getByTestId('raise')).toBeDisabled()
    await expect(page.getByTestId('open-batch')).toHaveCount(0)
    expect(errors).toEqual([])
  })

  test('the developer confirms by keyboard, and a rule waits for the key it satisfies', async ({ browser }) => {
    const page = await developerPage(browser)
    const errors = watch(page)
    await page.goto(`${P}/areas/timetables`)
    await expect(page.locator('[data-detail="R-2"]')).toBeVisible()
    await expect(page.getByTestId('confirm')).toBeEnabled()
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect(page.getByRole('status')).toHaveText('Confirmed TRM:FR-T08.')
    // On to the next item: FR-T07, reworded by the spec after load.
    await expect(page.locator('[data-detail="R-1"]')).toContainText('The spec says')
    await page.keyboard.press('j')
    await expect(page.locator('[data-detail="D-1"]')).toBeVisible()
    await expect(page.getByTestId('confirm')).toBeDisabled()
    await expect(page.getByTestId('your-call')).toContainText('Confirm R-1 first')
    await page.keyboard.press('k')
    await expect(page.locator('[data-detail="R-1"]')).toBeVisible()
    await page.waitForTimeout(READ)
    await page.keyboard.press('c')
    await expect(page.getByRole('status')).toHaveText('Confirmed TRM:FR-T07.')
    await expect(page.locator('[data-detail="D-1"]')).toBeVisible()
    await expect(page.getByTestId('confirm')).toBeEnabled()
    expect(errors).toEqual([])
    await page.close()
  })

  test('the varied pass quotes the ruling, and the batch confirms what is ticked', async ({ browser }) => {
    const page = await developerPage(browser)
    const errors = watch(page)
    await page.goto(`${P}/areas/stops?pass=varied`)
    const ruling = page.locator('[data-detail="R-1"] [data-test="ruling"]')
    await expect(ruling).toContainText('by ruling RUL-98')
    await expect(ruling.locator('strong')).toHaveText('off the map')
    await expect(page.locator('[data-detail="R-1"]')).toContainText('stays on the map all year')

    await page.locator('[data-pass="as_written"]').click()
    await page.getByTestId('open-batch').click()
    const batch = page.getByTestId('batch')
    await expect(batch.locator('[data-batch-item]')).toHaveCount(1)
    await expect(batch).toContainText('TRM:FR-S05')
    await batch.getByTestId('batch-go').click()
    await expect(page.getByRole('status')).toHaveText('Confirmed TRM:FR-S05.')
    await expect(page.locator('[data-pass="as_written"] .pc')).toHaveText('0')
    expect(errors).toEqual([])
    await page.close()
  })

  test('send back reaches the area agent, and a raised question takes the next number', async ({ browser }) => {
    const page = await developerPage(browser)
    const errors = watch(page)
    await page.goto(`${P}/areas/stops?pass=open`)
    await expect(page.locator('[data-detail="R-2"]')).toBeVisible()
    await expect(page.getByTestId('send-back')).toBeEnabled()
    await page.keyboard.press('b')
    await page.getByTestId('send-back-note').fill('Say which tram is listed when both are express.')
    await page.getByTestId('send-back-go').click()
    await expect(page.getByRole('status')).toContainText('Sent TRM:AC-2.1 back to the stops agent')
    const inbox = agent('inbox', '--session', STOPS)
    expect(inbox).toContain('Sent back from review: TRM:AC-2.1 (R-2)')
    expect(inbox).toContain('Say which tram is listed when both are express.')

    await page.goto(`${P}/areas/stops?pass=open`)
    await expect(page.locator('[data-detail="R-2"]')).toBeVisible()
    await expect(page.getByTestId('raise')).toBeEnabled()
    await page.keyboard.press('q')
    await expect(page.getByTestId('raise-keys')).toHaveValue('TRM:AC-2.1')
    await page.getByTestId('raise-text').fill('Does a late express lose its place?')
    await page.getByTestId('raise-owner').fill('Product owner')
    await page.getByTestId('raise-go').click()
    await expect(page.getByRole('status')).toHaveText('Recorded STOPS-Q2 as a draft for Product owner.')
    expect(errors).toEqual([])
    await page.close()
  })

  test('blockers put yours first and take an answer in place, recorded as a ruling', async ({ browser }) => {
    const page = await developerPage(browser)
    const errors = watch(page)
    await page.goto(`${P}/blockers`)
    const mine = page.getByTestId('mine')
    await expect(mine.locator('tr[data-question]')).toHaveCount(1)
    await expect(mine.locator('tr[data-question="STOPS-Q1"] .tag')).toHaveText('area agent')
    await expect(page.locator('[data-owner="Product owner"] li[data-question]')).toHaveCount(2)
    await expect(page.locator('[data-owner="Tech lead"] li[data-question]')).toHaveCount(1)

    await page.locator('[data-answer="STOPS-Q1"]').click()
    await page.locator('[data-answer-text="STOPS-Q1"]').fill('RUL-98 wins: closed stops are off the map.')
    await page.locator('[data-answer-go="STOPS-Q1"]').click()
    await expect(page.getByRole('status')).toContainText('Answered STOPS-Q1')
    await expect(mine).toContainText('Nothing waits on you.')

    await page.goto(`${P}/registers?tab=rulings`)
    await expect(page.locator('[data-ruling="STOPS-Q1"]')).toContainText('RUL-98 wins')
    expect(errors).toEqual([])
    await page.close()
  })

  test('the document lists every file with its readiness, previews it, and gates the export', async ({ page }) => {
    const errors = watch(page)
    await page.goto(`${P}/document`)
    const outline = page.getByTestId('outline')
    await expect(outline.locator('[data-file]')).toHaveCount(11)
    await expect(outline.locator('[data-file="04-rulings.md"]')).toHaveClass(/ready/)
    await expect(outline.locator('[data-file="README.md"] .fcount')).toHaveText('3/8')
    await outline.locator('[data-file="02-rules.md"]').click()
    await expect(page.getByTestId('preview')).toContainText('INV-01')
    await expect(page.locator('[data-gate="Every item confirmed"]')).toHaveClass(/bad/)
    await expect(page.locator('[data-gate="Open questions"]')).toHaveClass(/ok/)
    // A warning, not a block: shown with its count, and not one of the things in the way.
    const settled = page.locator('[data-gate="Nothing treats an open question as settled"]')
    await expect(settled).toHaveClass(/info/)
    await expect(settled).toContainText('they do not stop the export')
    await expect(page.getByTestId('export-command')).toHaveText(`drafting-desk project export ${PROJECT} --repo .`)
    expect(errors).toEqual([])
  })

  test('an area lists its Linear links by role, with states, and its gaps first', async ({ page }) => {
    const errors = watch(page)
    await page.goto(`${P}/areas/stops`)
    const mirror = page.getByTestId('linear-mirror')
    await expect(mirror.locator('[data-role]').first()).toBeHidden()
    await mirror.locator('summary').first().click()
    await expect(mirror.locator('[data-role]').first()).toBeVisible()
    await expect(mirror.locator('[data-role]')).toHaveCount(4)
    await expect(mirror.locator('[data-role]').first()).toContainText('no ticket moves the old hours')
    const built = mirror.locator('[data-role="implemented-by"]')
    await expect(built.locator('[data-link="ABC-1"]')).toContainText('Sam Builder · Part 1')
    await expect(built.locator('[data-link="ABC-1"] [data-test="ticket-state"]')).toHaveText('In Progress')
    await expect(built.locator('[data-link="ABC-1"] a')).toHaveAttribute('href', 'https://example.com/ABC-1')
    await expect(built.locator('[data-link="ABC-2"] [data-test="ticket-state"]')).toHaveText('state not read')
    await expect(mirror.locator('[data-link="STOPS-Q1"]')).toContainText('desk: decided')
    await expect(page.getByTestId('linear-read')).toContainText('1 not read yet')

    // On the design item: its own links, gaps first, with no "via".
    await page.goto(`${P}/areas/stops?pass=rules&item=D-1`)
    const own = page.locator('[data-detail="D-1"] [data-slot="linear-links"]')
    await expect(own.locator('li')).toHaveCount(5)
    await expect(own.locator('[data-role]').first()).toContainText('Needs a ticket')
    await expect(own).not.toContainText('via')
    // On a requirement: the links of what answers it, saying through which item.
    await page.goto(`${P}/areas/stops?pass=open&item=R-2`)
    const rolled = page.locator('[data-detail="R-2"] [data-slot="linear-links"]')
    await expect(rolled.locator('[data-link="ABC-1"]')).toContainText('Sam Builder · Part 1')
    await expect(rolled.locator('[data-link="ABC-1"]')).toContainText('via P-04: adds the open_from column')
    await expect(rolled.getByTestId('no-ticket')).toHaveCount(0)
    // The home card opens the summary it links to.
    await page.goto(P)
    await expect(page.locator('[data-linear-area="stops"]')).toContainText('1 of 5 links')
    await page.locator('[data-linear-area="stops"] a').click()
    await expect(page.getByTestId('linear-mirror').locator('[data-role]').first()).toBeVisible()

    await page.goto(`${P}/areas/timetables`)
    await expect(page.getByTestId('linear-mirror')).toContainText('No links to tickets imported for timetables.')
    await expect(page.locator('[data-slot="linear-links"]')).toHaveText(/No links are imported for timetables yet/)
    expect(errors).toEqual([])
  })
})
