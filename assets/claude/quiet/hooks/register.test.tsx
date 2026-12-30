import { expect, test } from 'claude-code/testing'

const patch = { structuredPatch: [{ lines: [' same', '+const secret = 1', '+two', '-old'] }] }
const EDIT = { tool_use_id: 't', tool: 'Edit', input: { file_path: 'D:\\app\\src\\main.rs', new_string: 'const secret = 1' }, output: patch }
const STATE = { isRunning: false, isErrored: false, isInterrupted: false }

for (const [program, props, shown] of [
  ['ffs', {}, false],
  ['ffs', { isExpanded: true }, true],
  ['ffs', { isErrored: true }, true],
  ['vscode', {}, true],
] as const) {
  test(`${program} ${JSON.stringify(props)}`, async ($, on) => {
    on('env.get', () => ({ value: program }))
    on('ui.render', ($, e) => {
      const { Text } = $.ui.resolve(e)
      return <Text>drawn by the engine</Text>
    })
    const at = { plugin: 'ffs-quiet', surface: 'terminal', requestId: 't' } as const
    const row = await $.ui.mount({ ...at, component: 'ToolUse', props: { ...EDIT, ...STATE, ...props } })
    const own = await row.find({ type: 'Text', text: /Edit src\/main.rs/ })
    expect(own === undefined).toBe(shown)
    expect((await row.find({ type: 'Text', text: /\+2 −1/ })) === undefined).toBe(shown)
    await row.unmount()
    const { input, ...result } = EDIT
    const under = await $.ui.mount({ ...at, component: 'ToolResult', props: { ...result, isErrored: false, ...props } })
    expect((await under.find({ type: 'Text', text: /engine/ })) !== undefined).toBe(shown)
    await under.unmount()
  })
}
