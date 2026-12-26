import type { RouterConfig } from '@nuxt/schema'

export default {
  // Nuxt asks for a history just before the router starts to watch the address. The sign-in
  // link has to be out of it by then: the router keeps the address it saw, and writes it
  // back into the browser's history on the next click.
  history: () => {
    if (import.meta.client) watchForLinks()
    return null // the usual one
  },
} satisfies RouterConfig
