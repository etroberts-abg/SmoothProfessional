import { expect, mock, test } from 'claude-code/testing'

const HOME = { APPDATA: 'C:/R', LOCALAPPDATA: 'C:/L' }
const measured = {
  context: { window: 1 },
  rateLimits: [
    { kind: 'five_hour', percentUsed: 60.5, resetsAt: '1970-01-01T00:01:40.000Z' },
    { kind: 'seven_day', percentUsed: 21 },
    { kind: 'spend_limit', percentUsed: 3 },
  ],
  changed: ['rateLimits'],
} as never

for (const [entry, writes] of [['claude-desktop', 1], ['cli', 0]] as const) {
  test(`a session of ${entry} writes ${writes}`, async ($, on) => {
    const wrote: { path: string; data: unknown }[] = []
    mock.env(on, { ...HOME, CLAUDE_CODE_ENTRYPOINT: entry })
    on('session.measure', () => ({ changed: [] }))
    on('fs.read', () => ({ value: '{"lastActiveOrgUuid":"a"}' }) as never)
    on('fs.write', (_, e) => {
      wrote.push(e as never)
      return { value: undefined } as never
    })
    await $.session.measure(measured)
    expect(wrote.length).toEqual(writes)
    if (writes) {
      expect(JSON.stringify(wrote[0])).toContain('claude-desktop.json')
      expect(JSON.stringify(wrote[0])).toContain('60.5')
    }
  })
}
