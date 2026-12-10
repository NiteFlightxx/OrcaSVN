const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const css = fs.readFileSync('src/workbench-theme.css', 'utf8')
const presets = fs.readFileSync('src/workbench-palettes.css', 'utf8')
const luminance = hex => {
  const values = hex.slice(1).match(/../g).map(value => {
    const channel = parseInt(value, 16) / 255
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4
  })
  return values[0] * 0.2126 + values[1] * 0.7152 + values[2] * 0.0722
}
const contrast = (a, b) => {
  const x = luminance(a), y = luminance(b)
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}
const mix = (accent, background, fraction) => '#' + [1, 3, 5].map(offset =>
  Math.round(parseInt(accent.slice(offset, offset + 2), 16) * fraction + parseInt(background.slice(offset, offset + 2), 16) * (1 - fraction)).toString(16).padStart(2, '0')
).join('')

const dark = 'html:root.theme-dark, html:root.dark'
function palette(...selectors) {
  const tokens = Object.fromEntries(selectors.flatMap(selector => {
    const stylesheet = selector.includes('[data-palette') ? presets : css
    const start = stylesheet.indexOf(selector + ' {')
    assert.ok(start >= 0, 'Missing CSS block: ' + selector)
    const block = stylesheet.slice(start).split('}')[0]
    return [...block.matchAll(/(--[\w-]+):\s*(#[\da-f]{6}|var\(--[\w-]+\));/gi)]
      .map(([, name, value]) => [name, value])
  }))
  const resolve = (name, seen = new Set()) => {
    assert.ok(!seen.has(name), `Circular palette reference: ${name}`)
    seen.add(name)
    const value = tokens[name]
    const alias = value?.match(/^var\((--[\w-]+)\)$/)?.[1]
    return alias ? resolve(alias, seen) : value
  }
  return Object.fromEntries(Object.keys(tokens).map(name => [name, resolve(name)]))
}

for (const [name, selectors, source] of [
  ['light', ['html:root'], { background: '#fbfbfc', foreground: '#0b0b0c', stage: '#ececee', surface: '#ffffff', ring: '#2788f5' }],
  ['dark', ['html:root', dark], { background: '#08090a', foreground: '#f4f4f5', stage: '#121315', surface: '#0d0e10', ring: '#3291ff' }],
]) {
  test(`${name} reading text, selections and diff colors retain normal-text contrast`, () => {
    const colors = palette(':root', ...selectors)
    const pairs = []
    for (const surface of ['surface', 'surface-container-lowest', 'surface-container-low', 'surface-container', 'surface-container-high', 'surface-container-highest']) {
      for (const text of ['on-surface', 'on-surface-variant']) pairs.push([`--md-sys-color-${text}`, `--md-sys-color-${surface}`])
    }
    pairs.push(['--md-sys-color-on-primary', '--md-sys-color-primary'], ['--md-sys-color-on-primary-container', '--md-sys-color-primary-container'])
    for (const kind of ['added', 'error', 'modified', 'unversioned']) pairs.push([`--app-color-status-${kind}-text`, `--app-color-status-${kind}-bg`])
    pairs.push(['--app-color-diff-meta-text', '--app-color-diff-meta-bg'])
    pairs.push(['--app-color-history-selection-text', '--app-color-history-selection-bg'])
    pairs.push(['--md-sys-color-on-surface', '--source-titlebar'])
    for (const [text, background] of pairs) {
      assert.ok(colors[text] && colors[background], `${name}: missing color for ${text} / ${background}`)
      const ratio = contrast(colors[text], colors[background])
      assert.ok(ratio >= 4.5, `${name}: ${text} / ${background} contrast is ${ratio.toFixed(2)}, expected at least 4.5`)
    }
    const reflectiveFill = mix('#ffffff', colors['--md-sys-color-primary'], .08)
    assert.ok(contrast(colors['--md-sys-color-on-primary'], reflectiveFill) >= 4.5)
    assert.ok(contrast(colors['--md-sys-color-on-primary'], colors['--md-sys-color-primary-hover']) >= 4.5)
    for (const background of ['--app-color-history-bg', '--app-color-history-hover']) {
      for (const opacity of [1, 0.65]) {
        const text = mix(colors['--app-color-history-text'], colors[background], opacity)
        assert.ok(contrast(text, colors[background]) >= 4.5, `${name}: neutral history text at ${opacity} opacity must remain readable`)
      }
    }

  })
  test(`${name} workbench uses the official Liquid Glass UI palette roles`, () => {
    const colors = palette(':root', ...selectors)
    assert.deepEqual({
      background: colors['--source-titlebar'],
      foreground: colors['--md-sys-color-primary'],
      stage: colors['--workbench-stage'],
      surface: colors['--md-sys-color-surface-container-lowest'],
      ring: colors['--workbench-ring'],
    }, source)
    assert.equal(colors['--md-sys-color-on-primary'], source.background)
    assert.equal(colors['--workbench-brand'], '#3291ff')
    assert.ok(contrast(source.ring, source.surface) >= 3)
    const selection = mix(colors['--workbench-brand'], source.surface, .25)
    assert.ok(contrast(source.foreground, selection) >= 4.5)
    assert.doesNotMatch(css, /\[data-accent=/)
  })
}

const custom = 'html:root[data-palette]:not([data-palette="liquid-glass"])'
for (const mode of ['light', 'dark']) {
  test(`${mode} palette presets maintain distinct surfaces and readable controls`, () => {
    const selectors = mode === 'dark' ? [':root', 'html:root', dark] : [':root', 'html:root']
    const original = palette(...selectors)
    const seen = new Map()
    for (const id of ['ocean', 'iris', 'forest', 'sand', 'rose']) {
      const preset = `[data-palette="${id}"]`
      const colors = palette(...selectors, custom, preset,
        ...(mode === 'dark' ? [`:is(html.theme-dark, html.theme-dark *)${preset}`] : []))
      const roles = ['--workbench-stage', '--source-titlebar', '--md-sys-color-surface-container-lowest',
        '--md-sys-color-primary', '--md-sys-color-primary-container']
      for (const role of roles) {
        const values = seen.get(role) ?? new Set([original[role]])
        assert.ok(colors[role] && !values.has(colors[role]), `${id}: duplicate value for ${role}`)
        values.add(colors[role])
        seen.set(role, values)
      }
      const check = (text, fill, minimum = 4.5) => {
        const ratio = contrast(colors[text], colors[fill])
        assert.ok(ratio >= minimum, `${id} ${mode}: ${text} / ${fill} = ${ratio.toFixed(2)}`)
      }
      for (const background of ['--source-titlebar', '--workbench-stage', ...[
        'lowest', 'low', '', 'high', 'highest',
      ].map(tier => '--md-sys-color-surface-container' + (tier ? '-' + tier : ''))]) {
        check('--md-sys-color-on-surface', background)
        check('--md-sys-color-on-surface-variant', background)
        check('--workbench-ring', background, 3)
      }
      check('--el-text-color-placeholder', '--md-sys-color-surface-container-low')
      check('--md-sys-color-on-primary-container', '--md-sys-color-primary-container')
      check('--workbench-ring', '--md-sys-color-primary-container', 3)
      check('--asset-grid-selection', '--asset-grid-surface', 3)
      for (const state of ['', '-hover', '-active']) {
        check('--md-sys-color-on-primary', '--md-sys-color-primary' + state)
      }
      const sheen = mix('#ffffff', colors['--md-sys-color-primary'], .08)
      assert.ok(contrast(colors['--md-sys-color-on-primary'], sheen) >= 4.5, `${id} primary sheen`)
      const selectionSheen = mix('#ffffff', colors['--md-sys-color-primary-container'], mode === 'dark' ? .16 : .74)
      assert.ok(contrast(colors['--md-sys-color-on-primary-container'], selectionSheen) >= 4.5, `${id} selection sheen`)
      check('--app-color-diff-meta-text', '--app-color-diff-meta-bg')
      check('--app-color-status-unversioned-text', '--app-color-status-unversioned-bg')
      for (const kind of ['added', 'modified', 'error']) {
        const text = `--app-color-status-${kind}-text`
        const background = `--app-color-status-${kind}-bg`
        assert.equal(colors[text], original[text])
        assert.equal(colors[background], original[background])
        check(text, background)
      }
    }
  })
}
