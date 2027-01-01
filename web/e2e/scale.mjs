// A sample session at the scale of a real one: 9 requirements, 2 sheets, 17 open points
// (15 resolved, 2 withdrawn) and 24 decisions. Invented content, no client data.
//
// Seeding runs in two halves because only the developer can confirm. `seedScale` writes
// what the agent writes before the developer has looked. The developer then confirms
// everything in the dashboard, and `afterConfirm` makes the changes that bring items back:
// an amended requirement, a new link, a redrawn sheet and three new decisions. That leaves
// 7 waiting, as in a real session: R-9, S-2, D-13 and D-15 back for reconfirmation, and
// D-22, D-23 and D-24 proposed. R-9 was amended twice and S-2, D-13 and D-15 rely on it
// (D-15's link has no reason), so Review and confirm groups them under the one change. Of 24 decisions, 17 are confirmed and 2 superseded.

import { DatabaseSync } from 'node:sqlite'

export const SCALE_TITLE = 'Sample at scale: offline field notes'

const REQS = [
  'A note taken offline is kept on the device until it syncs',
  'A note syncs within a minute of the device getting signal',
  'Two edits to one note never silently overwrite each other',
  'A photo attached offline uploads after its note',
  'The sync status shows on every note card',
  'A field worker sees only their own team\'s notes',
  'Deleting a note offline removes it everywhere once synced',
  'The app works on a three-year-old Android phone',
  'An admin can export a team\'s notes as CSV',
]

const AREAS = ['backend', 'data', 'frontend', 'requirements']
const TOPICS = [
  'Where offline notes are stored', 'How a conflict is shown', 'When photos upload', 'Who can see a note',
  'How deletes travel', 'Sync trigger', 'Retry backoff', 'Status icon set', 'CSV columns', 'Team scoping key',
  'Photo size limit', 'Conflict copy naming', 'Clock skew handling', 'Battery saver behaviour', 'Note id format',
  'Draft autosave interval', 'Offline search',
]

export function seedScale(desk, file, db) {
  const slug = desk('session', 'new', '--title', SCALE_TITLE,
    '--source-text', 'Field teams take notes where there is no signal. The notes have to reach the office without anyone losing work.').slug
  const on = (...a) => desk(...a.slice(0, 2), '--session', slug, ...a.slice(2))
  for (const text of REQS) on('req', 'add', '--kind', 'criterion', '--origin', 'ticket', '--text', text)
  const flow = file('scale-s1.mmd', [
    'flowchart LR',
    '  subgraph Device',
    '    UI[Note editor] --> Q[(Outbox)]',
    '    Q --> W[Sync worker]',
    '    P[Photo queue] --> W',
    '  end',
    '  subgraph Office',
    '    API[Sync API] --> DB[(Notes store)]',
    '    API --> B[(Photo bucket)]',
    '    DB --> X[CSV export]',
    '  end',
    '  W -- notes, oldest first --> API',
    '  W -- photos after their note --> API',
    '  API -- conflicts --> UI',
    '  DB --> T{Team scope}',
    '  T --> UI',
  ].join('\n'))
  on('sheet', 'add', '--kind', 'architecture', '--title', 'How a note travels', '--section', 'backend',
    '--body-file', file('scale-s1.md', 'From the editor to the office and back.'), '--mermaid-file', flow, '--req', 'R-1', '--req', 'R-2', '--req', 'R-4')
  const seq = file('scale-s2.mmd', 'sequenceDiagram\n  participant D as Device\n  participant A as Sync API\n  D->>A: note v2 (base v1)\n  A-->>D: conflict: v1 changed\n  D->>A: note v2 as a copy\n')
  on('sheet', 'add', '--kind', 'sequence', '--title', 'A conflict becomes a copy', '--mermaid-file', seq, '--req', 'R-3', '--req', 'R-9:the export reads each copy as its own row; nothing is merged before export')

  for (let i = 0; i < 17; i++) {
    on('point', 'add', '--section', AREAS[i % AREAS.length], '--label', String(i + 1), '--title', TOPICS[i],
      '--question', `${TOPICS[i]}?`, '--option', 'A: The simple way', '--option', 'B: The careful way', '--req', `R-${(i % 9) + 1}`)
  }
  for (let n = 1; n <= 21; n++) {
    const args = ['decision', 'add', '--title', n <= 17 ? TOPICS[n - 1] : `Follow-up ${n}`,
      '--chosen', 'B: The careful way', '--rejected', 'A: The simple way :: loses work on a bad day', '--req', n === 13 ? 'R-9:one row per note version, keyed by note id and edit time' : `R-${((n - 1) % 8) + 1}`]
    // D-15 also answers R-9, with no reason recorded on the link.
    if (n === 15) args.push('--req', 'R-9')
    if (n === 11) args.push('--supersedes', 'D-2', '--reason', 'It is better.')
    on(...args)
  }
  // As in a store from before 0.20.0, where a decision could settle a question without an answer:
  // the seed has no developer.
  const store = new DatabaseSync(db)
  store.prepare(`UPDATE points SET resolved_by = (SELECT d.id FROM decisions d WHERE d.session_id = points.session_id AND d.num = points.num)
    WHERE num <= 15 AND session_id = (SELECT id FROM sessions WHERE slug = ?)`).run(slug)
  store.close()
  on('withdraw', 'Q-16', '--reason', 'Folded into 6')
  on('withdraw', 'Q-17', '--reason', 'Out of scope for the first release')
  return slug
}

/** After the developer confirmed everything: the changes that bring items back. In a store from
 *  before 0.16.0 they did so at once; the test sets R-9, S-2 and D-15 up like that first. */
export function afterConfirm(desk, file, slug) {
  const on = (...a) => desk(...a.slice(0, 2), '--session', slug, ...a.slice(2))
  // R-9 is amended twice. S-2, D-13 and D-15 rely on it, so it sends all three back.
  on('req', 'amend', 'R-9', '--text', 'An admin can export a team\'s notes as CSV, one row per edit', '--reason', 'The office audits edits, not just the final note')
  on('req', 'amend', 'R-9', '--text', 'An admin can export any team\'s notes as CSV, one row per edit, with who made it', '--reason', 'Audits need who, not just when')
  // D-15 now also answers R-1.
  on('link', 'D-15', '--req', 'R-1')
  // S-2 redrawn.
  on('sheet', 'revise', 'S-2', '--reason', 'A copy keeps both notes.', '--mermaid-file', file('scale-s2b.mmd', 'sequenceDiagram\n  participant D as Device\n  participant A as Sync API\n  D->>A: note v2 (base v1)\n  A-->>D: conflict: v1 changed\n  D->>A: note v2 as a copy, named for its author\n'))
  // The agent writes up three more choices; D-22 replaces D-19.
  for (const [n, extra] of [[22, ['--supersedes', 'D-19', '--reason', 'It is better.']], [23, []], [24, []]]) {
    on('decision', 'add', '--title', `Follow-up ${n}`, '--chosen', 'B: The careful way', '--rejected', 'A: The simple way :: loses work on a bad day', '--req', 'R-8', ...extra)
  }
}
