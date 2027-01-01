import { takeAuthToken } from '~/utils/desk'
import { NoAnswer, call } from '~/utils/call'
import { signInFrom } from '~/utils/use'

/** Whether this browser has the sign-in. */
const signed = ref(false)
/** Why nothing can be decided from this Mac although it is signed in, in the desk's words. */
const noSignOff = ref<string | null>(null)
/** Whether you can decide here: answer, accept, confirm, close. */
const developer = computed(() => signed.value && !noSignOff.value)
/** Whether the desk has said who is signed in. Until then the page says neither. */
const known = ref(false)
/** The name confirms are recorded under; null from a binary before 0.7.1. */
const developerName = ref<string | null>(null)
/** Whether the Millryte app runs this desk: then a sign-in link comes from its menu. */
const byApp = ref(false)
/** What became of the last link, until the person closes it. */
const linkNotice = ref<string | null>(null)

const NOT_SIGNED_IN = 'You are not signed in. Open Drafting Desk from the Millryte menu again.'
/** What Millryte said about a link, while the desk could not be asked who is signed in. */
let unsure: string | null = null

/** Signing in is quick, and nothing else is on the page until it is over. */
const SOON_MS = 5000

/** The link the page was opened with, until it is traded. */
let opened: string | null = null
let first: Promise<void> | undefined

/** Read the link's token and take it out of the address at once. */
function take(): string | null {
  const token = takeAuthToken(window.location)
  if (token) history.replaceState(null, '', window.location.pathname + window.location.search)
  return token
}

/**
 * Take a sign-in link out of the address whenever one arrives. Opened in a tab that shows
 * this page already, it changes only the part after `#`, and nothing loads. Called once,
 * before the router starts: see router.options.ts.
 */
export function watchForLinks() {
  opened = take()
  const arrived = () => {
    const token = take()
    if (token) void trade(token, true)
  }
  // `popstate` comes first, and before the router's own.
  window.addEventListener('popstate', arrived)
  window.addEventListener('hashchange', arrived)
}

/** Only when a page opens: later, somebody may be reading or writing on it. */
let mayMove = true
/**
 * The app signs the person in at the name they gave this desk, and a browser keeps a sign-in for
 * one address only. So a page opened at the desk's own address goes to the same page at that name.
 * Only if the desk answers there: with the proxy down, this page is the one that works.
 */
async function goWhereSignedIn(at: string) {
  try {
    const r = await fetch(`${at}/health`, { cache: 'no-store', credentials: 'omit', signal: AbortSignal.timeout(3000) })
    if (!r.ok) return
  }
  catch { return }
  const { pathname, search, hash } = window.location
  window.location.replace(`${at}${pathname}${search}${hash}`)
}

/** Questions are numbered, so that an answer from before a newer one is not believed. */
let asked = 0
let heard = 0
let again: ReturnType<typeof setTimeout> | undefined

/** Ask who is signed in, and say whether it is the developer. Without an answer, what the page knows stands. */
async function ask(): Promise<boolean> {
  const mine = ++asked
  try {
    const who = await call<{ developer: boolean, name?: string, app?: boolean, no_sign_off?: string, signs_in_at?: string }>('/api/whoami', {}, SOON_MS)
    if (mine < heard) return signed.value
    heard = mine
    // Whatever was wrong with a link does not matter any more.
    if (who.developer && !signed.value) linkNotice.value = null
    signed.value = who.developer
    // Now the desk can be asked, and its answer takes the place of what Millryte said.
    if (unsure !== null && linkNotice.value === unsure) linkNotice.value = who.developer ? null : NOT_SIGNED_IN
    unsure = null
    noSignOff.value = who.no_sign_off ?? null
    developerName.value = who.name ?? null
    byApp.value = who.app ?? false
    known.value = true
    if (mayMove && !who.developer && who.signs_in_at) void goWhereSignedIn(who.signs_in_at)
    mayMove = false
    return who.developer
  }
  catch {
    // The page's own reads say what is wrong. This asks until it has been told once.
    clearTimeout(again)
    if (!known.value) again = setTimeout(ask, 3000)
    return false
  }
}

/** Links are numbered too: only the newest has anything to say. */
let links = 0

/** Trade a link's token for the cookie. `open`: the page was on screen when it came. */
async function trade(token: string, open: boolean) {
  const mine = ++links
  const say = (words: string) => { if (mine === links) linkNotice.value = words }
  linkNotice.value = unsure = null
  try {
    await call('/api/auth', { method: 'POST', body: JSON.stringify({ token }) }, SOON_MS)
  }
  catch (e) {
    if (e instanceof NoAnswer && e.kind === 'said' && e.says !== 'no_right') {
      // This browser may have the sign-in already, from an earlier link. So the page says that it
      // has not only when the desk says so now.
      const before = heard
      void ask().then(() => {
        if (heard !== before) return signed.value ? undefined : say(NOT_SIGNED_IN)
        say(e.message)
        if (mine === links) unsure = e.message
      })
      return
    }
    if (e instanceof NoAnswer) {
      say(e.kind !== 'unreachable' ? e.message : 'The sign-in did not reach Drafting Desk. Open a new link.')
      if (!known.value) void ask()
      return
    }
    // A browser may load a link twice, and then the other load used it. Whoever is signed in
    // needs no word about that. The other one's cookie may be a moment behind.
    for (const wait of [0, 300, 1000]) {
      await new Promise(done => setTimeout(done, wait))
      if (await ask()) return
    }
    say(e instanceof Error ? e.message : String(e))
    return
  }
  // The desk said yes. That is an answer too, and newer than any question asked before it.
  heard = ++asked
  signed.value = known.value = true
  await ask()
  if (open && signed.value) say('You are signed in.')
}

export function useSignIn() {
  return {
    developer,
    signed: readonly(signed),
    noSignOff: readonly(noSignOff),
    known: readonly(known),
    developerName: readonly(developerName),
    linkNotice,
    /** Use the link the page was opened with, if any, and see who is signed in. Once. */
    signIn: () => first ??= opened ? trade(opened, false) : ask().then(() => {}),
    /** Another tab may have signed in, which signs this one in too. The right to sign off may have been switched, on or off. */
    lookAgain: () => { void ask() },
    /** The desk refused something. The right to sign off may have been taken away meanwhile. */
    askAgain: () => { void ask() },
    /** How to get the sign-in, in words. */
    signInHow: computed(() => signInFrom(byApp.value)),
  }
}
