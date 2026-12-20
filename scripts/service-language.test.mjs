import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { serviceLanguage } from '../src/serviceLanguage.ts'

for (const [kind, command, icon] of [
  ['Gradle', '', 'java'], ['Maven', '', 'java'], ['Java', '', 'java'],
  ['Go', 'go run .', 'go'], ['PHP', '', 'php'], ['Python', '', 'python'], ['Rust', '', 'rust'],
  ['npm', '', 'nodejs'], ['pnpm', '', 'nodejs'], ['yarn', '', 'nodejs'],
  ['自定义', '"C:\\Program Files\\Java\\bin\\java.exe" -jar app.jar', 'java'],
  ['自定义', './gradlew bootRun', 'java'], ['Shell', '/usr/bin/python3.12 app.py', 'python'],
  ['自定义', 'node server.mjs', 'javascript'], ['Shell', 'node server.ts', 'typescript'],
  ['自定义', 'go run .', 'go'], ['Shell', 'echo go run .', ''], ['未知', '', ''],
]) {
  assert.equal(serviceLanguage(kind, command).icon, icon, kind + ' ' + command)
  if (icon) assert.ok(existsSync(new URL('../public/devicon/' + icon + '.svg', import.meta.url)))
}
assert.equal(serviceLanguage('Gradle').title, 'Java · Gradle')
