import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

// Only the CI checkout is stamped. Re-running a build produces the same tag.
const root = process.cwd()
const read = file => readFileSync(resolve(root,file),'utf8')
const base = JSON.parse(read('package.json')).version
const [major,minor,patch] = base.split('.').map(Number)
const run = Number(process.argv[2])
if(!Number.isSafeInteger(run)||run<1||patch+run>65535) throw Error('Invalid CI run number')
// An explicit release commit ships the tested version. Normal pushes keep auto-numbering.
const title = process.env.GITHUB_EVENT_NAME === 'push'
  ? JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, 'utf8')).head_commit?.message?.split(/\r?\n/)[0]
  : undefined
const requested = /^Release DevPilot v(\d+\.\d+\.\d+)$/.exec(title || '')?.[1]
if (requested && requested !== base) throw Error('Release title does not match package.json')
const version = requested || [major,minor,patch+run].join('.')
for (const file of ['package.json','package-lock.json','src-tauri/tauri.conf.json','src-tauri/Cargo.toml','src-tauri/Cargo.lock']) {
  const source = read(file)
  const pattern = file.endsWith('.lock') ? /(name = "devpilot"\s+version = ")([^"\n]+)/ :
    file.endsWith('.toml') ? /(^version = ")([^"\n]+)/m : /("version": ")([^"\n]+)/
  const change = (input,regex) => input.replace(regex,(_,prefix,value)=>{
    if(value!==base)throw Error('Version mismatch in '+file)
    return prefix+version
  })
  if (!pattern.test(source)) throw Error('Missing version in '+file)
  let out = change(source,pattern)
  if(file==='package-lock.json') {
    const rootPackage = /("packages":\s*\{\s*"":\s*\{\s*"name": "devpilot",\s*"version": ")([^"\n]+)/
    if (!rootPackage.test(out)) throw Error('Missing root package in '+file)
    out=change(out,rootPackage)
  }
  if (out!==source) writeFileSync(file,out)
}
console.log(version)
