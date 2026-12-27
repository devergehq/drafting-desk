/** For every program a test starts, with its home in `home`: never this Mac's own `mac.json`, nor
 *  who calls here. */
export const env = home => ({ ...process.env, HOME: home, MILLRYTE_CALLER: undefined })
