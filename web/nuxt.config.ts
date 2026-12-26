/*
 * Drafting Desk's dashboard.
 *
 * Static and client-side only: `nuxt generate` writes web/.output/public, and
 * `cargo build` embeds it in the `drafting-desk` binary. The API is the binary's.
 * Fonts are bundled so the dashboard asks nothing of the network.
 */
const devApi = process.env.DRAFTING_DESK_API ?? 'http://127.0.0.1:7341'

export default defineNuxtConfig({
  ssr: false,
  devtools: { enabled: false },
  compatibilityDate: '2026-10-08',
  app: {
    head: {
      htmlAttrs: { lang: 'en' },
      title: 'Drafting Desk',
      meta: [
        { name: 'viewport', content: 'width=device-width, initial-scale=1' },
        { name: 'description', content: 'Draft the design before the code.' },
      ],
    },
  },
  css: [
    '@fontsource/instrument-sans/latin-400.css',
    '@fontsource/instrument-sans/latin-500.css',
    '@fontsource/instrument-sans/latin-600.css',
    '@fontsource/jetbrains-mono/latin-400.css',
    '@fontsource/jetbrains-mono/latin-500.css',
    '~/assets/css/tokens.css',
  ],
  nitro: {
    prerender: { routes: ['/'], crawlLinks: false, failOnError: true },
    // The binary refuses a Host or Origin that is not its own, so the dev proxy names it.
    devProxy: {
      '/api': { target: `${devApi}/api`, changeOrigin: true, headers: { origin: devApi } },
    },
  },
  typescript: {
    strict: true,
    // `pnpm run typecheck` reads the tests too. The paths start at .nuxt.
    tsConfig: { include: ['../test/**/*', '../e2e/**/*', '../vitest.config.ts'] },
  },
})
