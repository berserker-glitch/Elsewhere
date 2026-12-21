import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import assert from 'node:assert/strict'

const read = (path) => readFileSync(path, 'utf8')
const json = (path) => JSON.parse(read(path))
const config = json('src-tauri/tauri.conf.json')
const version = config.version
const tag = 'v' + version
const repo = 'berserker-glitch/Elsewhere'
const [command, arg] = process.argv.slice(2)
const stable = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/

function newer(next, current) {
  assert.match(next, stable)
  assert.match(current, stable)
  const a = next.split('.').map(BigInt)
  const b = current.split('.').map(BigInt)
  const i = a.findIndex((n, i) => n !== b[i])
  return i >= 0 && a[i] > b[i]
}

function checkVersions() {
  assert.match(version, stable)
  assert.equal(json('package.json').version, version)
  const lock = json('package-lock.json')
  assert.equal(lock.version, version)
  assert.equal(lock.packages[''].version, version)
  assert.equal(read('Cargo.toml').match(/^version = "([^"]+)"/m)?.[1], version)
  for (const name of ['elsewhere', 'elsewhere-engine', 'elsewhere-server']) {
    assert.ok(read('Cargo.lock').replaceAll('\r\n', '\n').includes('name = "' + name + '"\nversion = "' + version + '"'))
  }
  assert.equal(config.plugins.updater.requireSignedVersion, true)
  assert.deepEqual(config.plugins.updater.endpoints, ['https://github.com/' + repo + '/releases/latest/download/latest.json'])
}

function prepare(next) {
  assert.ok(newer(next, version), 'Choose a newer stable version')
  for (const path of ['src-tauri/tauri.conf.json', 'package.json', 'package-lock.json', 'Cargo.toml', 'Cargo.lock']) {
    const data = read(path)
    const updated = path === 'Cargo.lock'
      ? data.replace(/(name = "elsewhere(?:-engine|-server)?"\r?\nversion = ")[^"]+"/g, '$1' + next + '"')
      : path === 'Cargo.toml'
        ? data.replace('version = "' + version + '"', 'version = "' + next + '"')
        : data.replace('"version": "' + version + '"', '"version": "' + next + '"')
          .replace(/("packages":\s*\{\s*"":\s*\{\s*"name":\s*"elsewhere",\s*"version":\s*")[^"]+"/, '$1' + next + '"')
    writeFileSync(path, updated)
  }
  console.log('Prepared v' + next + '. Review and commit the version files before tagging.')
}

function sign() {
  const dir = 'release'
  const prefix = 'Elsewhere_' + version + '_'
  const targets = {
    'x64-setup.exe': ['windows-x86_64'],
    'universal.app.tar.gz': ['darwin-aarch64', 'darwin-x86_64'],
    'amd64.AppImage': ['linux-x86_64'],
    'universal.dmg': [],
    'server_linux_amd64': [],
  }
  const expected = Object.keys(targets).map((name) => prefix + name)
  assert.deepEqual(readdirSync(dir).sort(), expected.sort())
  const platforms = {}
  const sums = []
  const secret = process.env.TAURI_SIGNING_PRIVATE_KEY?.trim()
  delete process.env.TAURI_SIGNING_PRIVATE_KEY
  assert.ok(secret, 'Missing signing secret')
  const pubkey = Buffer.from(config.plugins.updater.pubkey, 'base64').toString().split('\n')[1].trim()
  for (const [suffix, keys] of Object.entries(targets)) {
    const name = prefix + suffix
    const path = join(dir, name)
    const bytes = readFileSync(path)
    assert.ok(bytes.length > 1_000_000, 'Unexpectedly small artifact ' + name)
    sums.push(createHash('sha256').update(bytes).digest('hex') + '  ' + name)
    execFileSync(process.execPath, ['node_modules/@tauri-apps/cli/tauri.js', 'signer', 'sign', '--app-version', version, path], {
      env: { ...process.env, TAURI_SIGNING_PRIVATE_KEY: secret }, stdio: ['ignore', 'ignore', 'inherit'],
    })
    const signature = read(path + '.sig').trim()
    const decoded = Buffer.from(signature, 'base64')
    writeFileSync('verify.minisig', decoded)
    execFileSync('minisign', ['-V', '-m', path, '-x', 'verify.minisig', '-P', pubkey], { stdio: 'inherit' })
    assert.ok(decoded.toString().split('\n')[2].trim().endsWith('\tversion:' + version))
    const url = 'https://github.com/' + repo + '/releases/download/' + tag + '/' + name
    for (const key of keys) platforms[key] = { signature, url }
  }
  writeFileSync(join(dir, 'SHA256SUMS'), sums.join('\n') + '\n')
  writeFileSync(join(dir, 'latest.json'), JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2) + '\n')
}

checkVersions()
if (command === 'prepare') {
  prepare(arg)
} else {
  assert.equal(process.env.GITHUB_REPOSITORY, repo)
  assert.equal(process.env.GITHUB_REF, 'refs/tags/' + tag)
  if (command === 'check') {
    const published = JSON.parse(execFileSync('gh', ['release', 'list', '--exclude-drafts', '--exclude-pre-releases', '--limit', '100', '--json', 'tagName'], { encoding: 'utf8' }))
    for (const { tagName } of published) {
      if (tagName.startsWith('v') && stable.test(tagName.slice(1))) {
        assert.ok(newer(version, tagName.slice(1)), 'Cannot supersede ' + tagName)
      }
    }
  } else if (command === 'sign') {
    sign()
  } else {
    throw new Error('Expected check, prepare or sign')
  }
}
