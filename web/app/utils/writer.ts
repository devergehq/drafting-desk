// Who wrote something, in words. Pure, so the unit tests can hold it.
import type { Activity, Message, Writer, Written } from './types'

/** `bakery/9f2c1a7b on Laptop`. What is not known is left out, and never guessed. */
export function writerText(w: Writer): string {
  const who = w.page
    ? 'you'
    : w.workspace
      ? [w.project, w.workspace].filter(Boolean).join('/')
      : w.session
        ? [w.project, `session ${w.session.slice(0, 8)}`].filter(Boolean).join(' · ')
        : w.project ?? ''
  return who ? `${who} on ${w.mac_name}` : `on ${w.mac_name}`
}

export function writtenText(w: Written): string {
  const by = writerText(w)
  const made = by.startsWith('on ') ? by : `by ${by}`
  if (!w.changed_by) return made
  const last = writerText(w.changed_by)
  return `${made} · changed ${last.startsWith('on ') ? last : `by ${last}`}`
}

/** Where one of your messages was written, and that it is no approval where it can be none. */
export function fromText(m: Pick<Message, 'mac_name' | 'approval'>): string {
  if (!m.mac_name) return ''
  return `from ${m.mac_name}${m.approval === false ? ', no approval' : ''}`
}

/** The Macs on which an agent listens now, each once. */
export function listeningOn(a: Pick<Activity, 'listeners'>): string {
  return [...new Set((a.listeners ?? []).map(l => l.mac_name))].join(', ')
}

/** Who listens, and who said what the agent does, for the tooltip. */
export function activityWho(a: Pick<Activity, 'listeners' | 'said_by'>): string {
  return [
    a.listeners?.length ? `Listening: ${a.listeners.map(writerText).join(', ')}.` : '',
    a.said_by ? `Said ${writtenText(a.said_by)}.` : '',
  ].filter(Boolean).join(' ')
}
