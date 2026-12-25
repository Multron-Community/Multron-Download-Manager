import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig, type Plugin } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

function settingsIndex(): Plugin {
  const id = 'virtual:settings-index'
  const components = new URL('./src/components/', import.meta.url)
  const pathOf = (name: string) => fileURLToPath(new URL(name, components))
  const unescape = (found: RegExpExecArray | RegExpMatchArray) => found[1].replace(/\\(.)/g, '$1')
  return {
    name: 'settings-index',
    resolveId: (source) => (source === id ? '\0' + id : undefined),
    load(source) {
      if (source !== '\0' + id) return
      const read = (name: string) => {
        this.addWatchFile(pathOf(name))
        return readFileSync(pathOf(name), 'utf8')
      }
      const index: Record<string, string[]> = {}
      for (const [, section, page] of read('settings/pages.ts').matchAll(/^  (\w+): (\w+)/gm)) {
        const text = read(`settings/${page}.svelte`)
        const names = [...text.matchAll(/@render (?:toggle|row|group)\(\s*(?:t\()?'((?:[^'\\]|\\.)*)'/g)].map(unescape)
        for (const [, panel] of text.matchAll(/<([A-Z]\w+(?:Panel|Settings))\b/g)) {
          names.push(...[...read(`settings/${panel}.svelte`).matchAll(/text-\[12\.5px\][^>]*>\{t\('((?:[^'\\]|\\.)*)'\)/g)].map(unescape))
        }
        index[section] = [...new Set(names)]
      }
      return `export default ${JSON.stringify(index)}`
    }
  }
}

export default defineConfig({
  plugins: [settingsIndex(), svelte()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] }
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    target: 'es2021',
    sourcemap: false
  }
})
