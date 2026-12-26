// Links the agent records: a session's PR. Pure, so the unit tests can hold it.

/** "PR #18" for a GitHub or GitLab pull/merge request URL; else the host and path. */
export function prLabel(url: string): string {
  const m = /\/(?:pull|pulls|merge_requests)\/(\d+)/.exec(url)
  if (m) return `PR #${m[1]}`
  try {
    const u = new URL(url)
    return `${u.host}${u.pathname === '/' ? '' : u.pathname}`
  }
  catch {
    return url
  }
}

/** "devergehq/drafting-desk" from a GitHub PR URL, for the PR card's second line. */
export function prRepo(url: string): string {
  try {
    const u = new URL(url)
    const parts = u.pathname.split('/').filter(Boolean)
    return parts.length >= 2 ? `${u.host === 'github.com' ? '' : `${u.host}/`}${parts[0]}/${parts[1]}` : u.host
  }
  catch {
    return ''
  }
}

/** Only https opens: the store refuses anything else, and this holds it on screen too. */
export function safePr(url: string | null | undefined): string | null {
  return url && /^https:\/\/\S+$/.test(url) ? url : null
}
