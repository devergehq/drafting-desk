import { isLive } from './desk'
import type { SectionKey, Sheet } from './types'

// A sheet is one write-up by an agent: text, tables or a diagram. It lives on one page of the
// workbook, and the review of an area lists the sheets of all its pages.

const PAGE: Record<SectionKey, string> = {
  problem: 'Problem', today: 'How it works today', frontend: 'Front end', backend: 'Back end', data: 'Data', workflows: 'Workflows',
  requirements: 'Requirements', decisions: 'Decisions', plan: 'Plan & dependencies', delivery: 'Delivery',
}
/** The page that a sheet lives on. One without a page is shown with the decisions. */
export const pageOf = (s: Pick<Sheet, 'section'>): { key: SectionKey, label: string } => {
  const key = (s.section ?? 'decisions') as SectionKey
  return { key, label: PAGE[key] ?? key }
}

/** Those that count first, then those that were withdrawn or replaced. Each part keeps its order. */
export const inForceFirst = <T extends Pick<Sheet, 'status'>>(sheets: T[]): T[] =>
  [...sheets.filter(s => isLive(s.status)), ...sheets.filter(s => !isLive(s.status))]

/** With more than this many on a page, they begin closed: the page is then a list to pick from. */
export const MANY = 3

/** Whether a card begins open. What is out of force never does. */
export const beginsOpen = (s: Pick<Sheet, 'status'>, inForce: number): boolean => isLive(s.status) && inForce <= MANY

/** "10 sheets", and how many more are out of force. */
export function sheetCount(sheets: Pick<Sheet, 'status'>[]): string {
  const live = sheets.filter(s => isLive(s.status)).length
  const gone = sheets.length - live
  return `${live} sheet${live === 1 ? '' : 's'}${gone ? `, and ${gone} withdrawn or replaced` : ''}`
}
