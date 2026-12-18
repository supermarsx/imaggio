#!/usr/bin/env node
'use strict'

// A narrow regression guard, not a sandbox or transitive dependency attestation.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')

function sourceViolation(source) {
  return /\b(?:std|tokio|async_std)\s*::\s*(?:\{\s*)?process\b|\bCommand\s*::\s*new\b|\b(?:tauri_plugin_shell|libloading)\b|\b(?:dlopen|LoadLibrary[AW]?)\s*\(/.test(source)
}

function packagedBinary(file, bytes) {
  return /\.(?:exe|dll|so(?:\.\d+)*|dylib|bat|cmd|ps1|sh|appimage|msi|au3|zip|7z)$/i.test(file) ||
    bytes.subarray(0, 2).toString() === 'MZ' ||
    ['7f454c46', 'feedface', 'cefaedfe', 'feedfacf', 'cffaedfe', 'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca'].includes(bytes.subarray(0, 4).toString('hex'))
}

function assertConfig(config) {
  assert.equal(config.build.frontendDist, '../app/frontend', 'Native app must embed the curated frontend only')
  assert.equal(config.bundle?.externalBin?.length ?? 0, 0, 'Tauri sidecars are not allowed')
  assert.equal(Object.keys(config.bundle?.resources ?? {}).length, 0, 'Review any new bundled resource before allowing it')
}

function walk(root, check) {
  for (const entry of fs.readdirSync(root, { withFileTypes: true })) {
    const file = path.join(root, entry.name)
    if (entry.isDirectory()) walk(file, check)
    else {
      assert(entry.isFile(), 'Unexpected non-file in audited tree: ' + file)
      check(file)
    }
  }
}

function main() {
  assert(!sourceViolation('office2pdf::convert(input)'))
  assert(!sourceViolation('unsafe extern "C" { fn linked_transform(); }'))
  assert(sourceViolation('use std::process as child;'))
  assert(sourceViolation('std :: process :: Command :: new("soffice")'))
  assert(sourceViolation('tauri_plugin_shell::init()'))
  assert(sourceViolation('libloading::Library::new(p)'))
  assert(packagedBinary('renamed.dat', Buffer.from('7f454c46', 'hex')))
  assert(packagedBinary('legacy.cmd', Buffer.from('echo test')))
  assert(!packagedBinary('font.woff2', Buffer.from('wOF2')))
  assert.throws(() => assertConfig({ build: { frontendDist: '../app' } }))
  assert.throws(() => assertConfig({ build: { frontendDist: '../app/frontend' }, bundle: { externalBin: ['converter'] } }))

  const root = path.join(__dirname, '..')
  const sources = path.join(root, 'src-tauri', 'src')
  walk(sources, file => {
    if (file.endsWith('.rs')) {
      assert(!sourceViolation(fs.readFileSync(file, 'utf8')), 'Review process or runtime-library loading in ' + path.relative(root, file))
    }
  })
  for (const file of fs.readdirSync(path.join(root, 'src-tauri'))) {
    if (/^tauri(?:\.[^.]+)?\.conf\.json$/.test(file)) {
      const config = JSON.parse(fs.readFileSync(path.join(root, 'src-tauri', file), 'utf8'))
      // An override may omit frontendDist but cannot redirect it.
      if (file !== 'tauri.conf.json') config.build = { frontendDist: '../app/frontend', ...config.build }
      assertConfig(config)
    }
  }
  walk(path.join(root, 'app', 'frontend'), file => {
    assert(!packagedBinary(file, fs.readFileSync(file)), 'Unexpected executable/archive in embedded frontend: ' + path.relative(root, file))
  })
  console.log('Native conversion boundary: application sources and embedded frontend passed')
}

if (require.main === module) main()
module.exports = { assertConfig, packagedBinary, sourceViolation }
