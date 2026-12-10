const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')

const source = fs.readFileSync('src/utils/appRelease.ts', 'utf8')
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS },
}).outputText

function harness(installer) {
  const commands = []
  const opened = []
  const mocks = {
    '@tauri-apps/api/core': { invoke: async command => {
      commands.push(command)
      return installer
    } },
    '@tauri-apps/plugin-shell': { open: async url => opened.push(url) },
    '../../package.json': { default: { version: '0.6.5-rc.11' } },
  }
  const context = {
    exports: {},
    require(name) {
      assert.ok(name in mocks, name)
      return mocks[name]
    },
  }
  vm.runInNewContext(compiled, context)
  return { ...context.exports, commands, opened }
}

test('download opens the installer URL and does not navigate to the release list', async () => {
  const installer = 'https://github.com/NiteFlightxx/OrcaSVN/releases/download/v0.6.5/ForkSVN_0.6.5_x64-setup.exe'
  const app = harness(installer)
  assert.equal(await app.downloadUpdate(), true)
  assert.deepEqual(app.commands, ['latest_windows_installer'])
  assert.deepEqual(app.opened, [installer])
})

test('the latest installed version leaves the browser closed', async () => {
  const app = harness(null)
  assert.equal(await app.downloadUpdate(), false)
  assert.deepEqual(app.opened, [])
})

test('release history can still open the fork releases without requesting the feed', async () => {
  const app = harness(null)
  await app.openReleasePage()
  assert.deepEqual(app.commands, [])
  assert.deepEqual(app.opened, ['https://github.com/NiteFlightxx/OrcaSVN/releases'])
})
