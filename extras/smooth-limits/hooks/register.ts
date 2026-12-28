import type { Register } from 'claude-code'

// The sessions of the Claude app have no status line, so this tells Smooth the same: how much of the plan is used and when it
// starts over. The account is the one the app is signed in to. Nothing leaves this PC.
export const register: Register = on => {
  on('session.measure', async ($, e, next) => {
    const limits: Record<string, { used_percentage: number; resets_at: number }> = {}
    for (const w of e.rateLimits) {
      const at = w.resetsAt === undefined ? NaN : Date.parse(w.resetsAt)
      if (w.kind === 'five_hour' || w.kind === 'seven_day') {
        limits[w.kind] = { used_percentage: w.percentUsed, resets_at: Number.isNaN(at) ? 0 : Math.floor(at / 1000) }
      }
    }
    if (Object.keys(limits).length > 0 && (await $.env.get('CLAUDE_CODE_ENTRYPOINT')) === 'claude-desktop') {
      try {
        const settings = JSON.parse(await $.fs.read(`${await $.env.get('APPDATA')}/Claude/config.json`))
        const org: unknown = settings.lastActiveOrgUuid
        if (typeof org === 'string' && org !== '') {
          await $.fs.write(`${await $.env.get('LOCALAPPDATA')}/Smooth/claude-desktop.json`, JSON.stringify({ org, rate_limits: limits }))
        }
      } catch {
        // The bar keeps the last numbers; a session must not notice.
      }
    }
    return next(e)
  })
}
