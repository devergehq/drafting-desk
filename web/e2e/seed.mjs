// Seed a fresh store through the CLI, exactly as an agent session would. Once for a whole run:
// each worker serves a copy of its own (desk.ts).
//
// Two sessions: DEV-1290 (the original small one the trust checks use) and DEV-4272, a
// larger one that fills every section, so the Board, the Workbook and the Conversation run
// on real shapes. All of it is invented.
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { deflateSync } from 'node:zlib'

import { env } from './env.mjs'
import { seedProject } from './project.mjs'
import { seedScale } from './scale.mjs'

const bin = resolve(import.meta.dirname, '../../target/debug/drafting-desk')
const dir = mkdtempSync(join(tmpdir(), 'drafting-desk-e2e-'))
const db = join(dir, 'desk.db')
const desk = (...args) => JSON.parse(execFileSync(bin, ['--db', db, ...args], { encoding: 'utf8', env: env(dir) }))
const file = (name, body) => { const p = join(dir, name); writeFileSync(p, body); return p }

// ------------------------------------------------------------------ DEV-1290, as before
{
  const slug = desk('session', 'new', '--title', 'Snooze a finding until the next round', '--ticket', 'DEV-1290',
    '--source-text', 'Reviewers want to set a finding aside until the next review round.').slug
  desk('req', 'add', '--session', slug, '--kind', 'story', '--origin', 'ticket', '--quote', 'author or reviewer can snooze', '--text', 'The author or reviewer can snooze a finding')
  desk('req', 'add', '--session', slug, '--kind', 'criterion', '--origin', 'ticket', '--text', 'A snoozed finding reappears when the next round opens')
  desk('req', 'add', '--session', slug, '--kind', 'functional', '--origin', 'agent', '--text', 'Snooze is recorded in the review history')
  const mmd = file('s1.mmd', 'stateDiagram-v2\n  [*] --> Open\n  Open --> Snoozed: reviewer snoozes\n  Snoozed --> Open: next round opens\n  Open --> Posted\n')
  const body = file('s1.md', 'How a finding moves once **snooze** exists. <img src=x onerror="document.title=\'pwned\'">')
  desk('sheet', 'add', '--session', slug, '--kind', 'state', '--title', 'Finding lifecycle', '--body-file', body, '--mermaid-file', mmd, '--req', 'R-1:shows who can snooze', '--req', 'R-2')
  desk('decision', 'add', '--session', slug, '--title', 'Where the snooze lives',
    '--chosen', 'Status column: one place to read', '--rejected', 'Snoozes table: history for free :: every read needs a join', '--req', 'R-2')
  console.log(`seeded ${slug}`)
}

// ---------------------------------------------------------------------------- DEV-4272

/** A small dark PNG standing in for a pen frame. */
function png(w, h, shade) {
  const crcTable = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1; return c >>> 0 })
  const crc = (buf) => { let c = 0xFFFFFFFF; for (const b of buf) c = crcTable[(c ^ b) & 0xFF] ^ (c >>> 8); return (c ^ 0xFFFFFFFF) >>> 0 }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length)
    const td = Buffer.concat([Buffer.from(type), data])
    const c = Buffer.alloc(4); c.writeUInt32BE(crc(td))
    return Buffer.concat([len, td, c])
  }
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2
  const rows = []
  for (let y = 0; y < h; y++) {
    const row = [0]
    for (let x = 0; x < w; x++) {
      const sidebar = x < w * 0.22
      const line = y % 14 < 2 && x > w * 0.26 && x < w * (0.5 + ((y * 7) % 40) / 100)
      const v = line ? 90 : sidebar ? shade + 10 : shade
      row.push(v, v, v + 14)
    }
    rows.push(Buffer.from(row))
  }
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(Buffer.concat(rows))), chunk('IEND', Buffer.alloc(0))])
}

