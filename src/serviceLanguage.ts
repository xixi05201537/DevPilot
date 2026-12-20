const languages = {
  java: 'Java', go: 'Go', python: 'Python', php: 'PHP', rust: 'Rust',
  javascript: 'JavaScript', typescript: 'TypeScript', nodejs: 'Node.js',
}

const tools = new Map<string, keyof typeof languages>([
  ['java', 'java'], ['javaw', 'java'], ['maven', 'java'], ['mvn', 'java'], ['mvnw', 'java'],
  ['gradle', 'java'], ['gradlew', 'java'], ['go', 'go'], ['python', 'python'], ['py', 'python'],
  ['php', 'php'], ['rust', 'rust'], ['cargo', 'rust'], ['rustc', 'rust'],
  ['node', 'nodejs'], ['node.js', 'nodejs'], ['npm', 'nodejs'], ['pnpm', 'nodejs'], ['yarn', 'nodejs'],
  ['javascript', 'javascript'], ['typescript', 'typescript'], ['tsx', 'typescript'], ['ts-node', 'typescript'],
])

export function serviceLanguage(kind: string, command = '') {
  const scanned = tools.get(kind?.toLowerCase())
  let icon = scanned
  if (!icon && command) {
    // Match only the executable, never arbitrary words in a shell command or its arguments.
    const first = command.trim().match(/^(?:"([^"]+)"|'([^']+)'|(\S+))/)
    const exe = (first?.[1] || first?.[2] || first?.[3] || '').split(/[\\/]/).pop()!
      .toLowerCase().replace(/\.(exe|cmd|bat)$/, '').replace(/^python\d+(\.\d+)?$/, 'python')
    icon = tools.get(exe)
    if (exe === 'node') {
      const script = command.trim().slice(first![0].length).trimStart()
      if (/^["']?[^\s"']+\.[cm]?js["']?(?:\s|$)/i.test(script)) icon = 'javascript'
      if (/^["']?[^\s"']+\.[cm]?ts["']?(?:\s|$)/i.test(script)) icon = 'typescript'
    }
  }
  if (!icon) return { icon: '', title: '自定义命令' }
  const name = languages[icon]
  return { icon, title: scanned && kind.toLowerCase() !== name.toLowerCase() ? name + ' · ' + kind : name }
}
