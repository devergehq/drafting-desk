import { execFileSync, spawn } from 'node:child_process'
import type { ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { cpSync, mkdtempSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

import { test as base, expect } from '@playwright/test'
import type { Browser, BrowserContext, Page } from '@playwright/test'

import { env as envIn } from './env.mjs'
import { TOKEN } from './playwright.config'

export { expect }

/*
 * A desk for each worker: its own copy of the seeded store, its own server, its own port. So
 * tests run side by side and no worker sees what another one changed. A file that names its own
 * `store` also shares it with no other file.
 */
export const bin = resolve(import.meta.dirname, '../../target/debug/drafting-desk')

type State = Awaited<ReturnType<BrowserContext['storageState']>>
/** This worker's desk. A worker is a process, so the helpers outside the tests can use it. */
export const desk = { url: '', port: 0, dir: '', db: '', developer: null as State | null, child: null as ChildProcess | null }

export const env = () => envIn(desk.dir)

/** A port nobody uses now. Another run can still take it first: then the desk stops, and we try again. */
async function freePort(): Promise<number> {
  const s = createServer().listen(0, '127.0.0.1')
  await once(s, 'listening')
  const { port } = s.address() as AddressInfo
  s.close()
  await once(s, 'close')
  return port
}

/** Start this worker's desk, on the port it had if it is named. Signed out, like any new start. */
export async function serve(again?: number): Promise<void> {
  desk.developer = null
  for (let n = 0; n < 5; n++) {
    const port = again ?? await freePort()
    const child = spawn(bin, ['--db', desk.db, 'serve', '--port', String(port), '--no-open', '--developer', 'e2e-developer'], {
      stdio: ['ignore', 'ignore', 'inherit'],
      env: { ...env(), DRAFTING_DESK_E2E_TOKEN: TOKEN },
    })
    const until = Date.now() + 30_000
    while (child.exitCode === null && Date.now() < until) {
      if (await fetch(`http://127.0.0.1:${port}/health`).then(r => r.ok, () => false) && child.exitCode === null) {
        Object.assign(desk, { port, url: `http://127.0.0.1:${port}`, child })
        return
      }
      await new Promise(r => setTimeout(r, 50))
    }
    child.kill()
  }
  throw new Error('The desk for this worker did not start.')
}

/** Stop this worker's desk, as the app does, or at once. */
export async function stopDesk(signal: NodeJS.Signals = 'SIGTERM') {
  const child = desk.child
  desk.child = null
  if (!child || child.exitCode !== null || child.signalCode !== null) return
  const gone = once(child, 'exit')
  child.kill(signal)
  await gone
}

export const test = base.extend<object, { store: string, served: void }>({
  store: ['shared', { option: true, scope: 'worker' }],
  served: [async ({ store }, use) => {
    desk.dir = mkdtempSync(join(tmpdir(), `drafting-desk-${store}-`))
    desk.db = join(desk.dir, 'desk.db')
    cpSync(process.env.E2E_SEED!, desk.dir, { recursive: true })
    await serve()
    await use()
    await stopDesk()
    rmSync(desk.dir, { recursive: true, force: true })
  }, { scope: 'worker', auto: true }],
  baseURL: async ({ served: _ }, use) => { await use(desk.url) },
})

/** The agent's side: the CLI, on the same store the server reads. */
export const agent = (...args: string[]): string => execFileSync(bin, ['--db', desk.db, ...args], { encoding: 'utf8', env: env() })

/** Signed in as the developer, on an empty page. The sign-in link works once, so the first call
 *  uses it and the cookie is kept. That the page takes the link and says so is in desk.spec.ts
 *  and link.spec.ts. */
export async function developerPage(browser: Browser): Promise<Page> {
  if (!desk.developer) {
    const ctx = await browser.newContext({ baseURL: desk.url })
    const r = await ctx.request.post('/api/auth', { data: { token: TOKEN }, headers: { origin: desk.url } })
    expect(r.status(), 'signing in').toBe(200)
    desk.developer = await ctx.storageState()
    await ctx.close()
  }
  const ctx = await browser.newContext({ storageState: desk.developer, baseURL: desk.url })
  return ctx.newPage()
}

interface Asked { ref: string, content_hash: string, waiting?: { id: number } | null }
/** The developer agrees, somewhere else than on this page, to the edit that an agent asks for on
 *  a confirmed item: until then nothing changes (DEV-1770). */
export async function sayYes(page: Page, slug: string, ref: string) {
  const p = JSON.parse(agent('session', 'show', slug)) as Record<'requirements' | 'sheets' | 'decisions', Asked[]>
  const x = [...p.requirements, ...p.sheets, ...p.decisions].find(i => i.ref === ref)!
  const data = { agreed: true, seen: [{ ref, hash: x.content_hash }], note: '' }
  const r = await page.request.post(`/api/sessions/${slug}/changes/${x.waiting!.id}`, { data, headers: { origin: desk.url } })
  expect(r.status(), `agreeing to the edit of ${ref}`).toBe(200)
}
