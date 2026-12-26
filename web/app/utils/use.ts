// When a page tells the server that a person is using it. Pure, so the unit tests can hold it.

/** Typing and clicking are reported at most this often. */
export const REPORT_EVERY = 60_000

/**
 * Says that a person typed or clicked, at most once a minute, and at once when their text
 * is sent or cleared. A page that only refreshes itself says nothing.
 *
 * Text begun inside the minute is reported when the minute is over. Without that, whoever
 * runs the server would think nothing is half written for as long as the person stops to
 * think, and could restart it under them.
 */
export class UseReporter {
  private at = -Infinity
  private unsent = false
  private told = false
  private later: ReturnType<typeof setTimeout> | undefined

  constructor(private send: (unsent: boolean) => void) {}

  /** A person typed or clicked. */
  used(unsent: boolean) {
    this.unsent = unsent
    const left = this.at + REPORT_EVERY - Date.now()
    if (left <= 0) this.tell()
    else if (unsent !== this.told && this.later === undefined) {
      this.later = setTimeout(() => { if (this.unsent !== this.told) this.tell() }, left)
    }
  }

  /** What was typed has been sent or cleared, or went away with the page. */
  cleared() {
    this.unsent = false
    this.tell()
  }

  private tell() {
    clearTimeout(this.later)
    this.later = undefined
    this.at = Date.now()
    this.told = this.unsent
    this.send(this.unsent)
  }
}

/** Where a person without the sign-in gets it: from the app if it runs the desk. */
export function signInFrom(app: boolean): string {
  return app ? 'click Drafting Desk in the Millryte menu' : 'open the sign-in link from `drafting-desk serve`'
}
