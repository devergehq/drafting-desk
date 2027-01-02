import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { agent, desk, developerPage, expect, test } from './desk'

// A diagram with an ordinary title is drawn with it. One that is too long is shown as its text with
// a note. What stands on the page is always about the text as it is now, also when that changes. That Mermaid never
// gets the long one is measured in test/drawing.spec.ts.
test.use({ store: 'diagram-limit' })
/** The page asks for news every eight seconds. */
const SOON = { timeout: 15_000 }

const TITLED = '---\ntitle: The morning bake\n---\nflowchart LR\n  A[Flour] --> B[Bread]'
const LONG = ['flowchart LR', ...Array.from({ length: 1400 }, (_, n) => `  S${n}["Tray ${n} goes in the oven"] --> S${n + 1}`)].join('\n')

test('a diagram that is too long is shown as its text, and a titled one is drawn', async ({ browser }) => {
  const project = `limit-${test.info().project.name}`
  agent('project', 'new', project, '--title', 'Bakery')
  const slug = JSON.parse(agent('session', 'new', '--title', 'Trays', '--project', project, '--area', 'trays', '--source-text', 'An area.')).slug
  const file = (name: string, text: string) => {
    const f = join(desk.dir, name)
    writeFileSync(f, text)
    return f
  }
  agent('import', '--session', slug, '--file', file('trays.json', JSON.stringify({
    requirements: [{ kind: 'functional', origin: 'agent', text: 'Bread is ready at six.' }],
    sheets: [{ kind: 'workflow', title: 'The morning', body: 'The baker bakes.', mermaid: TITLED, req: ['R-1'] }],
  })))

  const page = await developerPage(browser)
  await page.goto(`/projects/${project}/areas/trays?pass=sheets&item=S-1`)
  const sheet = page.locator('[data-detail="S-1"]')
  await expect(sheet.getByTestId('mermaid').last().locator('svg')).toContainText('The morning bake')

  const redraw = (name: string, mermaid: string) => agent('sheet', 'revise', '--session', slug, 'S-1', '--reason', 'Every tray is in it.', '--mermaid-file', file(name, mermaid))
  redraw('long.mmd', LONG)
  const note = sheet.getByTestId('diagram-too-long').last()
  await expect(note).toContainText(`This diagram is too long to draw. Its text has ${LONG.length.toLocaleString('en-AU')} characters, and this page draws up to 50,000.`, SOON)
  await expect(note.locator('pre')).toContainText('Tray 1399 goes in the oven')
  await expect(note.locator('xpath=..').locator('svg')).toHaveCount(0)

  redraw('again.mmd', TITLED.replace('morning', 'evening'))
  await expect(sheet.getByTestId('mermaid').last().locator('svg')).toContainText('The evening bake', SOON)
  await expect(sheet.getByTestId('mermaid').last().locator('xpath=..').locator('.failed')).toHaveCount(0)

  redraw('broken.mmd', 'flowchart LR\n  A[[[-->')
  const figure = sheet.getByTestId('mermaid').last().locator('xpath=..')
  await expect(figure.locator('.failed')).toContainText('This diagram did not render', SOON)
  await expect(figure.locator('.drawing svg')).toHaveCount(0)
  await page.context().close()
})