{
  const s = desk('session', 'new', '--title', 'Kitchen orders as a list of cards', '--ticket', 'DEV-4272',
    '--source-text', 'The counter tablet shows a photo of the kitchen\'s paper board: too small to read on a phone, blurred on a big screen. "Print again" jammed both printers.').slug
  const on = (...a) => a[0] === 'say' ? desk('say', '--session', s, ...a.slice(1)) : desk(...a.slice(0, 2), '--session', s, ...a.slice(2))

  const criteria = [
    'On a narrow tablet every order reads in one column, with no sideways scrolling',
    'On a wide screen the cards fill the width in two or more columns',
    'Turning the tablet re-lays the cards and the kitchen\'s own board does not change',
    'An order taken at the till appears on the tablet within 2 s',
    'A note added at the counter reaches the kitchen once',
    'A waiter with a read-only badge sees the orders and cannot add a note',
    'An order that needs a yes from the counter shows a card naming the dish and the table',
    'Accept on the card lets the kitchen start cooking; Decline sends the order back',
    'An order with a question about allergies shows a notice here and a way to call the kitchen',
    'The note box refuses to send while the kitchen is closed',
    'Losing the network keeps the last orders on screen and catches up without a duplicate or a gap',
    'The paper board view no longer offers "Print again"',
  ]
  for (const t of criteria) on('req', 'add', '--kind', 'criterion', '--origin', 'ticket', '--text', t)

  // Sections: templates the agent picked, headings for the meeting.
  on('section', 'set', 'frontend', '--template', 'frontend', '--heading', 'The counter tablet: the order cards plus three parts', '--intro', 'Sketches from round 2. Click one to open it full size.')
  on('section', 'set', 'backend', '--template', 'backend', '--heading', 'What travels from the kitchen', '--intro', 'Open point 1, now two questions: 1a, the orders themselves, and 1b, the table details DEV-4353\'s parts need.')
  on('section', 'set', 'requirements', '--template', 'requirements', '--heading', '12 acceptance criteria, from the ticket', '--intro', 'Each is marked covered, open or gap, with where. The mapping is the agent\'s reading; you confirm it.')

  // Decisions already made (4 Nov).
  on('decision', 'add', '--title', 'Lay the cards out for the tablet\'s own screen', '--context', 'cards.rs already wraps to the screen (notes, part 1).',
    '--chosen', 'Card view: the columns follow the screen', '--rejected', 'Scale the photo of the board :: too small to read on a phone',
    '--req', 'R-1', '--req', 'R-2', '--req', 'R-3')
  on('decision', 'add', '--title', 'No "Print again" on the board view', '--chosen', 'Remove it: the kitchen prints', '--req', 'R-12')
  on('decision', 'add', '--title', 'One place to answer', '--context', 'An order that needs a yes shows only at the counter that took it.',
    '--chosen', 'The counter that took the order answers for it', '--illustrates', 'R-8')
  on('decision', 'add', '--title', 'Allergy questions say so plainly', '--context', 'The kind of question already travels (order.rs:12).',
    '--chosen', 'A notice plus "Call the kitchen"', '--req', 'R-9')

  // The back-end drawing.
  const arch = file('arch.mmd', 'flowchart LR\n  H["Kitchen<br/>orders, dishes, printer"] -->|"order feed, version 1"| L["Shop network<br/>status feed: kind of question only"]\n  L --> V["Tablet at the counter<br/>lays the cards out"]\n  L -. "1a the orders (open)" .-> V\n  L -. "1b the table details (open)" .-> V\n')
  on('sheet', 'add', '--kind', 'architecture', '--title', 'Kitchen → network → tablet', '--mermaid-file', arch, '--section', 'backend', '--illustrates', 'R-4', '--illustrates', 'R-7')

  // Open points.
  const o1a = file('o1a.json', JSON.stringify([
    { label: 'A', title: 'Full orders', cost: 'Send every order whole, each time it changes.\nSimple to read; a busy evening sends the same dishes many times over (order.rs:1-3).' },
    { label: 'B', title: 'Changed lines', cost: 'The tablet puts the order together itself; an old tablet can read a new line wrongly.\nCan\'t carry the table details: they are kept at the till.' },
    { label: 'C', title: 'Day sheets', cost: 'The kitchen keeps one numbered sheet a day, so the tablet could ask for any part of it again.' },
  ]))
  on('point', 'add', '--section', 'backend', '--label', '1a', '--title', 'What travels: the orders', '--question', '1a: what carries the orders to the tablet?', '--options-file', o1a, '--req', 'R-4')
  const o1b = file('o1b.json', JSON.stringify([
    { label: 'i', title: 'A summary on the status feed', cost: 'Every tablet gets it for every table without opening the order; the order row would need that too.', undo: 'Harder: a feed change that every tablet reads.' },
    { label: 'ii', title: 'On the order stream', cost: 'Sent only with the order, per table.', undo: 'Easier: local to the new stream.' },
  ]))
  on('point', 'add', '--section', 'backend', '--label', '1b', '--title', 'What travels: the table details', '--question', '1b: where do the table details travel?', '--options-file', o1b, '--req', 'R-7')
  const o2 = file('o2.json', JSON.stringify([
    { label: 'A', title: 'The tablet sends a plain button press', summary: 'Over the existing key path (DEV-4166).', cost: 'Reuses DEV-4166 as-is.' },
    { label: 'B', title: 'The tablet sends "accept this order"', summary: 'The kitchen checks that this order is still waiting, then starts it.', cost: 'Guards against a stale tap.' },
  ]))
  on('point', 'add', '--section', 'backend', '--label', '2', '--title', 'Accept / Decline path', '--question', 'How Accept / Decline reaches the kitchen',
    '--context', 'brief.md (corrected 11 Nov) · notes, parts 1 and 4 · DEV-4353', '--options-file', o2, '--req', 'R-8')
  on('point', 'add', '--section', 'data', '--label', '3', '--title', 'Catching up after a lost network', '--question', 'How does the tablet catch up with no gap or duplicate?',
    '--option', 'A: A day stamp on the order number (it restarts at 0)', '--option', 'B: Send everything since the last order seen', '--req', 'R-11')
  // The K2-6 / K2-7 scope question is settled: the order row and the pop-over moved to
  // DEV-4359. DEV-4272 keeps K2-8 and K2-9.

  // Front end: frames and the states table.
  const frames = [
    ['K2-8 · Large: counter tablet', 'Drawn as able to answer: Ada, 11 Nov.', 'agreed'],
    ['K2-9 · Only the board', 'The allergy question is the example: Ada, 11 Nov.', 'agreed'],
  ]
  frames.forEach(([title, caption, tag], i) => on('figure', 'add', '--section', 'frontend', '--png', file(`f${i}.png`, png(320, 220, 28 + i * 3)), '--title', title, '--caption', caption, '--tag', tag))
  // 0.5.0: the agent ties a frame to the point it shows. This session uses every word the
  // agent can set (summaries, labels, refs, a figure's point); the scale sample uses none.
  on('figure', 'add', '--section', 'frontend', '--png', file('f2.png', png(320, 220, 40)), '--title', 'The order card', '--caption', 'Accept and Decline on the card', '--tag', 'open', '--point', 'Q-3')
  const states = [
    ['Lays out for the tablet\'s own screen; the kitchen\'s board is never resized', 'Ada, 4 Nov', 'agreed'],
    ['No "Print again" button on the board view', 'Ada, 4 Nov', 'agreed'],
    ['An order that needs a yes shows only at the counter that took it', 'Ada, 4 Nov', 'agreed'],
    ['An allergy question says so plainly and offers "Call the kitchen"', 'Ada, 4 Nov · K2-9, 11 Nov', 'agreed'],
    ['The order card names the dish and the table', 'Open point 1b · the feed carries the kind only', 'open', 'Q-2'],
    ['Accept / Decline answers the order in the kitchen', 'Open point 2', 'open', 'Q-3'],
    ['The network drops: keep the last orders, catch up with no gap or duplicate', 'Open point 3', 'open', 'Q-4'],
    ['The note box refuses to send while the kitchen is closed', 'Gap · opening hours not read yet, notes.rs:88', 'gap'],
  ]
  for (const [text, detail, tag, point] of states) on('entry', 'add', '--section', 'frontend', '--kind', 'state', '--text', text, '--detail', detail, '--tag', tag, ...(point ? ['--point', point] : []))

  // Notes on the other pages.
  const note = (section, text, tag = '', detail = '', point) => on('entry', 'add', '--section', section, '--text', text, '--tag', tag, '--detail', detail, ...(point ? ['--point', point] : []))
  note('problem', 'The counter tablet shows a photo of the kitchen\'s paper board: too small to read on a phone, blurred on a big screen.')
  note('problem', '"Print again" jammed both printers.')
  note('today', 'A camera takes a photo of the board, at most one every 10 seconds.')
  note('today', 'Notes go to the kitchen on paper only. The status feed says "waiting for a yes", not for which dish.')
  note('data', 'The order number restarts at 0, so it needs a day stamp (inferred).', 'open')
  note('workflows', 'Six cases in the brief, none walked yet.', 'open')
  note('plan', 'Can\'t ship before DEV-4353\'s three parts. What 1b sends waits on their table details.', 'open')
  note('plan', 'Size (inferred): most of the card layout is reused; the work is in the feeding.')
  // Code refs: one written as a plain note (as agents did before 0.5.0), two with `ref add`.
  note('backend', 'orders.rs:120-150', '', 'local Accept / Decline', 'Q-3')
  on('ref', 'add', 'badges.rs:20-80', '--note', 'used by both screens', '--point', 'Q-3')
  on('ref', 'add', 'kitchen/mod.rs:60-62', '--note', 'no Accept on a question', '--point', 'Q-3')
  // One line per Board tile, in the agent's words.
  on('section', 'set', 'backend', '--summary', '1a: full orders, changed lines or day sheets · 1b: feed or order stream')
  on('section', 'set', 'frontend', '--summary', 'K2-8 and K2-9 drawn and agreed; the order card waits on 2')
  on('section', 'set', 'plan', '--summary', 'Blocked on DEV-4353\'s three parts')

  // The conversation so far.
  on('say', '--section', 'board', 'Four open points need you.')
  on('say', '--section', 'board', '--proposal', 'Raise these three at the meeting', '--touches', 'requirements,backend', 'Part 5 of the notes already lists sending and the unread opening hours as things to raise.')
  on('say', '--section', 'backend', '--ref', 'Q-3', 'In the kitchen the card already is a button. Accept rings the bell and Decline prints a slip, then close_order() runs (orders.rs:120-150). So the real choice is who turns the tap into a button press.')
  on('say', '--section', 'backend', '--ref', 'Q-3', '--label', 'corrected question', 'The risk is bigger than the brief says. The order row (K2-6) lets a waiter press Accept on an order that isn\'t open on the tablet. At the counter and in the kitchen, a tap can land on an order that has already changed. That strengthens the case for B. It\'s still your call.')
  on('say', '--section', 'backend', '--ref', 'Q-3', 'Already safe: an allergy question never gets Accept (kitchen/mod.rs:60-62), so nobody can agree to one by accident.')
  on('say', '--section', 'backend', 'Whichever you pick, one rule applies to both 1a and 1b: the tablet gets its own copy of the order\'s shape, not the kitchen\'s internal one.')
  on('say', '--section', 'frontend', '--label', 'new since 11 Nov', 'K2-8 and K2-9 stay here; the order row and the pop-over (K2-6, K2-7) moved to DEV-4359.')
  on('say', '--section', 'requirements', '--ref', 'R-5', 'Sending: a note only travels with the paper today, so a card view with no board next to it can\'t send yet.')
  console.log(`seeded ${s} in ${db}`)
}

// ----------------------------------------------------------- a session at real scale
console.log(`seeded ${seedScale(desk, file, db)}`)

// ----------------------------------------------------- a project of three areas (0.7.0)
console.log(`seeded project ${Object.values(seedProject(desk, file)).join(', ')}`)

/** Playwright's global setup: the workers find the store by this name. */
export default () => {
  process.env.E2E_SEED = dir
  return () => rmSync(dir, { recursive: true, force: true })
}
