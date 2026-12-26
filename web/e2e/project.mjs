// A small project (0.7.0), seeded through the CLI exactly as an orchestrator and its area
// agents would: three areas (one held), a ruling that varies a key, questions that hold
// keys open, a rule in one area that a pattern in another depends on, and a cross-area link
// whose requirement then moves on, so the page shows a newer revision. All of it is invented.

export const PROJECT = 'sample-trams'

/** Seed it; returns the slugs, by area. `desk` runs the CLI and parses its JSON. */
export function seedProject(desk, file) {
  desk('project', 'new', PROJECT, '--title', 'Sample tram timetable', '--spec', 'Sample spec, baseline 3 Nov',
    '--scope', 'The sample timetable only; depots are a later project.')
  const area = (title, name, ...more) => desk('session', 'new', '--title', title, '--project', PROJECT, '--area', name,
    '--source-text', `The ${name} area of the sample tram timetable.`, ...more).slug
  const timetables = area('Timetables and seasons', 'timetables')
  const stops = area('Stops and opening hours', 'stops')
  const depots = area('Home depots', 'depots', '--hold', 'Waits on the depot project')

  desk('ruling', 'add', 'RUL-98', '--project', PROJECT, '--who', 'Product owner', '--date', '2026-11-05',
    '--quote', 'A closed stop stays **off the map**.', '--key', 'TRM:FR-S02', '--source', 'linear',
    '--url', 'https://example.com/RUL-98')
  desk('question', 'add', 'QRY-0112', '--project', PROJECT, '--question', 'Two trams in the same minute: is the express *always* first?',
    '--owner', 'Product owner', '--key', 'TRM:AC-2.1')
  // A conflict an area agent found and raised for the developer (desk.ts serves as e2e-developer).
  desk('question', 'add', 'STOPS-Q1', '--project', PROJECT, '--question', 'The spec and RUL-98 disagree on closed stops: which wins?',
    '--owner', 'e2e-developer', '--key', 'TRM:AC-2.1', '--state', 'draft')
  desk('question', 'add', 'TQ-D3', '--project', PROJECT, '--question', 'Push delays to the displays, or let each display ask?',
    '--owner', 'Tech lead', '--state', 'draft')

  const spec = (key, kind, text, more = {}) => ({ kind: 'functional', origin: 'ticket', text, key, spec_kind: kind, spec_text: text, ...more })
  desk('import', '--session', timetables, '--file', file('timetables.json', JSON.stringify({
    requirements: [
      spec('TRM:FR-T07', 'fr', 'Every line has one printed table per season.'),
      spec('TRM:FR-T08', 'fr', 'Times are shown on the 24-hour clock.'),
    ],
    rules: [{
      alias: 'INV-01', statement: 'The table of the current season is never removed.', layer: 'guard',
      mechanism: 'The service refuses to remove a **current** table.', prevents: 'A rider at a stop with no times on it',
      context: '', rejected: [{ label: 'database', reason: 'a trigger hides the rule from the API' }], req: ['TRM:FR-T07:states it'], depends: [],
    }],
  })))
  desk('import', '--session', stops, '--file', file('stops.json', JSON.stringify({
    requirements: [
      spec('TRM:FR-S02', 'fr', 'A stop closed for works stays on the map all year.'),
      spec('TRM:AC-2.1', 'ac', 'Two trams due in the same minute: the express is listed first.', { kind: 'criterion' }),
      spec('TRM:FR-S05', 'fr', 'A rider sees the walking time to every stop.'),
    ],
    amendments: [{ req: 'TRM:FR-S02', text: 'A stop closed for works is left off the map until it reopens.', reason: 'Ruled by RUL-98', ruling: 'RUL-98' }],
    decisions: [{
      title: 'Keep opening hours with the stop, not the line', context: 'Stops open and close; lines run past them.',
      kind: 'pattern', alias: 'P-04', repo: 'trams',
      chosen: { label: 'On the stop row', summary: 'One place to read' },
      rejected: [{ label: 'On the line', summary: 'Simple', reason: 'repeats the hours for every line' }],
      req: ['TRM:FR-S02', 'TRM:AC-2.1', 'TRM:FR-T07:the printed table lists open stops only'], depends: ['INV-01'],
    }],
  })))
  desk('import', '--session', depots, '--file', file('depots.json', JSON.stringify({
    requirements: [spec('TRM:FR-D01', 'fr', 'Each tram starts its day at its home depot.', { held: true })],
  })))
  // The spec itself changes FR-T07 after stops pinned it: a newer revision, not a reconfirm.
  desk('req', 'amend', '--session', timetables, 'TRM:FR-T07', '--text', 'Every line has one printed table per season, and one for holidays.',
    '--reason', 'Spec 9 Nov, section 2.3', '--cause', 'spec')
  // The Linear mirror: a ticket with a state, one not read yet, a gap and a PR that conflicts.
  const link = (item, linear, kind, role, note) => JSON.stringify({ item, alias: null, linear, kind, role, note })
  desk('linear', 'import', '--project', PROJECT, '--area', 'stops', '--file', file('stops.jsonl', [
    link('stops/D-1', 'ABC-1', 'ticket', 'implemented-by', 'adds the `open_from` column'),
    link('stops/D-1', 'ABC-2', 'ticket', 'implemented-by', ''),
    link('stops/D-1', null, null, 'needs-ticket', 'no ticket moves the old hours'),
    link('stops/D-1', 'STOPS-Q1', 'question', 'answers-question', ''),
    link('stops/D-1', 'tram-times#7', 'pr', 'conflicts-with', 'keeps the hours on the line'),
  ].join('\n')))
  desk('linear', 'refresh', '--project', PROJECT, '--file', file('issues.json', JSON.stringify({ issues: [{
    identifier: 'ABC-1', title: 'Opening hours', url: 'https://example.com/ABC-1',
    state: { name: 'In Progress', type: 'started' }, assignee: { name: 'Sam Builder' }, projectMilestone: { name: 'Part 1' },
  }] })))
  return { timetables, stops, depots }
}
