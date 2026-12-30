import type { Register } from 'claude-code'

const CHANGES = ['Edit', 'Write', 'NotebookEdit']
const COMMANDS = ['Bash', 'PowerShell']
const LONGEST = 72

type Input = { file_path?: string; notebook_path?: string; command?: string; description?: string }
type Output = { structuredPatch?: { lines: string[] }[]; content?: string; type?: string }

/** One line that says what the call does, without any code of it. */
function label(tool: string, input: Input): string {
  const path = input.file_path ?? input.notebook_path
  const text = path ? path.split(/[\\/]/).slice(-2).join('/') : input.description || (input.command ?? '').trim().split('\n')[0]
  const verb = path ? (tool === 'Write' ? 'Write' : 'Edit') : 'Run'
  const line = `${verb} ${text}`
  return line.length > LONGEST ? `${line.slice(0, LONGEST - 1)}…` : line
}

/** How many lines came and went, if the result says so. */
function count(output: unknown): string {
  const { structuredPatch = [], content, type } = (output ?? {}) as Output
  if (type === 'create' && typeof content === 'string') {
    return `+${content.replace(/\n$/, '').split('\n').length}`
  }
  const lines = structuredPatch.flatMap(hunk => hunk.lines)
  const [more, less] = ['+', '-'].map(sign => lines.filter(line => line.startsWith(sign)).length)
  return lines.length > 0 ? `+${more} −${less}` : ''
}

// Only what is drawn changes. What the model reads, the dialogs that ask for permission and Ctrl+O stay as they are.
export const register: Register = on => {
  on('ui.render', { component: 'ToolUse' }, async ($, e, next) => {
    const { tool, input, output, isExpanded, isErrored, isInterrupted, isRunning } = e.props
    const known = CHANGES.includes(tool) || COMMANDS.includes(tool)
    if (!known || isExpanded || isErrored || isInterrupted || (await $.env.get('TERM_PROGRAM')) !== 'ffs') {
      return next(e)
    }
    const { Box, Text } = $.ui.resolve(e)
    return (
      <Box flexDirection="row" gap={1}>
        <Text dimColor={isRunning}>●</Text>
        <Text>{label(tool, input as Input)}</Text>
        <Text dimColor>{CHANGES.includes(tool) ? count(output) : ''}</Text>
      </Box>
    )
  })

  on('ui.render', { component: 'ToolResult' }, async ($, e, next) => {
    const { tool, isExpanded, isErrored } = e.props
    const known = CHANGES.includes(tool) || COMMANDS.includes(tool)
    if (!known || isExpanded || isErrored || (await $.env.get('TERM_PROGRAM')) !== 'ffs') {
      return next(e)
    }
    const { Box } = $.ui.resolve(e)
    return <Box />
  })
}
